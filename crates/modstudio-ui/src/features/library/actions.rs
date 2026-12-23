//! 模组命令与窗口协调。写入任务在运行时继续执行，页面负责维护最新的扫描视图。

use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;

use gpui::{App, Entity};
use gpui_kit::{Context, Window};
use modstudio_core::config::AppConfigPatch;
use modstudio_core::logger::AppLogger;
use modstudio_mods::archive::is_supported_archive;
use modstudio_mods::logic::normalize_categories;
use modstudio_mods::manifest::last_packaging_path;
use modstudio_mods::operations::{
    BatchInstall,
    InstallScope,
    RunningGame,
    execute_install,
    install_mod_exclusively,
    prepare_mods_for_launch,
    repackage_mod,
    resolve_reusable_packaging_source,
    run_batch_mod_action,
};
use modstudio_mods::packager::run_native_packager;
use modstudio_mods::repository::{
    self,
    RandomSetting,
    RepoPaths,
    add_from_archive,
    export_archive,
    import_archive,
    import_folder,
    import_packaged_mod,
    remove_mod,
    rename_mod,
    rename_mod_file,
    rename_sub_mod,
    replace_from_archive,
    sanitize_directory_name,
    set_invalid,
    set_random_on_launch,
    set_sub_mod_enabled,
    uninstall,
};
use modstudio_mods::{BatchModAction, ModInfo, OperationResult};
use tokio::sync::mpsc;

use super::{LibraryEvent, LibraryPage, StatusFilter};
use crate::ModStudioApp;
use crate::app::Session;
use crate::app::modals::ActiveModal;
use crate::app::updates::{Review, VersionDialog};
use crate::integrations::launcher::GameLauncher;

/// 正在执行的后台写操作进度状态。
#[derive(Debug, Clone)]
pub struct BusyActivity {
    pub message: String,
    pub percent: Option<u8>,
}

enum RetryStep {
    Run,
    Stop(RunningGame),
    RetryStop(RunningGame),
    Recheck,
}

pub(crate) struct RetryAction {
    game: String,
    paths: RepoPaths,
    items: Vec<ModInfo>,
    step: RetryStep,
    batch: Option<BatchModAction>,
    run: Box<dyn FnOnce(&mut ModStudioApp, &mut Window, &mut Context<ModStudioApp>)>,
}

impl RetryAction {
    fn new(
        cx: &App,
        run: impl FnOnce(&mut ModStudioApp, &mut Window, &mut Context<ModStudioApp>) + 'static,
    ) -> Self {
        let config = Session::config(cx);
        Self {
            game: config.game.id.clone(),
            paths: RepoPaths::from_config(config),
            items: Vec::new(),
            step: RetryStep::Run,
            batch: None,
            run: Box::new(run),
        }
    }

    pub(crate) fn stop_first(&self) -> bool {
        matches!(self.step, RetryStep::Stop(_))
    }

    fn current(&self, app: &ModStudioApp, cx: &App) -> bool {
        let config = Session::config(cx);
        config.game.id == self.game
            && Path::new(&config.mods_directory) == self.paths.mods_dir
            && Path::new(&config.backups_directory) == self.paths.backups_dir
            && self.items.iter().all(|item| app.pages.library.read(cx).mods.contains(item))
    }
}

/// 最近一次操作的结果提示条。
pub struct ActionBanner {
    pub success: bool,
    pub message: String,
    pub(crate) retry: Option<RetryAction>,
}

fn retryable_error(message: &str) -> bool {
    const PREFIXES: &[&str] = &[
        "模组任务异常：", "无法创建模组安装目录：", "无法创建硬链接：", "无法删除模组备份文件夹 ",
        "重命名模组失败：", "重命名子模组失败：", "无法创建临时解压目录：", "无法启动 7-Zip：",
        "解压失败：", "无法创建模组源文件夹：", "无法移走原模组源文件夹：", "无法访问模组源目录：",
        "无法创建导出目录：", "无法访问导出目录：", "保存导出压缩包失败：", "等待 7-Zip 完成失败：",
        "压缩失败：", "封包失败：", "重新打包失败：", "无法创建目标模组目录：", "无法复制打包产物 ",
        "无法创建模组备份目录：", "无法写入模组备份目录：", "移动文件夹失败：", "无法删除目录 ",
        "无法创建目录：", "无法读取目录：", "无法复制文件：", "无法覆盖目录：", "无法替换 ",
        "无法读取模组备份目录：", "读取备份目录项失败：", "无法完整读取模组「",
    ];
    matches!(message, "无法获取模组目录名称" | "无法获取模组父目录")
        || message.ends_with("，已回滚目录名称")
        || message.contains("，旧源文件保留在 ")
        || (message.starts_with("重命名模组文件失败（") && message.ends_with("）。已回滚已完成的文件操作。"))
        || message.lines().any(|line| {
            PREFIXES.iter().any(|prefix| line.starts_with(prefix))
                || (line.starts_with("无法读取「") && (line.contains("」安装状态：") || line.contains("」安装文件：")))
        })
}

/// 判断路径是否为可导入的模组文件夹或受支持的压缩包（`.zip`、`.rar`、`.7z`）。
pub(crate) fn is_importable_mod_path(path: &Path) -> bool {
    path.is_dir() || (path.is_file() && is_supported_archive(path))
}

impl ModStudioApp {
    pub(crate) fn apply_library_category(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.pages.library.update(cx, |page, cx| {
            let now = cx.background_executor().now();
            if page.selected_category != name {
                name.clone_into(&mut page.selected_category);
                page.trigger_entry_motion(cx);
            }
            page.status_filter = StatusFilter::All;
            page.close_detail(now, cx);
            page.clear_batch_selection(now);
            page.mark_filter_changed();
            cx.notify();
        });
        self.apply_config_patch(
            AppConfigPatch {
                last_category: Some(name.to_owned()),
                ..Default::default()
            },
            window,
            cx,
        );
    }

