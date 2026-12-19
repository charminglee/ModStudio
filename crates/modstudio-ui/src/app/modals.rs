//! 统一暗暖墨模态弹层（严格对齐原版 `.dialog-panel`：`#272623` 主体、`#302d28` 头部、`#24231f` 页脚、`2px solid #82796c` 框）。
//!
//! 集成 280ms `--motion-out` 弹入、160ms `ease-in` 退场保留快照与 240ms 开关滑块过渡。

use modstudio_ui_kit::theme::{ResolvedTheme, ThemeManager};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Instant;

use crate::features::community::DownloadFile;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use modstudio_core::cache::{CacheKind, format_bytes};
use modstudio_core::config::AppConfigPatch;
use modstudio_mods::BatchModAction;
use modstudio_mods::operations::RunningGame;
use modstudio_ui_kit::button::{Button, ButtonVariant};
use modstudio_ui_kit::feedback::Dialog;
use modstudio_ui_kit::form::{ControlSurface, InputState, TextInput, Toggle, ToggleKind};

use crate::ModStudioApp;
use modstudio_ui_kit::motion::{PresenceTransition, fade};

/// 当前打开的模态对话框种类。
#[derive(Debug, Clone)]
pub enum ActiveModal {
    ConfirmEndGame {
        description: String,
        process: Rc<RefCell<Option<RunningGame>>>,
    },
    InstallChoice {
        request: modstudio_mods::operations::BatchInstall,
        selection: Option<usize>,
    },
    /// 拖拽或选择压缩包／文件夹导入队列确认。
    ImportItem {
        source: PathBuf,
        is_folder: bool,
        keep_archive: bool,
        remaining: VecDeque<PathBuf>,
    },
    /// 原生封包后导入新模组。
    PackageImport { source_dir: PathBuf },
    /// 重命名模组。
    RenameMod { mod_name: String },
    /// 重命名整合包子模组。
    RenameSubMod {
        mod_name: String,
        child_name: String,
    },
    RenameFile {
        mod_name: String,
        rel_path: String,
        is_package_file: bool,
    },
    /// 确认永久删除单个模组。
    ConfirmDeleteMod { mod_name: String },
    /// 确认批量永久删除多个模组。
    ConfirmBatchDelete { mod_names: Vec<String> },
    /// 社区下载（GameBanana 与 AyakaMods 共享）命名与自动安装确认。
    CommunityDownload {
        file: DownloadFile,
        auto_install: bool,
    },
    /// 清除应用缓存选择与确认（严格对齐原版 `SettingsView` 清除缓存对话框）。
    ClearCache {
        selection: Vec<CacheKind>,
        clearing: bool,
    },
}

pub struct ModalState {
    presence: PresenceTransition<ActiveModal>,
    overlay_presence: PresenceTransition<()>,
    pub text_input: Entity<InputState>,
}

impl ModalState {
    pub fn new(window: &mut Window, cx: &mut Context<ModStudioApp>) -> Self {
        let text_input = cx.new(|cx| InputState::new(window, cx).placeholder("请输入名称……"));
        let motion = ThemeManager::current(cx).motion;
        Self {
            presence: PresenceTransition::new(motion.dialog),
            overlay_presence: PresenceTransition::new(motion.scrim),
            text_input,
        }
    }

    pub fn is_open(&self) -> bool {
        self.presence.is_open()
    }

    pub fn is_mounted(&self) -> bool {
        self.presence.is_mounted()
    }

    pub fn active_mut(&mut self) -> Option<&mut ActiveModal> {
        self.presence.active_mut()
    }

    pub fn has_text_input(&self) -> bool {
        matches!(
            self.presence.value(),
            Some(
                ActiveModal::ImportItem { .. }
                    | ActiveModal::PackageImport { .. }
                    | ActiveModal::RenameMod { .. }
                    | ActiveModal::RenameSubMod { .. }
                    | ActiveModal::RenameFile { .. }
                    | ActiveModal::CommunityDownload { .. }
            )
        )
    }

    pub fn is_closing_locked(&self) -> bool {
        matches!(
            self.presence.value(),
            Some(ActiveModal::ClearCache { clearing: true, .. })
        )
    }

    pub fn is_clear_cache_open(&self) -> bool {
        matches!(self.presence.value(), Some(ActiveModal::ClearCache { .. }))
    }

