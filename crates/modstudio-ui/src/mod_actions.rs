//! Phase 2 模组异步写操作调度器：防重复提交、后台进度推送、游戏进程检测与启动游戏。

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::process::Command;

use gpui_kit::{Context, Window};
use modstudio_core::logger::AppLogger;
use modstudio_mods::archive::is_supported_archive;
use modstudio_mods::manifest::last_packaging_path;
use modstudio_mods::operations::{
    change_installation_for_all, detect_running_game_process, install_mod_exclusively,
    repackage_mod, resolve_reusable_packaging_source, run_batch_mod_action,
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
use crate::views::modals::ActiveModal;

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

enum TaskEvent {
    Progress(String, Option<u8>),
    Done(OperationResult, Option<String>),
}

impl ModStudioApp {
    fn find_mod_clone(&self, name: &str) -> Option<ModInfo> {
        self.mod_lib.mods.iter().find(|m| m.name == name).cloned()
    }

    fn guard_not_busy(&mut self, cx: &mut Context<Self>) -> bool {
        if self.busy_activity.is_some() {
            self.action_banner = Some(ActionBanner {
                success: false,
                message: "当前已有模组操作正在执行，请等待完成后再试。".to_string(),
            });
            cx.notify();
            return false;
        }
        true
    }

    fn guard_game_not_running(&mut self, cx: &mut Context<Self>) -> bool {
        if let Some(proc_name) = detect_running_game_process() {
            let msg =
                format!("检测到游戏进程「{proc_name}」正在运行，请先退出游戏再修改模组文件。");
            AppLogger::global().warning(msg.clone());
            self.action_banner = Some(ActionBanner {
                success: false,
                message: msg,
            });
            cx.notify();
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
        self.busy_activity = Some(BusyActivity {
            message: initial,
            percent: None,
        });
        cx.notify();

        let (tx, mut rx) = mpsc::unbounded_channel::<TaskEvent>();
        let runtime = self.runtime.clone();
        runtime.spawn_blocking(move || {
            let reporter = |msg: &str, pct: Option<u8>| {
                let _ = tx.send(TaskEvent::Progress(msg.to_string(), pct));
            };
            let (result, next_selected) = job(&reporter);
            let _ = tx.send(TaskEvent::Done(result, next_selected));
        });

        cx.spawn(async move |this, cx| {
            while let Some(ev) = rx.recv().await {
                let keep_going = this
                    .update(cx, |view, cx| match ev {
                        TaskEvent::Progress(message, percent) => {
                            view.busy_activity = Some(BusyActivity { message, percent });
                            cx.notify();
                            true
                        }
                        TaskEvent::Done(result, next_selected) => {
                            view.busy_activity = None;
                            view.mod_lib.rescan(&view.config);
                            if let Some(sel) = next_selected
                                && view.mod_lib.mods.iter().any(|m| m.name == sel)
                            {
                                view.mod_lib.selected_mod_name = Some(sel);
                            }
                            if !result.cancelled && !result.message.is_empty() {
                                view.action_banner = Some(ActionBanner {
                                    success: result.success,
                                    message: result.message,
                                });
                            }
                            cx.notify();
                            false
                        }
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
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
            self.action_banner = Some(ActionBanner {
                success: false,
                message: "仅支持拖入 .zip、.rar、.7z 压缩包或模组文件夹。".to_string(),
            });
            cx.notify();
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
        self.modal.open_with_text(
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
        self.sync_webview_airspace(cx);
        cx.notify();
    }

    pub(crate) fn advance_import_queue(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let next = match &mut self.modal.active {
            Some(ActiveModal::ImportItem { remaining, .. }) => {
                let first = remaining.pop_front();
                first.map(|item| (item, remaining.clone()))
            }
            _ => None,
        };
        if let Some((item, rest)) = next {
            self.open_import_modal_for(item, rest, window, cx);
        } else {
            self.modal.close();
            self.sync_webview_airspace(cx);
            cx.notify();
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
        let paths = RepoPaths::from_config(&self.config);
        let label = source
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();

        // 若队列仍有下一项，先切至下一项的待确认状态；否则关闭模态框。
        if let Some(next_item) = remaining.pop_front() {
            self.open_import_modal_for(next_item, remaining, window, cx);
        } else {
            self.modal.close();
            self.sync_webview_airspace(cx);
        }

        self.run_mod_task(
            format!("正在导入 {label}……"),
            move |report| {
                report(&format!("正在导入 {label}……"), None);
                let pref = (!preferred_name.is_empty()).then_some(preferred_name.as_str());
                let res = if is_folder {
                    import_folder(&paths, &source, pref)
                } else {
                    import_archive(&paths, &source, pref, keep_archive)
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
        if let Some(files) = rfd::FileDialog::new()
            .set_title("选择要导入的模组压缩包")
            .add_filter("模组压缩包", &["zip", "rar", "7z"])
            .pick_files()
        {
            self.enqueue_imports(files, window, cx);
        }
    }

    pub(crate) fn pick_and_open_package_import(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.guard_not_busy(cx) {
            return;
        }
        if let Some(dir) = rfd::FileDialog::new()
            .set_title("选择待封包的模组源文件夹")
            .pick_folder()
        {
            let default_name = dir
                .file_name()
                .map(|n| sanitize_directory_name(&n.to_string_lossy()))
                .unwrap_or_else(|| "新模组".to_string());
            self.modal.open_with_text(
                ActiveModal::PackageImport { source_dir: dir },
                default_name,
                window,
                cx,
            );
            self.sync_webview_airspace(cx);
            cx.notify();
        }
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
        let paths = RepoPaths::from_config(&self.config);
        self.run_mod_task(
            format!("正在封包并导入 {mod_name}……"),
            move |report| {
                let packaged = match run_native_packager(&source_dir, |msg, pct| {
                    report(msg, Some(((pct as u16 * 85) / 100) as u8));
                }) {
                    Ok(out) => out,
                    Err(error) => {
                        return (OperationResult::err(format!("封包失败：{error:#}")), None);
                    }
                };
                report("正在导入打包产物……", Some(90));
                let res = import_packaged_mod(&paths, &mod_name, &packaged.output_dir);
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
        let Some(item) = self.find_mod_clone(&mod_name) else {
            return;
        };
        let paths = RepoPaths::from_config(&self.config);
        let cats = self.config.categories.clone();
        let exempt = self.config.exclusive_install_exempt_groups.clone();
        self.run_mod_task(
            format!("正在安装 {mod_name}……"),
            move |report| {
                let res = install_mod_exclusively(&paths, &item, &cats, &exempt, |msg, pct| {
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
        let Some(item) = self.find_mod_clone(&mod_name) else {
            return;
        };
        let paths = RepoPaths::from_config(&self.config);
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
        let Some(item) = self.find_mod_clone(&mod_name) else {
            return;
        };
        let paths = RepoPaths::from_config(&self.config);
        self.run_mod_task(
            format!("正在重新安装 {mod_name}……"),
            move |report| {
                report(&format!("正在卸载 {mod_name}……"), Some(15));
                let u = uninstall(&paths, &item);
                if !u.success {
                    return (u, None);
                }
                let res = repository::install(&paths, &item, |pct| {
                    report(&format!("正在安装 {mod_name}……"), Some(20 + (pct * 4) / 5));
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
        let Some(item) = self.find_mod_clone(&mod_name) else {
            return;
        };
        if invalid && item.installed && !self.guard_game_not_running(cx) {
            return;
        }
        let paths = RepoPaths::from_config(&self.config);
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
        let Some(item) = self.find_mod_clone(&mod_name) else {
            return;
        };
        let paths = RepoPaths::from_config(&self.config);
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
        let Some(item) = self.find_mod_clone(&old_name) else {
            return;
        };
        let paths = RepoPaths::from_config(&self.config);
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
        let Some(item) = self.find_mod_clone(&mod_name) else {
            return;
        };
        if item.installed && !self.guard_game_not_running(cx) {
            return;
        }
        let paths = RepoPaths::from_config(&self.config);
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
        let Some(item) = self.find_mod_clone(&mod_name) else {
            return;
        };
        let paths = RepoPaths::from_config(&self.config);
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
        let Some(item) = self.find_mod_clone(&mod_name) else {
            return;
        };
        let paths = RepoPaths::from_config(&self.config);
        self.run_mod_task(
            "正在重命名模组文件……",
            move |_| {
                (
                    rename_mod_file(&paths, &item, &rel_path, &new_file_name),
                    None,
                )
            },
            cx,
        );
    }

    pub(crate) fn start_repackage_mod(&mut self, mod_name: String, cx: &mut Context<Self>) {
        if !self.guard_not_busy(cx) || !self.guard_game_not_running(cx) {
            return;
        }
        let Some(item) = self.find_mod_clone(&mod_name) else {
            return;
        };
        let source_dir = if let Some(reused) =
            resolve_reusable_packaging_source(&self.config, &mod_name)
        {
            reused
        } else {
            let last = last_packaging_path(Path::new(&self.config.backups_directory), &mod_name);
            let mut dialog =
                rfd::FileDialog::new().set_title(format!("重新打包「{mod_name}」：选择源文件夹"));
            if !last.is_empty() && Path::new(&last).is_dir() {
                dialog = dialog.set_directory(&last);
            }
            let Some(picked) = dialog.pick_folder() else {
                return;
            };
            picked
        };

        let cfg = self.config.clone();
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
    }

    pub(crate) fn start_add_from_archive(&mut self, mod_name: String, cx: &mut Context<Self>) {
        if !self.guard_not_busy(cx) || !self.guard_game_not_running(cx) {
            return;
        }
        let Some(item) = self.find_mod_clone(&mod_name) else {
            return;
        };
        let Some(archive) = rfd::FileDialog::new()
            .set_title(format!("向「{mod_name}」添加文件：选择压缩包"))
            .add_filter("模组压缩包", &["zip", "rar", "7z"])
            .pick_file()
        else {
            return;
        };
        let paths = RepoPaths::from_config(&self.config);
        self.run_mod_task(
            format!("正在向 {mod_name} 合并文件……"),
            move |_| (add_from_archive(&paths, &item, &archive, false), None),
            cx,
        );
    }

    pub(crate) fn start_replace_from_archive(&mut self, mod_name: String, cx: &mut Context<Self>) {
        if !self.guard_not_busy(cx) || !self.guard_game_not_running(cx) {
            return;
        }
        let Some(item) = self.find_mod_clone(&mod_name) else {
            return;
        };
        let Some(archive) = rfd::FileDialog::new()
            .set_title(format!("更新「{mod_name}」源文件：选择新版本压缩包"))
            .add_filter("模组压缩包", &["zip", "rar", "7z"])
            .pick_file()
        else {
            return;
        };
        let paths = RepoPaths::from_config(&self.config);
        self.run_mod_task(
            format!("正在更新 {mod_name} 源文件……"),
            move |_| (replace_from_archive(&paths, &item, &archive, false), None),
            cx,
        );
    }

    pub(crate) fn start_export_zip(&mut self, mod_name: String, cx: &mut Context<Self>) {
        if !self.guard_not_busy(cx) {
            return;
        }
        let Some(item) = self.find_mod_clone(&mod_name) else {
            return;
        };
        let Some(dest) = rfd::FileDialog::new()
            .set_title(format!("导出「{mod_name}」为 ZIP"))
            .set_file_name(format!("{mod_name}.zip"))
            .add_filter("ZIP 压缩包", &["zip"])
            .save_file()
        else {
            return;
        };
        self.run_mod_task(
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
        if !self.guard_not_busy(cx) || !self.guard_game_not_running(cx) {
            return;
        }
        let cfg = self.config.clone();
        let cat = self.mod_lib.selected_category.clone();
        let label = if install_mode {
            "全部安装"
        } else {
            "全部卸载"
        };
        self.run_mod_task(
            format!("正在对「{cat}」执行{label}……"),
            move |report| {
                let res = change_installation_for_all(&cfg, install_mode, &cat, |msg, pct| {
                    report(msg, Some(pct));
                });
                (res, None)
            },
            cx,
        );
    }

    pub(crate) fn start_batch_action(
        &mut self,
        action: BatchModAction,
        names: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        if names.is_empty() || !self.guard_not_busy(cx) || !self.guard_game_not_running(cx) {
            return;
        }
        let cfg = self.config.clone();
        self.mod_lib.selected_batch.clear();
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
        let launcher = PathBuf::from(&self.config.game_launcher);
        if !launcher.is_file() {
            let msg = format!("找不到游戏启动器：{}", launcher.display());
            AppLogger::global().warning(msg.clone());
            self.action_banner = Some(ActionBanner {
                success: false,
                message: msg,
            });
            cx.notify();
            return;
        }
        match Command::new(&launcher).spawn() {
            Ok(_) => {
                AppLogger::global().info(format!("已启动游戏启动器：{}", launcher.display()));
                self.action_banner = Some(ActionBanner {
                    success: true,
                    message: "已启动游戏启动器，主窗口已自动最小化。".to_string(),
                });
                self.bg_suspended = true;
                if let Some(handle) = &self.bg_handle {
                    handle.set_suspended(true);
                }
                window.minimize_window();
            }
            Err(error) => {
                let msg = format!("无法启动游戏启动器：{error}");
                AppLogger::global().error(msg.clone());
                self.action_banner = Some(ActionBanner {
                    success: false,
                    message: msg,
                });
            }
        }
        cx.notify();
    }
}