    pub(crate) fn on_library_event(
        &mut self,
        _: &Entity<LibraryPage>,
        event: &LibraryEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            LibraryEvent::Scanned => {
                self.sync_settings_groups(cx);
                self.sync_update_states(cx);
                self.filter_library_targets(cx);
            }
            LibraryEvent::ProfileLoaded(profile) => self.accept_update_profile(profile.clone(), cx),
            LibraryEvent::Updates(action) => self.handle_update_action(action, window, cx),
            LibraryEvent::SelectCategory(name) => {
                if self.pages.library.read(cx).selected_category != *name {
                    self.record_navigation(cx);
                }
                self.apply_library_category(name, window, cx);
            }
            LibraryEvent::PickArchives => self.pick_and_enqueue_archives(window, cx),
            LibraryEvent::Install(name) => self.start_install_mod(name.clone(), cx),
            LibraryEvent::Uninstall(name) => self.start_uninstall_mod(name.clone(), cx),
            LibraryEvent::Reinstall(name) => self.start_reinstall_mod(name.clone(), cx),
            LibraryEvent::Repackage(name) => self.start_repackage_mod(name.clone(), window, cx),
            LibraryEvent::AddArchive(name) => self.start_add_from_archive(name.clone(), window, cx),
            LibraryEvent::ReplaceArchive(name) => {
                self.start_replace_from_archive(name.clone(), window, cx)
            }
            LibraryEvent::ExportZip(name) => self.start_export_zip(name.clone(), window, cx),
            LibraryEvent::CopyToClipboard(text, message) => {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.clone()));
                self.show_toast(true, *message, cx);
            }
            LibraryEvent::ToggleInvalid(name, invalid) => {
                self.start_toggle_invalid(name.clone(), *invalid, cx)
            }
            LibraryEvent::ToggleRandomOnLaunch(setting, enabled) => {
                self.start_toggle_random(setting.clone(), *enabled, cx)
            }
            LibraryEvent::ToggleSubMod(name, sub, enabled) => {
                self.start_toggle_sub_mod(name.clone(), sub.clone(), *enabled, cx)
            }
            LibraryEvent::SetCategoryInstalled(install) => {
                self.start_install_or_uninstall_all(*install, cx)
            }
            LibraryEvent::Batch(action, names) => {
                self.start_batch_action(*action, names.clone(), cx)
            }
            LibraryEvent::Modal(modal, Some(text)) => {
                self.open_modal_with_text((**modal).clone(), text, window, cx)
            }
            LibraryEvent::Modal(modal, None) => self.open_modal((**modal).clone(), cx),
        }
    }

    pub(crate) fn refresh_mod_library(&self, selection: Option<String>, cx: &mut Context<Self>) {
        self.pages
            .library
            .update(cx, |page, cx| page.refresh_mod_library(selection, cx));
    }

    /// 调整配置文件中的分类显示顺序并立即持久化。
    pub fn swap_category_order(
        &mut self,
        from_idx: usize,
        to_idx: usize,
        window: &mut Window,
        cx: &mut Context<ModStudioApp>,
    ) {
        let config = &Session::config(cx);
        let mut categories = normalize_categories(&config.categories);
        if from_idx >= categories.len() || to_idx >= categories.len() || from_idx == to_idx {
            return;
        }
        categories.swap(from_idx, to_idx);
        self.apply_config_patch(
            AppConfigPatch {
                categories: Some(categories),
                ..Default::default()
            },
            window,
            cx,
        );
    }

    fn find_mod_clone(&self, name: &str, cx: &App) -> Option<ModInfo> {
        self.pages
            .library
            .read(cx)
            .mods
            .iter()
            .find(|m| m.name == name)
            .cloned()
    }

    fn guard_not_busy(&mut self, cx: &mut Context<Self>) -> bool {
        if !Session::config(cx).library_ready() {
            self.show_toast(false, "请先配置当前游戏的模组库。", cx);
            return false;
        }
        if cx.global::<Session>().busy_activity.is_some() {
            self.show_toast(false, "当前已有模组操作正在执行，请等待完成后再试。", cx);
            return false;
        }
        true
    }

    fn editable_mod(
        &mut self,
        name: &str,
        cx: &mut Context<Self>,
        retry: impl FnOnce(&mut Self, String, &mut Window, &mut Context<Self>) + 'static,
    ) -> Option<(ModInfo, RetryAction)> {
        if !self.guard_not_busy(cx) {
            return None;
        }
        let item = self.find_mod_clone(name, cx)?;
        let target = item.name.clone();
        let mut action = RetryAction::new(cx, move |app, window, cx| retry(app, target, window, cx));
        action.items.push(item.clone());
        if item.installed && let Some(process) = RunningGame::detect(&Session::config(cx).game) {
            let message = format!("游戏进程「{process}」正在运行，请退出游戏后再修改已安装的模组「{name}」。");
            AppLogger::global().warning(message.clone());
            action.step = RetryStep::Stop(process);
            self.show_retry(message, action, cx);
            return None;
        }
        Some((item, action))
    }

    fn show_retry(&mut self, message: String, action: RetryAction, cx: &mut Context<Self>) {
        self.show_banner(
            ActionBanner {
                success: false,
                message,
                retry: Some(action),
            },
            cx,
        );
    }

    pub(crate) fn retry_action(&mut self, mut action: RetryAction, window: &mut Window, cx: &mut Context<Self>) {
        if cx.global::<Session>().busy_activity.is_some() {
            self.show_toast(false, "当前已有模组操作正在执行，请等待完成后再试。", cx);
            return;
        }
        if !action.current(self, cx) {
            if !matches!(action.step, RetryStep::Run) {
                action.step = RetryStep::Recheck;
            }
            self.show_retry("游戏或模组已变更，请重新操作。".into(), action, cx);
            return;
        }
        match std::mem::replace(&mut action.step, RetryStep::Run) {
            RetryStep::Run => (action.run)(self, window, cx),
            RetryStep::Stop(process) | RetryStep::RetryStop(process) => {
                self.stop_for_action(process, action, window, cx);
            }
            RetryStep::Recheck => {
                // 原句柄不可用或操作上下文已变更，重新检测到的进程需要单独确认。
                if let Some(current) = RunningGame::detect(&Session::config(cx).game) {
                    let message = format!("游戏进程「{current}」正在运行。");
                    action.step = RetryStep::Stop(current);
                    self.show_retry(message, action, cx);
                } else {
                    self.game_running = false;
                    (action.run)(self, window, cx);
                }
            }
        }
    }

    pub(crate) fn end_game(
        &mut self,
        process: RunningGame,
        window: &mut Window,
        cx: &mut Context<Self>,
        on_success: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        self.stop_for_action(process, RetryAction::new(cx, on_success), window, cx);
    }

    fn stop_for_action(
        &mut self,
        process: RunningGame,
        mut action: RetryAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let message = format!("正在结束游戏进程「{}」……", process.names());
        AppLogger::global().info(message.clone());
        self.set_busy_activity(Some(BusyActivity { message, percent: None }), cx);
        let target = process.clone();
        let job = Session::runtime(cx).spawn_blocking(move || target.terminate());
        let window = window.window_handle();
        cx.spawn(async move |entity, cx| {
            let result = job
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.to_string()));
            let _ = window.update(cx, |_, window, cx| {
                let _ = entity.update(cx, |app, cx| {
                    app.set_busy_activity(None, cx);
                    if let Err(error) = result {
                        let message = format!("结束游戏进程失败：{error}");
                        AppLogger::global().error(message.clone());
                        action.step = if process.has_all_handles() {
                            RetryStep::RetryStop(process)
                        } else {
                            RetryStep::Recheck
                        };
                        app.show_retry(message, action, cx);
                    } else {
                        app.game_running = false;
                        AppLogger::global().info("游戏进程已结束。");
                        app.retry_action(action, window, cx);
                    }
                });
            });
        })
        .detach();
    }

    fn show_mod_result(&mut self, result: OperationResult, mut retry: RetryAction, cx: &mut Context<Self>) {
        if result.success
            || (result.blocking_game.is_none() && result.failed_names.is_empty() && !retryable_error(&result.message))
        {
            self.show_toast(result.success, result.message, cx);
            return;
        }
        if result.message.starts_with("无法读取模组备份目录：") || result.message.starts_with("无法完整读取模组「") {
            // 安装任务会重新扫描，失败后的页面可能已清空。
            retry.items.clear();
        }
        if let Some(action) = retry.batch && !result.failed_names.is_empty() {
            let failed: std::collections::HashSet<_> = result.failed_names.iter().collect();
            let library = self.pages.library.read(cx);
            retry.items.extend(
                library.mods.iter().filter(|item| failed.contains(&item.name)).cloned(),
            );
            retry.run = Box::new(move |app, _, cx| app.start_batch_action(action, result.failed_names, cx));
        }
        // 删除备份失败前可能已成功移除安装目录。
        for item in &mut retry.items {
            if result.message.contains(&format!("无法删除模组备份文件夹 {}：", item.name)) {
                item.installed = false;
                item.installation = None;
            }
        }
        if let Some(process) = result.blocking_game {
            retry.step = RetryStep::Stop(process);
        }
        self.show_retry(result.message, retry, cx);
    }

    fn spawn_mod_job<T: Send+'static>(
        &mut self,
        initial_message: impl Into<String>,
        job: impl FnOnce(&dyn Fn(&str, Option<u8>)) -> T+Send+'static,
        cx: &mut Context<Self>,
    ) -> gpui::Task<Result<T, tokio::task::JoinError>> {
        let initial = initial_message.into();
        self.set_busy_activity(
            Some(BusyActivity {
                message: initial,
                percent: None,
            }),
            cx,
        );

        let (tx, mut rx) = mpsc::unbounded_channel();
        let job = Session::runtime(cx).spawn_blocking(move || {
            job(&|message, percent| {
                let _ = tx.send(BusyActivity {
                    message: message.to_string(),
                    percent,
                });
            })
        });
        cx.spawn(async move |this, cx| {
            while let Some(progress) = rx.recv().await {
                if this
                    .update(cx, |view, cx| view.set_busy_activity(Some(progress), cx))
                    .is_err()
                {
                    break;
                }
            }
            job.await
        })
    }

    fn run_mod_task<F>(
        &mut self,
        retry: RetryAction,
        initial_message: impl Into<String>,
        job: F,
        cx: &mut Context<Self>,
    ) where
        F: FnOnce(&dyn Fn(&str, Option<u8>)) -> (OperationResult, Option<String>)+Send+'static,
    {
        let job = self.spawn_mod_job(initial_message, job, cx);
        cx.spawn(async move |this, cx| {
            let (result, next_selected) = job.await.unwrap_or_else(|error| {
                (OperationResult::err(format!("模组任务异常：{error}")), None)
            });
            let _ = this.update(cx, |view, cx| {
                view.set_busy_activity(None, cx);
                view.refresh_mod_library(next_selected, cx);
                if !result.cancelled && !result.message.is_empty() {
                    view.show_mod_result(result, retry, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// 将拖拽或选择的文件／目录过滤后推入导入确认队列。
    pub(crate) fn enqueue_imports(
        &mut self,
        paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut queue: VecDeque<PathBuf> = paths
            .into_iter()
            .filter(|p| is_importable_mod_path(p))
            .collect();
        let Some(first) = queue.pop_front() else {
            self.show_toast(false, "仅支持拖入 .zip、.rar、.7z 压缩包或模组文件夹。", cx);
            return;
        };
        self.open_import_modal_for(first, queue, window, cx);
    }

    fn open_import_modal_for(
        &mut self,
        source: PathBuf,
        remaining: VecDeque<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let is_folder = source.is_dir();
        let suggested = if is_folder {
            source
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "Imported Mod".to_string())
        } else {
            source
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "Imported Mod".to_string())
        };
        let cleaned = sanitize_directory_name(&suggested);
        self.open_modal_with_text(
            ActiveModal::ImportItem {
                source,
                is_folder,
                keep_archive: false,
                remaining,
            },
            cleaned,
            window,
            cx,
        );
    }

    pub(crate) fn advance_import_queue(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let next = match self.modal.active_mut() {
            Some(ActiveModal::ImportItem { remaining, .. }) => {
                let first = remaining.pop_front();
                first.map(|item| (item, remaining.clone()))
            }
            _ => None,
        };
        if let Some((item, rest)) = next {
            self.open_import_modal_for(item, rest, window, cx);
        } else {
            self.close_modal(cx);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn confirm_import_item(
        &mut self,
        source: PathBuf,
        is_folder: bool,
        keep_archive: bool,
        preferred_name: String,
        mut remaining: VecDeque<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.guard_not_busy(cx) {
            return;
        }
        // 若队列仍有下一项，先切至下一项的待确认状态；否则关闭模态框。
        if let Some(next_item) = remaining.pop_front() {
            self.open_import_modal_for(next_item, remaining, window, cx);
        } else {
            self.close_modal(cx);
        }

        self.import_item(source, is_folder, keep_archive, preferred_name, cx);
    }

    fn import_item(
        &mut self,
        source: PathBuf,
        is_folder: bool,
        keep_archive: bool,
        preferred_name: String,
        cx: &mut Context<Self>,
    ) {
        let retry = {
            let source = source.clone();
            let name = preferred_name.clone();
            RetryAction::new(cx, move |app, _, cx| app.import_item(source, is_folder, keep_archive, name, cx))
        };
        let paths = RepoPaths::from_config(Session::config(cx));
        let label = source
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();

        self.run_mod_task(
            retry,
            format!("正在导入 {label}……"),
            move |report| {
                report(&format!("正在导入 {label}……"), None);
                let pref = (!preferred_name.is_empty()).then_some(preferred_name.as_str());
                let res = if is_folder {
                    import_folder(&paths, &source, pref)
                } else {
                    match import_archive(&paths, &source, pref, keep_archive) {
                        Ok(item) => OperationResult::ok(format!(
                            "已导入 {}{}",
                            item.name,
                            item.warning.map(|w| format!("，{w}")).unwrap_or_default()
                        )),
                        Err(error) => OperationResult::err(format!("{error:#}")),
                    }
                };
                (res, None)
            },
            cx,
        );
    }

    pub(crate) fn pick_and_enqueue_archives(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.guard_not_busy(cx) {
            return;
        }
        let dialog = rfd::AsyncFileDialog::new()
            .set_parent(window)
            .set_title("选择要导入的模组压缩包")
            .add_filter("模组压缩包", &["zip", "rar", "7z"]);
        Session::run_file_dialog(
            window,
            cx,
            || dialog.pick_files(),
            |this, handles, window, cx| {
                let files: Vec<PathBuf> = handles.into_iter().map(PathBuf::from).collect();
                if !files.is_empty() && this.guard_not_busy(cx) {
                    this.enqueue_imports(files, window, cx);
                }
            },
        );
    }

    pub(crate) fn pick_and_open_package_import(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.guard_not_busy(cx) {
            return;
        }
        let dialog = rfd::AsyncFileDialog::new()
            .set_parent(window)
            .set_title("选择待封包的模组源文件夹");
        Session::run_file_dialog(
            window,
            cx,
            || dialog.pick_folder(),
            |this, handle, window, cx| {
                if !this.guard_not_busy(cx) {
                    return;
                }
                let dir = PathBuf::from(handle);
                let default_name = dir
                    .file_name()
                    .map(|n| sanitize_directory_name(&n.to_string_lossy()))
                    .unwrap_or_else(|| "新模组".to_string());
                this.open_modal_with_text(
                    ActiveModal::PackageImport { source_dir: dir },
                    default_name,
                    window,
                    cx,
                );
            },
        );
    }

    pub(crate) fn start_package_and_import(
        &mut self,
        source_dir: PathBuf,
        mod_name: String,
        cx: &mut Context<Self>,
    ) {
        if !self.guard_not_busy(cx) {
            return;
        }
        let paths = RepoPaths::from_config(Session::config(cx));
        let game = Session::config(cx).game.clone();
        let retry = {
            let source = source_dir.clone();
            let name = mod_name.clone();
            RetryAction::new(cx, move |app, _, cx| app.start_package_and_import(source, name, cx))
        };
        self.run_mod_task(
            retry,
            format!("正在封包并导入 {mod_name}……"),
            move |report| {
                let packaged = match run_native_packager(&game, &source_dir, |msg, pct| {
                    report(msg, Some(((pct as u16 * 85) / 100) as u8));
                }) {
                    Ok(out) => out,
                    Err(error) => {
                        return (OperationResult::err(format!("封包失败：{error:#}")), None);
                    }
                };
                report("正在导入打包产物……", Some(90));
                let res = import_packaged_mod(
                    &paths,
                    &mod_name,
                    &packaged.output_dir,
                    &game.rename_suffix,
                );
                let sel = res.success.then_some(mod_name);
                (res, sel)
            },
            cx,
        );
    }

    pub(crate) fn start_install_mod(&mut self, mod_name: String, cx: &mut Context<Self>) {
        if !self.guard_not_busy(cx) {
            return;
        }
        let config = Session::config(cx).clone();
        let name = mod_name.clone();
        let mut retry = RetryAction::new(cx, move |app, _, cx| app.start_install_mod(name, cx));
        retry.items.extend(self.find_mod_clone(&mod_name, cx));
        self.run_mod_task(
            retry,
            format!("正在安装 {mod_name}……"),
            move |report| {
                let res = install_mod_exclusively(&config, &mod_name, |msg, pct| {
                    report(msg, Some(pct));
                });
                (res, None)
            },
            cx,
        );
    }

    pub(crate) fn start_uninstall_mod(&mut self, mod_name: String, cx: &mut Context<Self>) {
        let Some((item, retry)) = self.editable_mod(&mod_name, cx, move |app, name, _, cx| {
            app.start_uninstall_mod(name, cx)
        }) else {
            return;
        };
        let paths = RepoPaths::from_config(Session::config(cx));
        self.run_mod_task(
            retry,
            format!("正在卸载 {mod_name}……"),
            move |_| (uninstall(&paths, &item), None),
            cx,
        );
    }

    pub(crate) fn start_reinstall_mod(&mut self, mod_name: String, cx: &mut Context<Self>) {
        let Some((item, retry)) = self.editable_mod(&mod_name, cx, move |app, name, _, cx| {
            app.start_reinstall_mod(name, cx)
        }) else {
            return;
        };
        let paths = RepoPaths::from_config(Session::config(cx));
        self.run_mod_task(
            retry,
            format!("正在重新安装 {mod_name}……"),
            move |report| {
                let res = repository::install(&paths, &item, |pct| {
                    report(&format!("正在安装 {mod_name}……"), Some(pct));
                });
                (res, None)
            },
            cx,
        );
    }

    fn start_toggle_random(&mut self, setting: RandomSetting, enabled: bool, cx: &mut Context<Self>) {
        if !Session::config(cx).random_on_launch_enabled || !self.guard_not_busy(cx) {
            return;
        }
        let paths = RepoPaths::from_config(Session::config(cx));
        let target = setting.clone();
        let retry = RetryAction::new(cx, move |app, _, cx| app.start_toggle_random(target, enabled, cx));
        let job = self.spawn_mod_job(
            "正在保存启动随机设置……",
            move |_| (set_random_on_launch(&paths, &setting, enabled), setting),
            cx,
        );
        cx.spawn(async move |this, cx| {
            let saved = match job.await {
                Ok((result, setting)) if result.success => Ok(setting),
                Ok((result, _)) => Err(result.message),
                Err(error) => Err(format!("保存启动随机设置失败：{error}")),
            };
            let _ = this.update(cx, |app, cx| {
                app.set_busy_activity(None, cx);
                if !retry.current(app, cx) {
                    return;
                }
                match saved {
                    Ok(setting) => app.pages.library.update(cx, |page, cx| {
                        match setting {
                            RandomSetting::Group(key) => {
                                if enabled {
                                    page.random_groups.insert(key);
                                } else {
                                    page.random_groups.remove(&key);
                                    page.random_next_launch.remove(&key);
                                }
                            },
                            RandomSetting::ExcludeMod(name) => {
                                if let Some(item) = page.mods.iter_mut().find(|item| item.name == name) {
                                    item.random_excluded = enabled;
                                }
                                if let Some(detail) = page.detail_presence.active_mut()
                                    && detail.name == name
                                {
                                    detail.random_excluded = enabled;
                                }
                            },
                            RandomSetting::NextLaunch { group, mod_name } => {
                                if enabled {
                                    page.random_next_launch.retain(|_, pinned| pinned != &mod_name);
                                    page.random_next_launch.insert(group, mod_name);
                                } else if page
                                    .random_next_launch
                                    .get(&group)
                                    .is_some_and(|pinned| pinned == &mod_name)
                                {
                                    page.random_next_launch.remove(&group);
                                }
                            },
                        }
                        if page.scanning {
                            page.refresh_mod_library(None, cx);
                        }
                        cx.notify();
                    }),
                    Err(message) => app.show_retry(message, retry, cx),
                }
            });
        })
        .detach();
    }

    pub(crate) fn start_toggle_invalid(
        &mut self,
        mod_name: String,
        invalid: bool,
        cx: &mut Context<Self>,
    ) {
        let Some((item, retry)) = self.editable_mod(&mod_name, cx, move |app, name, _, cx| {
            app.start_toggle_invalid(name, invalid, cx)
        }) else {
            return;
        };
        let paths = RepoPaths::from_config(Session::config(cx));
        self.run_mod_task(
            retry,
            if invalid {
                format!("正在标记 {mod_name} 失效……")
            } else {
                format!("正在取消 {mod_name} 失效标记……")
            },
            move |_| {
                if invalid && item.installed {
                    let u = uninstall(&paths, &item);
                    if !u.success {
                        return (u, None);
                    }
                }
                (set_invalid(&paths, &item, invalid), None)
            },
            cx,
        );
    }

    pub(crate) fn start_remove_mod(&mut self, mod_name: String, cx: &mut Context<Self>) {
        let Some((item, retry)) = self.editable_mod(&mod_name, cx, move |app, name, _, cx| {
            app.start_remove_mod(name, cx)
        }) else {
            return;
        };
        let paths = RepoPaths::from_config(Session::config(cx));
        self.run_mod_task(
            retry,
            format!("正在删除 {mod_name}……"),
            move |_| (remove_mod(&paths, &item), None),
            cx,
        );
    }

    pub(crate) fn start_rename_mod(
        &mut self,
        old_name: String,
        new_name: String,
        cx: &mut Context<Self>,
    ) {
        let retry_new_name = new_name.clone();
        let Some((item, retry)) = self.editable_mod(&old_name, cx, move |app, name, _, cx| {
            app.start_rename_mod(name, retry_new_name, cx)
        }) else {
            return;
        };
        let paths = RepoPaths::from_config(Session::config(cx));
        self.run_mod_task(
            retry,
            format!("正在重命名 {old_name}……"),
            move |_| {
                let res = rename_mod(&paths, &item, &new_name);
                let sel = res.success.then_some(new_name);
                (res, sel)
            },
            cx,
        );
    }

    pub(crate) fn start_toggle_sub_mod(
        &mut self,
        mod_name: String,
        child_name: String,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        let retry_child_name = child_name.clone();
        let Some((item, retry)) = self.editable_mod(&mod_name, cx, move |app, name, _, cx| {
            app.start_toggle_sub_mod(name, retry_child_name, enabled, cx)
        }) else {
            return;
        };
        let paths = RepoPaths::from_config(Session::config(cx));
        self.run_mod_task(
            retry,
            format!(
                "正在{}子模组 {child_name}……",
                if enabled { "启用" } else { "停用" }
            ),
            move |_| {
                (
                    set_sub_mod_enabled(&paths, &item, &child_name, enabled),
                    None,
                )
            },
            cx,
        );
    }

    pub(crate) fn start_rename_sub_mod(
        &mut self,
        mod_name: String,
        child_name: String,
        new_name: String,
        cx: &mut Context<Self>,
    ) {
        let retry_child_name = child_name.clone();
        let retry_new_name = new_name.clone();
        let Some((item, retry)) = self.editable_mod(&mod_name, cx, move |app, name, _, cx| {
            app.start_rename_sub_mod(name, retry_child_name, retry_new_name, cx)
        }) else {
            return;
        };
        let paths = RepoPaths::from_config(Session::config(cx));
        self.run_mod_task(
            retry,
            format!("正在重命名子模组 {child_name}……"),
            move |_| (rename_sub_mod(&paths, &item, &child_name, &new_name), None),
            cx,
        );
    }

    pub(crate) fn start_rename_file(
        &mut self,
        mod_name: String,
        rel_path: String,
        new_file_name: String,
        cx: &mut Context<Self>,
    ) {
        let retry_rel_path = rel_path.clone();
        let retry_new_file_name = new_file_name.clone();
        let Some((item, retry)) = self.editable_mod(&mod_name, cx, move |app, name, _, cx| {
            app.start_rename_file(name, retry_rel_path, retry_new_file_name, cx)
        }) else {
            return;
        };
        let paths = RepoPaths::from_config(Session::config(cx));
        let game = Session::config(cx).game.clone();
        self.run_mod_task(
            retry,
            "正在重命名模组文件……",
            move |_| {
                (
                    rename_mod_file(
                        &game.rename_suffix,
                        &paths,
                        &item,
                        &rel_path,
                        &new_file_name,
                    ),
                    None,
                )
            },
            cx,
        );
    }

    pub(crate) fn start_repackage_mod(
        &mut self,
        mod_name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(source) = resolve_reusable_packaging_source(Session::config(cx), &mod_name) {
            self.repackage_mod_from_path(mod_name, source, cx);
            return;
        }
        if self.editable_mod(&mod_name, cx, Self::start_repackage_mod).is_none() {
            return;
        }

        let last =
            last_packaging_path(Path::new(&Session::config(cx).backups_directory), &mod_name);
        let mut dialog = rfd::AsyncFileDialog::new()
            .set_parent(window)
            .set_title(format!("重新打包「{mod_name}」：选择源文件夹"));
        if !last.is_empty() && Path::new(&last).is_dir() {
            dialog = dialog.set_directory(&last);
        }
        Session::run_file_dialog(
            window,
            cx,
            || dialog.pick_folder(),
            move |this, handle, _, cx| this.repackage_mod_from_path(mod_name, PathBuf::from(handle), cx),
        );
    }

    fn repackage_mod_from_path(&mut self, mod_name: String, source_dir: PathBuf, cx: &mut Context<Self>) {
        let path = source_dir.clone();
        let Some((item, retry)) = self.editable_mod(&mod_name, cx, move |app, name, _, cx| {
            app.repackage_mod_from_path(name, path, cx);
        }) else {
            return;
        };
        let cfg = Session::config(cx).clone();
        self.run_mod_task(
            retry,
            format!("正在重新打包 {mod_name}……"),
            move |report| {
                let res = repackage_mod(&cfg, &item, &source_dir, |msg, pct| {
                    report(msg, Some(pct));
                });
                (res, None)
            },
            cx,
        );
    }

    pub(crate) fn start_add_from_archive(
        &mut self,
        mod_name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.editable_mod(&mod_name, cx, Self::start_add_from_archive).is_none() {
            return;
        }
        let dialog = rfd::AsyncFileDialog::new()
            .set_parent(window)
            .set_title(format!("向「{mod_name}」添加文件：选择压缩包"))
            .add_filter("模组压缩包", &["zip", "rar", "7z"]);
        Session::run_file_dialog(
            window,
            cx,
            || dialog.pick_file(),
            move |this, handle, _, cx| this.add_selected_archive(mod_name, PathBuf::from(handle), cx),
        );
    }

    fn add_selected_archive(&mut self, mod_name: String, archive: PathBuf, cx: &mut Context<Self>) {
        let path = archive.clone();
        let Some((item, retry)) = self.editable_mod(&mod_name, cx, move |app, name, _, cx| {
            app.add_selected_archive(name, path, cx);
        }) else {
            return;
        };
        let config = Session::config(cx).clone();
        self.run_mod_task(
            retry,
            format!("正在向 {mod_name} 合并文件……"),
            move |_| (add_from_archive(&config, &item, &archive, false), None),
            cx,
        );
    }

    pub(crate) fn start_replace_from_archive(
        &mut self,
        mod_name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.editable_mod(&mod_name, cx, Self::start_replace_from_archive).is_none() {
            return;
        }
        let dialog = rfd::AsyncFileDialog::new()
            .set_parent(window)
            .set_title(format!("更新「{mod_name}」源文件：选择新版本压缩包"))
            .add_filter("模组压缩包", &["zip", "rar", "7z"]);
        Session::run_file_dialog(
            window,
            cx,
            || dialog.pick_file(),
            move |this, handle, _, cx| this.replace_with_selected_archive(mod_name, PathBuf::from(handle), cx),
        );
    }

    fn replace_with_selected_archive(&mut self, mod_name: String, archive: PathBuf, cx: &mut Context<Self>) {
        let path = archive.clone();
        let Some((item, retry)) = self.editable_mod(&mod_name, cx, move |app, name, _, cx| {
            app.replace_with_selected_archive(name, path, cx);
        }) else {
            return;
        };

        let config = Session::config(cx).clone();

        let (send, receive) = tokio::sync::oneshot::channel();

        cx.spawn(async move |this, cx| {
            if let Ok(review) = receive.await {

                let _ = this.update(cx, |app, cx| {

                    if app.modal.is_open() {

                        app.show_toast(false, "已有其他对话框打开，请稍后重新替换。", cx);

                        return;
                    }

                    app.open_modal(ActiveModal::Versions(Box::new(VersionDialog::Review(review))), cx);
                });
            }
        })
        .detach();
        self.run_mod_task(
            retry,
            format!("正在更新 {mod_name} 源文件……"),
            move |report| {
                let result = replace_from_archive(&config, &item, &archive, false, |warning| {
                    report("等待确认替换模组……", None);
                    Review::request(send, mod_name, warning)
                });
                (result, None)
            },
            cx,
        );
    }

    pub(crate) fn start_export_zip(
        &mut self,
        mod_name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.guard_not_busy(cx) {
            return;
        }
        if self.find_mod_clone(&mod_name, cx).is_none() {
            return;
        }
        let dialog = rfd::AsyncFileDialog::new()
            .set_parent(window)
            .set_title(format!("导出「{mod_name}」为 ZIP"))
            .set_file_name(format!("{mod_name}.zip"))
            .add_filter("ZIP 压缩包", &["zip"]);
        Session::run_file_dialog(
            window,
            cx,
            || dialog.save_file(),
            move |this, handle, _, cx| {
                if !this.guard_not_busy(cx) {
                    return;
                }
                let Some(item) = this.find_mod_clone(&mod_name, cx) else {
                    return;
                };
                this.export_selected(item, PathBuf::from(handle), cx);
            },
        );
    }

    fn export_selected(&mut self, item: ModInfo, dest: PathBuf, cx: &mut Context<Self>) {
        let mod_name = item.name.clone();
        let path = dest.clone();
        let name = mod_name.clone();
        let mut retry = RetryAction::new(cx, move |app, _, cx| {
            if let Some(item) = app.find_mod_clone(&name, cx) {
                app.export_selected(item, path, cx);
            }
        });
        retry.items.push(item.clone());
        self.run_mod_task(
            retry,
            format!("正在将 {mod_name} 压缩导出为 ZIP……"),
            move |report| {
                let res = export_archive(&item, &dest, |pct| {
                    report(&format!("正在导出 {mod_name}（{pct}%）……"), Some(pct));
                });
                (res, None)
            },
            cx,
        );
    }

    pub(crate) fn start_install_or_uninstall_all(
        &mut self,
        install_mode: bool,
        cx: &mut Context<Self>,
    ) {
        if !self.guard_not_busy(cx) {
            return;
        }
        let category = self.pages.library.read(cx).selected_category.clone();
        if install_mode {
            self.install_batch(
                BatchInstall {
                    scope: InstallScope::Category(category),
                    conflicts: vec![],
                },
                cx,
            );
        } else {
            use modstudio_mods::logic::{ALL_CATEGORY, category_for_mod};
            let categories = normalize_categories(&Session::config(cx).categories);
            let names = self
                .pages
                .library
                .read(cx)
                .mods
                .iter()
                .filter(|item| {
                    item.installed
                        && (category == ALL_CATEGORY
                            || category_for_mod(item, &categories) == category)
                })
                .map(|item| item.name.clone())
                .collect();
            self.start_batch_action(BatchModAction::Uninstall, names, cx);
        }
    }

    pub(crate) fn install_batch(&mut self, request: BatchInstall, cx: &mut Context<Self>) {
        if request.pending().is_some() {
            self.open_modal(
                ActiveModal::InstallChoice {
                    request,
                    selection: None,
                },
                cx,
            );
            return;
        }
        if !self.guard_not_busy(cx) {
            return;
        }
        let config = Session::config(cx).clone();
        let original = request.clone();
        let mut retry = RetryAction::new(cx, move |app, _, cx| app.install_batch(original, cx));
        retry.batch = Some(BatchModAction::Install);
        let job = self.spawn_mod_job(
            "正在检查批量安装计划……",
            move |report| execute_install(&config, request, |msg, pct| report(msg, Some(pct))),
            cx,
        );
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |view, cx| {
                view.set_busy_activity(None, cx);
                match result {
                    Ok(Err(request)) => view.install_batch(request, cx),
                    Ok(Ok(result)) => {
                        if result.success {
                            view.pages.library.update(cx, |page, cx| {
                                page.clear_batch_selection(cx.background_executor().now())
                            });
                        }
                        view.refresh_mod_library(None, cx);
                        view.show_mod_result(result, retry, cx);
                    }
                    Err(error) => view.show_retry(format!("安装任务异常：{error}"), retry, cx),
                }
            });
        })
        .detach();
    }

    pub(crate) fn start_batch_action(
        &mut self,
        action: BatchModAction,
        names: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        if action == BatchModAction::Install && !names.is_empty() {
            self.install_batch(
                BatchInstall {
                    scope: InstallScope::Selected(names),
                    conflicts: vec![],
                },
                cx,
            );
            return;
        }
        if names.is_empty() || !self.guard_not_busy(cx) {
            return;
        }
        let cfg = Session::config(cx).clone();
        self.pages.library.update(cx, |page, cx| {
            page.clear_batch_selection(cx.background_executor().now())
        });
        let targets = names.clone();
        let mut retry = RetryAction::new(cx, move |app, _, cx| app.start_batch_action(action, targets, cx));
        retry.batch = Some(action);
        self.run_mod_task(
            retry,
            format!("正在批量{}（{} 个模组）……", action.label(), names.len()),
            move |report| {
                let res = run_batch_mod_action(&cfg, action, &names, |msg, pct| {
                    report(msg, Some(pct));
                });
                (res, None)
            },
            cx,
        );
    }

    pub(crate) fn handle_game_button(&mut self, running: bool, window: &mut Window, cx: &mut Context<Self>) {
        if cx.global::<Session>().busy_activity.is_some() {
            return;
        }
        let game = &Session::config(cx).game;
        if let Some(process) = RunningGame::detect(game) {
            self.game_running = true;
            let description = format!(
                "确定要结束「{}」的游戏进程「{}」吗？未保存的进度可能会丢失。",
                game.name,
                process.names()
            );
            self.open_modal(
                ActiveModal::ConfirmEndGame {
                    description,
                    process: Rc::new(RefCell::new(Some(process))),
                },
                cx,
            );
        } else if running {
            self.game_running = false;
            cx.notify();
        } else {
            self.launch_game(window, cx);
        }
    }

    pub(crate) fn launch_game(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if cx.global::<Session>().busy_activity.is_some() {
            return;
        }
        let config = Session::config(cx);
        let launcher = PathBuf::from(&config.game_launcher);
        if !launcher.is_file() {
            let msg = format!("找不到游戏启动器：{}", launcher.display());
            AppLogger::global().warning(msg.clone());
            self.show_toast(false, msg, cx);
            cx.notify();
            return;
        }
        if !config.library_ready() || (!config.random_on_launch_enabled && !config.verify_mods_on_launch) {
            self.start_launcher(launcher, None, window, cx);
            return;
        }
        let config = config.clone();
        let job = self.spawn_mod_job(
            "正在准备游戏模组……",
            move |report| prepare_mods_for_launch(&config, |msg, pct| report(msg, Some(pct))),
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let result = match job.await {
                Ok(result) => result,
                Err(error) => OperationResult::err(format!("模组任务异常：{error}")),
            };
            let _ = this.update_in(cx, |app, window, cx| {
                if !result.message.is_empty() {
                    app.refresh_mod_library(None, cx);
                }
                if result.blocking_game.is_some() {
                    app.game_running = true;
                    app.set_busy_activity(None, cx);
                    AppLogger::global().warning(&result.message);
                    app.show_toast(false, result.message, cx);
                    return;
                }
                let warning = (!result.success).then(|| {
                    AppLogger::global().warning(&result.message);
                    let detail = if let Some((first, _)) = result.message.split_once('\n') {
                        format!("{first}，其余详情见日志。")
                    } else {
                        result.message
                    };
                    let warning = format!("{detail}\n继续启动游戏。");
                    app.show_toast(false, &warning, cx);
                    warning
                });
                app.start_launcher(launcher, warning, window, cx);
            });
        })
        .detach();
    }

    fn start_launcher(
        &mut self,
        launcher: PathBuf,
        warning: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let official = GameLauncher::detect(&Session::config(cx).game.id, &launcher);
        let runtime = Session::runtime(cx);
        let (message, success) = if let Some(game) = official {
            let name = game.name();
            (
                format!("正在通过官方启动器启动{name}…"),
                format!("已检测到{name}游戏进程。"),
            )
        } else {
            ("正在启动游戏……".to_owned(), "已启动游戏启动器。".to_owned())
        };
        self.set_busy_activity(Some(BusyActivity { message, percent: None }), cx);
        AppLogger::global().info(format!("正在启动游戏：{}", launcher.display()));
        cx.spawn_in(window, async move |this, cx| {
            let result = runtime
                .spawn_blocking(move || {
                    if let Some(game) = official {
                        game.launch(&launcher)
                    } else {
                        Command::new(launcher).spawn()?;
                        Ok(())
                    }
                })
                .await
                .map_err(|error| format!("启动游戏启动器任务异常：{error}"))
                .and_then(|result| result.map_err(|error| format!("启动游戏失败：{error:#}")));
            let _ = this.update_in(cx, |app, window, cx| {
                app.set_busy_activity(None, cx);
                match result {
                    Ok(()) => app.on_game_launched(success, warning, window, cx),
                    Err(mut message) => {
                        AppLogger::global().error(&message);
                        if let Some(warning) = warning {
                            message = format!("{warning}\n{message}");
                        }
                        app.show_toast(false, message, cx);
                    },
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
#[path = "../../tests/features/library/actions.rs"]
mod tests;