    pub fn open(&mut self, modal: ActiveModal, now: Instant) {
        self.presence.open(modal, now);
        self.overlay_presence.open((), now);
    }

    pub fn open_with_text(
        &mut self,
        modal: ActiveModal,
        initial_text: impl Into<String>,
        now: Instant,
        window: &mut Window,
        cx: &mut Context<ModStudioApp>,
    ) {
        let text = initial_text.into();
        self.text_input
            .update(cx, |state, cx| state.set_value(text, window, cx));
        self.presence.open(modal, now);
        self.overlay_presence.open((), now);
    }

    pub fn close(&mut self, now: Instant) {
        self.presence.close(now);
        self.overlay_presence.close(now);
    }

    pub fn advance_motion(&mut self, now: Instant) -> bool {
        let a = self.presence.advance(now);
        let b = self.overlay_presence.advance(now);
        a || b
    }
}

pub fn render_active_modal(
    app: &ModStudioApp,
    cx: &mut Context<ModStudioApp>,
) -> Option<impl IntoElement + use<>> {
    let theme = ThemeManager::current(cx);
    let ty = theme.typography;
    let d = theme.dimensions;
    let now = app.frame_now;
    let frame = app.modal.presence.sample(now)?;
    let modal = frame.value.clone();
    let interactive = !frame.exiting;
    let busy_notice = cx
        .global::<crate::app::Session>()
        .busy_activity
        .as_ref()
        .map(|_| "当前有后台模组任务正在执行，请稍候……");
    let dialog_input = || {
        TextInput::new(&app.modal.text_input)
            .surface(ControlSurface::Inverse)
            .disabled(!interactive)
    };
    let colors = theme.colors;

    let progress = fade(frame.progress);
    let overlay_progress = app
        .modal
        .overlay_presence
        .sample(now)
        .map(|f| fade(f.progress))
        .unwrap_or(progress);
    let overlay_bg = colors.overlay.opacity(overlay_progress);
    let panel_offset_y = if frame.exiting {
        0.0
    } else {
        (1.0 - progress) * 8.0
    };
    let panel_width = if frame.exiting {
        500.0
    } else {
        500.0 * (0.985 + 0.015 * progress)
    };

    let overlay_can_dismiss = interactive
        && matches!(
            modal,
            ActiveModal::ClearCache {
                clearing: false,
                ..
            }
        );

    let panel = match modal {
        ActiveModal::ImportItem {
            source,
            is_folder,
            keep_archive,
            remaining,
        } => {
            let queue_hint = if remaining.is_empty() {
                String::new()
            } else {
                format!("（队列中还有 {} 项）", remaining.len())
            };
            let title = format!(
                "{}{queue_hint}",
                if is_folder {
                    "导入模组文件夹"
                } else {
                    "重命名模组"
                }
            );
            let desc = format!(
                "来源：{}\n模组名称需符合「角色名-二级名称」格式才能自动归类到对应分类。",
                source.display()
            );

            let switch_row = (!is_folder).then(|| {
                dialog_switch_row(
                    theme,
                    "modal-toggle-keep",
                    "导入后删除原压缩包",
                    !keep_archive,
                    interactive,
                    cx.listener(|this, &checked: &bool, _, cx| {
                        if let Some(ActiveModal::ImportItem { keep_archive, .. }) =
                            this.modal.active_mut()
                        {
                            *keep_archive = !checked;
                            cx.notify();
                        }
                    }),
                )
            });

            let skip_btn = Button::new("modal-import-skip")
                .label(if remaining.is_empty() {
                    "取消"
                } else {
                    "跳过此项"
                })
                .variant(ButtonVariant::Secondary)
                .disabled(!interactive)
                .on_click(cx.listener(|this, _, window, cx| {
                    this.advance_import_queue(window, cx);
                }));
            let src = source.clone();
            let rem_clone = remaining.clone();
            let confirm_btn = Button::new("modal-import-confirm")
                .label("确认导入")
                .variant(ButtonVariant::Primary)
                .disabled(!interactive)
                .on_click(cx.listener(move |this, _, window, cx| {
                    let name = this.modal.text_input.read(cx).value().trim().to_string();
                    if name.is_empty() {
                        return;
                    }
                    this.confirm_import_item(
                        src.clone(),
                        is_folder,
                        keep_archive,
                        name,
                        rem_clone.clone(),
                        window,
                        cx,
                    );
                }));

            Dialog::new("modal-import", title)
                .description(desc)
                .body(dialog_input())
                .when_some(switch_row, Dialog::body)
                .when_some(busy_notice, Dialog::notice)
                .action(skip_btn)
                .action(confirm_btn)
        }
        ActiveModal::PackageImport { source_dir } => {
            let desc = format!(
                "源目录：{}\n将依次执行 Morph Target 修复、repak V11 压包与 retoc UE5.6 IO Store 封包。",
                source_dir.display()
            );
            let cancel_btn = Button::new("modal-cancel")
                .label("取消")
                .variant(ButtonVariant::Secondary)
                .disabled(!interactive)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.close_modal(cx);
                }));
            let dir = source_dir.clone();
            let confirm_btn = Button::new("modal-pkg-confirm")
                .label("开始打包并导入")
                .variant(ButtonVariant::Primary)
                .disabled(!interactive)
                .on_click(cx.listener(move |this, _, _, cx| {
                    let name = this.modal.text_input.read(cx).value().trim().to_string();
                    if name.is_empty() {
                        return;
                    }
                    this.close_modal(cx);
                    this.start_package_and_import(dir.clone(), name, cx);
                }));
            Dialog::new("modal-package", "原生打包并导入模组")
                .description(desc)
                .body(dialog_input())
                .when_some(busy_notice, Dialog::notice)
                .action(cancel_btn)
                .action(confirm_btn)
        }
        ActiveModal::RenameMod { mod_name } => {
            let desc = format!("原名称：{mod_name}");
            let cancel_btn = Button::new("modal-cancel")
                .label("取消")
                .variant(ButtonVariant::Secondary)
                .disabled(!interactive)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.close_modal(cx);
                }));
            let old_name = mod_name.clone();
            let confirm_btn = Button::new("modal-rename-mod-confirm")
                .label("确定")
                .variant(ButtonVariant::Primary)
                .disabled(!interactive)
                .on_click(cx.listener(move |this, _, _, cx| {
                    let next = this.modal.text_input.read(cx).value().trim().to_string();
                    if next.is_empty() {
                        return;
                    }
                    this.close_modal(cx);
                    this.start_rename_mod(old_name.clone(), next, cx);
                }));
            Dialog::new("modal-rename-mod", "重命名模组")
                .description(desc)
                .body(dialog_input())
                .when_some(busy_notice, Dialog::notice)
                .action(cancel_btn)
                .action(confirm_btn)
        }
        ActiveModal::RenameSubMod {
            mod_name,
            child_name,
        } => {
            let desc = format!("所属整合包：{mod_name}\n原名称：{child_name}");
            let cancel_btn = Button::new("modal-cancel")
                .label("取消")
                .variant(ButtonVariant::Secondary)
                .disabled(!interactive)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.close_modal(cx);
                }));
            let m_name = mod_name.clone();
            let c_name = child_name.clone();
            let confirm_btn = Button::new("modal-rename-sub-confirm")
                .label("确定")
                .variant(ButtonVariant::Primary)
                .disabled(!interactive)
                .on_click(cx.listener(move |this, _, _, cx| {
                    let next = this.modal.text_input.read(cx).value().trim().to_string();
                    if next.is_empty() {
                        return;
                    }
                    this.close_modal(cx);
                    this.start_rename_sub_mod(m_name.clone(), c_name.clone(), next, cx);
                }));
            Dialog::new("modal-rename-sub", "重命名子模组")
                .description(desc)
                .body(dialog_input())
                .when_some(busy_notice, Dialog::notice)
                .action(cancel_btn)
                .action(confirm_btn)
        }
        ActiveModal::RenameFile {
            mod_name,
            rel_path,
            is_package_file,
        } => {
            let desc = if is_package_file {
                let suffix = &super::Session::config(cx).game.rename_suffix;
                let mut message = format!(
                    "文件：{rel_path}\n将自动联动重命名同目录的 .pak、.ucas 和 .utoc 文件。"
                );
                if !suffix.is_empty() {
                    message.push_str(&format!("文件主名须以「{suffix}」结尾。"));
                }
                message
            } else {
                format!("文件：{rel_path}")
            };
            let cancel_btn = Button::new("modal-cancel")
                .label("取消")
                .variant(ButtonVariant::Secondary)
                .disabled(!interactive)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.close_modal(cx);
                }));
            let m_name = mod_name.clone();
            let r_path = rel_path.clone();
            let confirm_btn = Button::new("modal-rename-file-confirm")
                .label("确定")
                .variant(ButtonVariant::Primary)
                .disabled(!interactive)
                .on_click(cx.listener(move |this, _, _, cx| {
                    let next = this.modal.text_input.read(cx).value().trim().to_string();
                    if next.is_empty() {
                        return;
                    }
                    this.close_modal(cx);
                    this.start_rename_file(m_name.clone(), r_path.clone(), next, cx);
                }));
            Dialog::new("modal-rename-file", "重命名文件")
                .description(desc)
                .body(dialog_input())
                .when_some(busy_notice, Dialog::notice)
                .action(cancel_btn)
                .action(confirm_btn)
        }
        ActiveModal::ConfirmEndGame { description, process } => {
            let cancel = Button::new("modal-cancel")
                .label("取消")
                .variant(ButtonVariant::Secondary)
                .disabled(!interactive)
                .on_click(cx.listener(|this, _, _, cx| this.close_modal(cx)));
            let confirm = Button::new("modal-end-game-confirm")
                .label("结束进程")
                .variant(ButtonVariant::Danger)
                .disabled(!interactive || busy_notice.is_some())
                .on_click(cx.listener(move |this, _, window, cx| {
                    if cx.global::<crate::app::Session>().busy_activity.is_none()
                        && let Some(process) = process.borrow_mut().take()
                    {
                        this.close_modal(cx);
                        this.end_game(process, window, cx, |app, _, cx| {
                            app.show_toast(true, "游戏进程已结束。", cx);
                        });
                    }
                }));
            Dialog::new("modal-end-game", "结束游戏进程")
                .body(div().text_size(ty.body).child(description))
                .when_some(busy_notice, Dialog::notice)
                .action(cancel)
                .action(confirm)
        }
        ActiveModal::ConfirmDeleteMod { mod_name } => {
            let desc =
                format!("将永久删除“{mod_name}”的备份文件及已安装的模组文件。此操作无法撤销。");
            let cancel_btn = Button::new("modal-cancel")
                .label("取消")
                .variant(ButtonVariant::Secondary)
                .disabled(!interactive)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.close_modal(cx);
                }));
            let target = mod_name.clone();
            let confirm_btn = Button::new("modal-delete-confirm")
                .label("删除")
                .variant(ButtonVariant::Danger)
                .disabled(!interactive)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.close_modal(cx);
                    this.start_remove_mod(target.clone(), cx);
                }));
            Dialog::new("modal-delete", "删除模组")
                .body(div().text_size(ty.body).child(desc))
                .when_some(busy_notice, Dialog::notice)
                .action(cancel_btn)
                .action(confirm_btn)
        }
        ActiveModal::InstallChoice { request, selection } => {
            let (index, group) = request.pending()?;
            let count = request.conflicts.len();
            let mut options = div()
                .id(("install-candidates", index))
                .max_h(px(230.))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(d.control_gap * 0.5);
            for (idx, (name, installed)) in group.candidates.iter().enumerate() {
                let checked = selection == Some(idx);
                let label = if *installed {
                    format!("{name}（已安装）")
                } else {
                    name.clone()
                };
                options = options.child(
                    div()
                        .id(("install-choice", idx))
                        .debug_selector(move || format!("install-choice-{idx}"))
                        .flex_shrink_0()
                        .rounded(d.control_radius)
                        .p_2()
                        .flex()
                        .items_center()
                        .gap_2()
                        .bg(if checked {
                            colors.accent
                        } else {
                            colors.inverse_header
                        })
                        .when(interactive, |el| {
                            el.cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(ActiveModal::InstallChoice { selection, .. }) =
                                        this.modal.active_mut()
                                    {
                                        *selection = Some(idx);
                                        cx.notify();
                                    }
                                }))
                        })
                        .child(
                            div()
                                .size(px(14.))
                                .rounded_full()
                                .border(d.border)
                                .border_color(colors.canvas)
                                .when(checked, |el| el.bg(colors.canvas)),
                        )
                        .child(label),
                );
            }
            let cancel = Button::new("modal-cancel")
                .label("取消")
                .variant(ButtonVariant::Secondary)
                .disabled(!interactive)
                .on_click(cx.listener(|this, _, _, cx| this.close_modal(cx)));
            let last = index + 1 == count;
            let confirm = Button::new("install-choice-next")
                .label(if last { "确认安装" } else { "下一组" })
                .variant(ButtonVariant::Primary)
                .disabled(!interactive || selection.is_none())
                .on_click(cx.listener(move |this, _, _, cx| {
                    let Some(ActiveModal::InstallChoice {
                        request,
                        selection: Some(selected),
                    }) = this.modal.active_mut()
                    else {
                        return;
                    };
                    let group = &mut request.conflicts[index];
                    group.selected = Some(group.candidates[*selected].0.clone());
                    let request = request.clone();
                    if last {
                        this.close_modal(cx);
                    }
                    this.install_batch(request, cx);
                }));
            Dialog::new(
                "modal-install-choice",
                format!("选择要安装的模组（{}／{count}）", index + 1),
            )
            .description(format!(
                "{} · {}　同组只能安装一个模组。",
                group.category, group.group
            ))
            .body(options)
            .action(cancel)
            .action(confirm)
        }
        ActiveModal::ConfirmBatchDelete { mod_names } => {
            let preview = mod_names
                .iter()
                .take(6)
                .cloned()
                .collect::<Vec<_>>()
                .join("\n");
            let desc = format!(
                "将永久删除选中的 {} 个模组的备份文件及已安装的模组文件：\n{preview}\n此操作无法撤销。",
                mod_names.len()
            );
            let cancel_btn = Button::new("modal-cancel")
                .label("取消")
                .variant(ButtonVariant::Secondary)
                .disabled(!interactive)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.close_modal(cx);
                }));
            let targets = mod_names.clone();
            let confirm_btn = Button::new("modal-batch-delete-confirm")
                .label("删除")
                .variant(ButtonVariant::Danger)
                .disabled(!interactive)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.close_modal(cx);
                    this.start_batch_action(BatchModAction::Remove, targets.clone(), cx);
                }));
            Dialog::new("modal-batch-delete", "删除模组")
                .body(div().text_size(ty.body).child(desc))
                .when_some(busy_notice, Dialog::notice)
                .action(cancel_btn)
                .action(confirm_btn)
        }
        ActiveModal::CommunityDownload { file, auto_install } => {
            let source = file.source();
            let file_name = &file.name;
            let size_hint = file
                .size
                .map(|s| format!("（{}）", format_bytes(s)))
                .unwrap_or_default();
            let ready = super::Session::config(cx).library_ready();
            let desc = if ready {
                format!("即将下载 {file_name}{size_hint}，请输入保存到模组库的名称。")
            } else {
                "当前游戏尚未配置模组库，请先补全游戏规则和模组目录。".to_owned()
            };
            let switch_row = dialog_switch_row(
                theme,
                "modal-community-auto-install",
                "下载完成后安装",
                auto_install,
                interactive,
                cx.listener(|this, &checked: &bool, window, cx| {
                    if let Some(ActiveModal::CommunityDownload { auto_install, .. }) =
                        this.modal.active_mut()
                    {
                        *auto_install = checked;
                        this.apply_config_patch(
                            AppConfigPatch {
                                gamebanana_install_after_download: Some(checked),
                                ..AppConfigPatch::default()
                            },
                            window,
                            cx,
                        );
                        cx.notify();
                    }
                }),
            );
            let cancel_btn = Button::new("modal-cancel")
                .label("取消")
                .variant(ButtonVariant::Secondary)
                .disabled(!interactive)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.close_modal(cx);
                }));
            let confirm_btn = Button::new("modal-community-dl-confirm")
                .label("开始下载")
                .variant(ButtonVariant::Primary)
                .disabled(!interactive || !ready)
                .on_click(cx.listener(move |this, _, window, cx| {
                    let mod_name = this.modal.text_input.read(cx).value().trim().to_string();
                    if mod_name.is_empty() {
                        return;
                    }
                    this.close_modal(cx);
                    this.community_page(window, cx).update(cx, |page, cx| {
                        page.start_community_download(file.clone(), mod_name, auto_install, cx)
                    });
                }));
            Dialog::new("modal-download", format!("下载 {} 模组", source.label()))
                .description(desc)
                .body(dialog_input())
                .body(switch_row)
                .when_some(busy_notice, Dialog::notice)
                .action(cancel_btn)
                .action(confirm_btn)
        }
        ActiveModal::ClearCache {
            selection,
            clearing,
        } => {
            let mut list = div().flex().flex_col();
            for (idx, kind) in CacheKind::ALL.into_iter().enumerate() {
                let checked = selection.contains(&kind);
                let row_interactive = interactive && !clearing;
                let size_text = app.cache_sizes(cx).format_kind(kind);

                let toggle = move |this: &mut ModStudioApp, cx: &mut Context<ModStudioApp>| {
                    if let Some(ActiveModal::ClearCache {
                        selection,
                        clearing: false,
                    }) = this.modal.active_mut()
                    {
                        if let Some(pos) = selection.iter().position(|&item| item == kind) {
                            selection.remove(pos);
                        } else {
                            selection.push(kind);
                        }
                        cx.notify();
                    }
                };
                let checkbox = Toggle::new(
                    gpui_kit::SharedString::from(format!("modal-cache-check-{idx}")),
                    ToggleKind::Checkbox,
                    kind.label(),
                )
                .surface(ControlSurface::Inverse)
                .checked(checked)
                .disabled(!row_interactive)
                .on_change(cx.listener(move |this, _, _, cx| toggle(this, cx)));

                let row = div()
                    .id(("modal-cache-item", idx))
                    .debug_selector(|| format!("modal-cache-item-{idx}"))
                    .flex()
                    .items_center()
                    .gap(d.block_gap)
                    .when(idx > 0, |r| {
                        r.pt(px(12.0))
                            .border_t(d.border)
                            .border_color(colors.inverse_rule)
                    })
                    .when(idx + 1 < CacheKind::ALL.len(), |r| r.pb(px(12.0)))
                    .when(clearing, |r| r.opacity(theme.elevation.busy_opacity))
                    .when(row_interactive, |r| {
                        r.cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                toggle(this, cx);
                            }))
                    })
                    .child(checkbox)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(ty.body)
                            .font_weight(ty.medium)
                            .text_color(colors.canvas)
                            .child(kind.label()),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_size(ty.body)
                            .text_color(colors.inverse_text_muted)
                            .child(size_text),
                    );
                list = list.child(row);
            }

            let cancel_disabled = clearing;
            let confirm_disabled = clearing || selection.is_empty();
            let cancel_btn = Button::new("modal-cancel")
                .label("取消")
                .variant(ButtonVariant::Secondary)
                .disabled(!interactive || cancel_disabled)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.close_modal(cx);
                }));

            let confirm_btn = Button::new("modal-clear-cache-confirm")
                .label(if clearing {
                    "正在清理…"
                } else {
                    "清理所选项目"
                })
                .variant(ButtonVariant::Danger)
                .disabled(!interactive || confirm_disabled)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.start_clear_cache(cx);
                }));

            Dialog::new("modal-clear-cache", "清除缓存")
                .description("勾选需要清理的项目。")
                .body(list)
                .action(cancel_btn)
                .action(confirm_btn)
        }
    };

    Some(
        div()
            .id("modal-overlay-root")
            .absolute()
            .inset_0()
            .bg(overlay_bg)
            .flex()
            .items_center()
            .justify_center()
            .p(px(20.0))
            .when(overlay_can_dismiss, |overlay| {
                overlay.on_click(cx.listener(|this, _, _, cx| this.close_modal(cx)))
            })
            .child(
                div()
                    .relative()
                    .w(px(panel_width))
                    .max_w_full()
                    .top(px(panel_offset_y))
                    .opacity(progress)
                    .child(panel),
            ),
    )
}

fn dialog_switch_row<F>(
    theme: &ResolvedTheme,
    id: &'static str,
    label: &'static str,
    checked: bool,
    interactive: bool,
    on_change: F,
) -> impl IntoElement + use<F>
where
    F: Fn(&bool, &mut Window, &mut gpui_kit::App) + 'static,
{
    let colors = &theme.colors;
    let ty = theme.typography;
    let d = theme.dimensions;
    div()
        .pt(px(12.0))
        .border_t(d.border)
        .border_color(colors.inverse_rule)
        .flex()
        .items_center()
        .justify_between()
        .gap(d.block_gap)
        .child(
            div()
                .text_size(ty.body)
                .text_color(colors.canvas)
                .child(label),
        )
        .child(
            Toggle::new(id, ToggleKind::Switch, label)
                .surface(ControlSurface::Inverse)
                .checked(checked)
                .disabled(!interactive)
                .on_change(on_change),
        )
}
