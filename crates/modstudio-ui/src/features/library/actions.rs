//! 模组命令与窗口协调。写入任务在运行时继续执行，页面负责维护最新的扫描视图。

use super::{LibraryEvent, LibraryPage};
use crate::app::Session;
use gpui::{App, Entity};
use modstudio_core::config::AppConfigPatch;
use modstudio_mods::logic::{normalize_categories, ordered_categories};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::process::Command;

use gpui_kit::{Context, Window};
use modstudio_core::logger::AppLogger;
use modstudio_mods::archive::is_supported_archive;
use modstudio_mods::manifest::last_packaging_path;
use modstudio_mods::operations::{
    BatchInstall, InstallScope, detect_running_game_process, execute_install,
    install_mod_exclusively, repackage_mod, resolve_reusable_packaging_source,
    run_batch_mod_action,
};
use modstudio_mods::packager::run_native_packager;
use modstudio_mods::repository::{
    self, RepoPaths, add_from_archive, export_archive, import_archive, import_folder,
    import_packaged_mod, remove_mod, rename_mod, rename_mod_file, rename_sub_mod,
    replace_from_archive, sanitize_directory_name, set_invalid, set_sub_mod_enabled, uninstall,
};
use modstudio_mods::{BatchModAction, ModInfo, OperationResult};
use tokio::sync::mpsc;

use crate::ModStudioApp;
use crate::app::modals::ActiveModal;

/// 正在执行的后台写操作进度状态。
#[derive(Debug, Clone)]
pub struct BusyActivity {
    pub message: String,
    pub percent: Option<u8>,
}

/// 最近一次操作的结果提示条。
#[derive(Debug, Clone)]
pub struct ActionBanner {
    pub success: bool,
    pub message: String,
}

impl ModStudioApp {
    pub(crate) fn on_library_event(
        &mut self,
        _: &Entity<LibraryPage>,
        event: &LibraryEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            LibraryEvent::Scanned => self.sync_settings_groups(cx),
            LibraryEvent::SelectCategory(name) => {
                self.apply_config_patch(
                    AppConfigPatch {
                        last_category: Some(name.clone()),
                        ..Default::default()
                    },
                    window,
                    cx,
                );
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
            LibraryEvent::ToggleInvalid(name, invalid) => {
                self.start_toggle_invalid(name.clone(), *invalid, cx)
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
        let normalized = normalize_categories(&config.categories);
        let mut ordered = ordered_categories(&normalized, &config.category_order);
        if from_idx >= ordered.len() || to_idx >= ordered.len() || from_idx == to_idx {
            return;
        }
        ordered.swap(from_idx, to_idx);
        self.apply_config_patch(
            AppConfigPatch {
                category_order: Some(ordered),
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

    fn guard_game_not_running(&mut self, cx: &mut Context<Self>) -> bool {
        if let Some(proc_name) = detect_running_game_process(&Session::config(cx).game) {
            let msg =
                format!("检测到游戏进程「{proc_name}」正在运行，请先退出游戏再修改模组文件。");
            AppLogger::global().warning(msg.clone());
            self.show_toast(false, msg, cx);
            return false;
        }
        true
    }

    fn run_mod_task<F>(
        &mut self,
        initial_message: impl Into<String>,
        job: F,
        cx: &mut Context<Self>,
    ) where
        F: FnOnce(&dyn Fn(&str, Option<u8>)) -> (OperationResult, Option<String>) + Send + 'static,
    {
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
                    return;
                }
            }
            let (result, next_selected) = job.await.unwrap_or_else(|error| {
                (OperationResult::err(format!("模组任务异常：{error}")), None)
            });
            let _ = this.update(cx, |view, cx| {
                view.set_busy_activity(None, cx);
                view.refresh_mod_library(next_selected, cx);
                if !result.cancelled && !result.message.is_empty() {
                    view.show_toast(result.success, result.message, cx);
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
            .filter(|p| p.is_dir() || (p.is_file() && is_supported_archive(p)))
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
        let paths = RepoPaths::from_config(Session::config(cx));
        let label = source
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();

        // 若队列仍有下一项，先切至下一项的待确认状态；否则关闭模态框。
        if let Some(next_item) = remaining.pop_front() {
            self.open_import_modal_for(next_item, remaining, window, cx);
        } else {
            self.close_modal(cx);
        }

        self.run_mod_task(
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
        self.run_mod_task(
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
        if !self.guard_not_busy(cx) || !self.guard_game_not_running(cx) {
            return;
        }
        let paths = RepoPaths::from_config(Session::config(cx));
        let cats = Session::config(cx).categories.clone();
        let exempt = Session::config(cx).exclusive_install_exempt_groups.clone();
        self.run_mod_task(
            format!("正在安装 {mod_name}……"),
            move |report| {
                let res = install_mod_exclusively(&paths, &mod_name, &cats, &exempt, |msg, pct| {
                    report(msg, Some(pct));
                });
                (res, None)
            },
            cx,
        );
    }

    pub(crate) fn start_uninstall_mod(&mut self, mod_name: String, cx: &mut Context<Self>) {
        if !self.guard_not_busy(cx) || !self.guard_game_not_running(cx) {
            return;
        }
        let Some(item) = self.find_mod_clone(&mod_name, cx) else {
            return;
        };
        let paths = RepoPaths::from_config(Session::config(cx));
        self.run_mod_task(
            format!("正在卸载 {mod_name}……"),
            move |_| (uninstall(&paths, &item), None),
            cx,
        );
    }

    pub(crate) fn start_reinstall_mod(&mut self, mod_name: String, cx: &mut Context<Self>) {
        if !self.guard_not_busy(cx) || !self.guard_game_not_running(cx) {
            return;
        }
        let Some(item) = self.find_mod_clone(&mod_name, cx) else {
            return;
        };
        let paths = RepoPaths::from_config(Session::config(cx));
        self.run_mod_task(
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

    pub(crate) fn start_toggle_invalid(
        &mut self,
        mod_name: String,
        invalid: bool,
        cx: &mut Context<Self>,
    ) {
        if !self.guard_not_busy(cx) {
            return;
        }
        let Some(item) = self.find_mod_clone(&mod_name, cx) else {
            return;
        };
        if invalid && item.installed && !self.guard_game_not_running(cx) {
            return;
        }
        let paths = RepoPaths::from_config(Session::config(cx));
        self.run_mod_task(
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
        if !self.guard_not_busy(cx) || !self.guard_game_not_running(cx) {
            return;
        }
        let Some(item) = self.find_mod_clone(&mod_name, cx) else {
            return;
        };
        let paths = RepoPaths::from_config(Session::config(cx));
        self.run_mod_task(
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
        if !self.guard_not_busy(cx) || !self.guard_game_not_running(cx) {
            return;
        }
        let Some(item) = self.find_mod_clone(&old_name, cx) else {
            return;
        };
        let paths = RepoPaths::from_config(Session::config(cx));
        self.run_mod_task(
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
        if !self.guard_not_busy(cx) {
            return;
        }
        let Some(item) = self.find_mod_clone(&mod_name, cx) else {
            return;
        };
        if item.installed && !self.guard_game_not_running(cx) {
            return;
        }
        let paths = RepoPaths::from_config(Session::config(cx));
        self.run_mod_task(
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
        if !self.guard_not_busy(cx) || !self.guard_game_not_running(cx) {
            return;
        }
        let Some(item) = self.find_mod_clone(&mod_name, cx) else {
            return;
        };
        let paths = RepoPaths::from_config(Session::config(cx));
        self.run_mod_task(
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
        if !self.guard_not_busy(cx) || !self.guard_game_not_running(cx) {
            return;
        }
        let Some(item) = self.find_mod_clone(&mod_name, cx) else {
            return;
        };
        let paths = RepoPaths::from_config(Session::config(cx));
        let game = Session::config(cx).game.clone();
        self.run_mod_task(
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
        if !self.guard_not_busy(cx) || !self.guard_game_not_running(cx) {
            return;
        }
        let Some(item) = self.find_mod_clone(&mod_name, cx) else {
            return;
        };
        if let Some(source_dir) = resolve_reusable_packaging_source(Session::config(cx), &mod_name)
        {
            let cfg = Session::config(cx).clone();
            self.run_mod_task(
                format!("正在重新打包 {mod_name}……"),
                move |report| {
                    let res = repackage_mod(&cfg, &item, &source_dir, |msg, pct| {
                        report(msg, Some(pct));
                    });
                    (res, None)
                },
                cx,
            );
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
            move |this, handle, _, cx| {
                if !this.guard_not_busy(cx) || !this.guard_game_not_running(cx) {
                    return;
                }
                let Some(item) = this.find_mod_clone(&mod_name, cx) else {
                    return;
                };
                let source_dir = PathBuf::from(handle);
                let cfg = Session::config(cx).clone();
                this.run_mod_task(
                    format!("正在重新打包 {mod_name}……"),
                    move |report| {
                        let res = repackage_mod(&cfg, &item, &source_dir, |msg, pct| {
                            report(msg, Some(pct));
                        });
                        (res, None)
                    },
                    cx,
                );
            },
        );
    }

    pub(crate) fn start_add_from_archive(
        &mut self,
        mod_name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.guard_not_busy(cx) || !self.guard_game_not_running(cx) {
            return;
        }
        if self.find_mod_clone(&mod_name, cx).is_none() {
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
            move |this, handle, _, cx| {
                if !this.guard_not_busy(cx) || !this.guard_game_not_running(cx) {
                    return;
                }
                let Some(item) = this.find_mod_clone(&mod_name, cx) else {
                    return;
                };
                let archive = PathBuf::from(handle);
                let paths = RepoPaths::from_config(Session::config(cx));
                this.run_mod_task(
                    format!("正在向 {mod_name} 合并文件……"),
                    move |_| (add_from_archive(&paths, &item, &archive, false), None),
                    cx,
                );
            },
        );
    }

    pub(crate) fn start_replace_from_archive(
        &mut self,
        mod_name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.guard_not_busy(cx) || !self.guard_game_not_running(cx) {
            return;
        }
        if self.find_mod_clone(&mod_name, cx).is_none() {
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
            move |this, handle, _, cx| {
                if !this.guard_not_busy(cx) || !this.guard_game_not_running(cx) {
                    return;
                }
                let Some(item) = this.find_mod_clone(&mod_name, cx) else {
                    return;
                };
                let archive = PathBuf::from(handle);
                let paths = RepoPaths::from_config(Session::config(cx));
                this.run_mod_task(
                    format!("正在更新 {mod_name} 源文件……"),
                    move |_| (replace_from_archive(&paths, &item, &archive, false), None),
                    cx,
                );
            },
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
                let dest = PathBuf::from(handle);
                this.run_mod_task(
                    format!("正在将 {mod_name} 压缩导出为 ZIP……"),
                    move |report| {
                        let res = export_archive(&item, &dest, |pct| {
                            report(&format!("正在导出 {mod_name}（{pct}%）……"), Some(pct));
                        });
                        (res, None)
                    },
                    cx,
                );
            },
        );
    }

    pub(crate) fn start_install_or_uninstall_all(
        &mut self,
        install_mode: bool,
        cx: &mut Context<Self>,
    ) {
        if !self.guard_not_busy(cx) || !self.guard_game_not_running(cx) {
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
        if !self.guard_not_busy(cx) || !self.guard_game_not_running(cx) {
            return;
        }
        let config = Session::config(cx).clone();
        let runtime = Session::runtime(cx);
        self.set_busy_activity(
            Some(BusyActivity {
                message: "正在检查批量安装计划……".into(),
                percent: None,
            }),
            cx,
        );
        let (tx, mut rx) = mpsc::unbounded_channel();
        let job = runtime.spawn_blocking(move || {
            execute_install(&config, request, |msg, pct| {
                let _ = tx.send(BusyActivity {
                    message: msg.into(),
                    percent: Some(pct),
                });
            })
        });
        cx.spawn(async move |this, cx| {
            while let Some(progress) = rx.recv().await {
                let _ = this.update(cx, |view, cx| view.set_busy_activity(Some(progress), cx));
            }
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
                        view.show_toast(result.success, result.message, cx);
                    }
                    Err(error) => view.show_toast(false, format!("安装任务异常：{error}"), cx),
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
        if names.is_empty() || !self.guard_not_busy(cx) || !self.guard_game_not_running(cx) {
            return;
        }
        let cfg = Session::config(cx).clone();
        self.pages.library.update(cx, |page, cx| {
            page.clear_batch_selection(cx.background_executor().now())
        });
        self.run_mod_task(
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

    /// 启动游戏启动器，成功后自动最小化主窗口并向 SmartBackground 发送休眠指令。
    pub(crate) fn launch_game(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let launcher = PathBuf::from(&Session::config(cx).game_launcher);
        if !launcher.is_file() {
            let msg = format!("找不到游戏启动器：{}", launcher.display());
            AppLogger::global().warning(msg.clone());
            self.show_toast(false, msg, cx);
            cx.notify();
            return;
        }
        let runtime = Session::runtime(cx);
        let weak_app = cx.weak_entity();
        let display_path = launcher.display().to_string();
        window
            .spawn(cx, async move |cx| {
                let result = runtime
                    .spawn_blocking(move || Command::new(&launcher).spawn())
                    .await;
                let _ = cx.update(|window, cx| {
                    let _ = weak_app.update(cx, |this, cx| {
                        match result {
                            Ok(Ok(_)) => {
                                AppLogger::global()
                                    .info(format!("已启动游戏启动器：{display_path}"));
                                this.show_toast(true, "已启动游戏启动器，主窗口已自动最小化。", cx);
                                this.bg_suspended = true;
                                if let Some(handle) = &this.bg_handle {
                                    handle.set_suspended(true);
                                }
                                window.minimize_window();
                            }
                            Ok(Err(error)) => {
                                let msg = format!("无法启动游戏启动器：{error}");
                                AppLogger::global().error(msg.clone());
                                this.show_toast(false, msg, cx);
                            }
                            Err(error) => {
                                let msg = format!("启动游戏启动器任务异常：{error}");
                                AppLogger::global().error(msg.clone());
                                this.show_toast(false, msg, cx);
                            }
                        }
                        cx.notify();
                    });
                });
            })
            .detach();
    }
}
