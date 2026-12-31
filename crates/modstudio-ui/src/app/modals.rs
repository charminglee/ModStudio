//! 统一暗暖墨模态弹层（严格对齐原版 `.dialog-panel`：`#272623` 主体、`#302d28` 头部、`#24231f` 页脚、`2px solid #82796c` 框）。
//!
//! 集成 280ms `--motion-out` 弹入、160ms `ease-in` 退场保留快照与 240ms 开关滑块过渡。

use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Instant;

use modstudio_core::cache::{CacheKind, format_bytes};
use modstudio_core::config::AppConfigPatch;
use modstudio_mods::BatchModAction;
use modstudio_mods::operations::RunningGame;
use nyui::components::{Button, ButtonVariant, Dialog, InputEvent, InputState, Surface, TextInput, Toggle, ToggleKind};
use nyui::gpui::prelude::FluentBuilder as _;
use nyui::gpui::{
    self,
    App,
    AppContext as _,
    Context,
    Div,
    ElementId,
    Entity,
    InteractiveElement as _,
    IntoElement,
    ParentElement as _,
    Role,
    SharedString,
    Stateful,
    StatefulInteractiveElement as _,
    Styled as _,
    Window,
    div,
    px,
};
use nyui::theme::ThemeManager;

use super::Session;
use super::updates::{VersionDialog, VersionTarget};
use crate::ModStudioApp;
use crate::features::community::DownloadFile;
use crate::motion::{PresenceTransition, fade};
use crate::themes::ResolvedTheme;

/// 当前打开的模态对话框种类。
#[derive(Debug, Clone)]
pub enum ActiveModal {
    Versions(Box<VersionDialog>),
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
    PackageImport {
        source_dir: PathBuf,
    },
    /// 重命名模组。
    RenameMod {
        mod_name: String,
    },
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
    ConfirmDeleteMod {
        mod_name: String,
    },
    /// 确认批量永久删除多个模组。
    ConfirmBatchDelete {
        mod_names: Vec<String>,
    },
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

impl ActiveModal {
    fn version_target(&self) -> Option<&VersionTarget> {

        let Self::Versions(dialog) = self else {

            return None;
        };

        let VersionDialog::Select { target, .. } = dialog.as_ref() else {

            return None;
        };

        Some(target)
    }

    fn requires_name(&self) -> bool {

        matches!(
            self,
            Self::ImportItem { .. }
                | Self::PackageImport { .. }
                | Self::RenameMod { .. }
                | Self::RenameSubMod { .. }
                | Self::RenameFile { .. }
                | Self::CommunityDownload { .. }
        )
    }

    fn can_confirm(&self, cx: &App) -> bool {
        match self {
            Self::Versions(dialog) => dialog.can_confirm(),
            Self::ConfirmEndGame { .. } => cx.global::<Session>().busy_activity.is_none(),
            Self::InstallChoice { selection, .. } => selection.is_some(),
            Self::CommunityDownload { .. } => Session::config(cx).library_ready(),
            Self::ClearCache { selection, clearing } => !clearing && !selection.is_empty(),
            _ => true,
        }
    }
}

pub struct ModalState {
    presence: PresenceTransition<ActiveModal>,
    overlay_presence: PresenceTransition<()>,
    pub text_input: Entity<InputState>,
}

impl ModalState {
    pub fn new(window: &mut Window, cx: &mut Context<ModStudioApp>) -> Self {
        let text_input = cx.new(|cx| InputState::new(window, cx).placeholder("请输入名称……"));

        cx.subscribe(&text_input, |app, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                match app.modal.presence.value().and_then(ActiveModal::version_target) {
                    Some(VersionTarget::Manage { .. }) => app.change_version_query(cx),
                    Some(VersionTarget::Library(_)) => app.filter_library_targets(cx),
                    _ => {},
                }
            }
        })
        .detach();
        let motion = crate::themes::current(cx).motion;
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
        self.presence.value().is_some_and(|modal| {

            modal.requires_name()
                || matches!(
                    modal.version_target(),
                    Some(VersionTarget::Manage { .. } | VersionTarget::Library(_))
                )
        })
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

        let hint = match modal.version_target() {
            Some(VersionTarget::Manage { .. }) => "搜索模组名称或输入数字 ID",
            Some(VersionTarget::Library(_)) => "搜索模组库中的模组名称",
            _ => "请输入名称……",
        };
        self.text_input.update(cx, |state, cx| {
            state.set_placeholder(hint, window, cx);
            state.set_value(text, window, cx);
        });
        self.presence.open(modal, now);
        self.overlay_presence.open((), now);
    }

    pub fn close(&mut self, now: Instant) {
        if let Some(ActiveModal::Versions(dialog)) = self.active_mut()
            && let VersionDialog::Review(review) = dialog.as_ref()
        {
            let _ = review.result.send(modstudio_mods::repository::updates::UpdateChoice::Skip);
        }
        self.presence.close(now);
        self.overlay_presence.close(now);
    }

    pub fn advance_motion(&mut self, now: Instant) -> bool {
        let a = self.presence.advance(now);
        let b = self.overlay_presence.advance(now);
        a || b
    }
}

impl ModStudioApp {
    pub(super) fn confirm_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(modal) = self.modal.active_mut().filter(|modal| modal.can_confirm(cx)).cloned() else {
            return;
        };
        let name = self.modal.text_input.read(cx).value().trim().to_owned();

        if name.is_empty() && modal.requires_name() {
            return;
        }

        match modal {
            ActiveModal::Versions(dialog) => self.confirm_versions(*dialog, name, window, cx),
            ActiveModal::ImportItem {
                source,
                is_folder,
                keep_archive,
                remaining,
            } => self.confirm_import_item(source, is_folder, keep_archive, name, remaining, window, cx),
            ActiveModal::PackageImport { source_dir } => {
                self.close_modal(cx);
                self.start_package_and_import(source_dir, name, cx);
            },
            ActiveModal::RenameMod { mod_name } => {
                self.close_modal(cx);
                self.start_rename_mod(mod_name, name, cx);
            },
            ActiveModal::RenameSubMod { mod_name, child_name } => {
                self.close_modal(cx);
                self.start_rename_sub_mod(mod_name, child_name, name, cx);
            },
            ActiveModal::RenameFile { mod_name, rel_path, .. } => {
                self.close_modal(cx);
                self.start_rename_file(mod_name, rel_path, name, cx);
            },
            ActiveModal::ConfirmEndGame { process, .. } => {
                if let Some(process) = process.borrow_mut().take() {
                    self.close_modal(cx);
                    self.end_game(process, window, cx, |app, _, cx| {
                        app.show_toast(true, "游戏进程已结束。", cx);
                    });
                }
            },
            ActiveModal::ConfirmDeleteMod { mod_name } => {
                self.close_modal(cx);
                self.start_remove_mod(mod_name, cx);
            },
            ActiveModal::InstallChoice { mut request, selection } => {
                let Some((index, group)) = request.pending() else {
                    return;
                };
                let Some((choice, _)) = selection.and_then(|i| group.candidates.get(i)) else {
                    return;
                };
                request.conflicts[index].selected = Some(choice.clone());
                if request.pending().is_none() {
                    self.close_modal(cx);
                }
                self.install_batch(request, cx);
            },
            ActiveModal::ConfirmBatchDelete { mod_names } => {
                self.close_modal(cx);
                self.start_batch_action(BatchModAction::Remove, mod_names, cx);
            },
            ActiveModal::CommunityDownload { file, auto_install } => {
                self.close_modal(cx);
                self.community_page(window, cx).update(cx, |page, cx| {
                    page.start_community_download(file, name, auto_install, cx)
                });
            },
            ActiveModal::ClearCache { .. } => self.start_clear_cache(cx),
        }
    }
}

pub fn render_active_modal(app: &ModStudioApp, cx: &mut Context<ModStudioApp>) -> Option<impl IntoElement+use<>> {
    let controls = ThemeManager::current(cx);
    let theme = &crate::themes::resolve(&controls);
    let ty = theme.typography;
    let d = theme.dimensions;
    let now = app.frame_now;
    let frame = app.modal.presence.sample(now)?;
    let modal = frame.value;
    let interactive = !frame.exiting;
    let busy_notice = cx
        .global::<Session>()
        .busy_activity
        .as_ref()
        .map(|_| "当前有后台模组任务正在执行，请稍候……");
    let dialog_input = || {
        TextInput::new(&app.modal.text_input)
            .surface(Surface::Inverse)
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
    let panel_scale = if frame.exiting {
        1.0
    } else {
        0.985 + 0.015 * progress
    };
    let container = match modal {
        ActiveModal::Versions(dialog) if matches!(dialog.as_ref(), VersionDialog::Notes { plan: None, .. }) => {
            div()
                .min_w(px(320.0 * panel_scale))
                .max_w(px(1220.0 * panel_scale))
        },
        _ => div().w(px(500.0 * panel_scale)).max_w_full(),
    };

    let can_dismiss = interactive && !app.modal.is_closing_locked();
    let cancel_button = || {
        Button::new("modal-cancel")
            .label("取消")
            .variant(ButtonVariant::Secondary)
            .disabled(!can_dismiss)
            .on_click(cx.listener(|this, _, _, cx| this.close_modal(cx)))
    };
    let can_confirm = modal.can_confirm(cx);
    let confirm_button = |id: &'static str, label: &'static str, variant| {
        Button::new(id)
            .label(label)
            .variant(variant)
            .disabled(!interactive || !can_confirm)
            .on_click(cx.listener(|this, _, window, cx| this.confirm_modal(window, cx)))
    };

    let panel = match modal {
        ActiveModal::Versions(dialog) => dialog.render(interactive, dialog_input(), cancel_button(), cx),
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
                if *is_folder {
                    "导入模组文件夹"
                } else {
                    "重命名模组"
                }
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
            let confirm = confirm_button("modal-import-confirm", "确认导入", ButtonVariant::Primary);

            Dialog::new("modal-import", title)
                .subtitle(format!("来源：{}", source.display()))
                .description("模组名称需符合「角色名-二级名称」格式才能自动归类到对应分类。")
                .body(dialog_input())
                .when_some(switch_row, Dialog::body)
                .when_some(busy_notice, Dialog::notice)
                .action(skip_btn)
                .action(confirm)
        },
        ActiveModal::PackageImport { source_dir } => {

            let confirm = confirm_button("modal-pkg-confirm", "开始打包并导入", ButtonVariant::Primary);

            Dialog::new("modal-package", "原生打包并导入模组")
                .subtitle(format!("源目录：{}", source_dir.display()))
                .description("将依次执行 Morph Target 修复、repak V11 压包与 retoc UE5.6 IO Store 封包。")
                .body(dialog_input())
                .when_some(busy_notice, Dialog::notice)
                .action(cancel_button())
                .action(confirm)
        },
        ActiveModal::RenameMod { mod_name } => {

            let confirm = confirm_button("modal-rename-mod-confirm", "确定", ButtonVariant::Primary);

            Dialog::new("modal-rename-mod", "重命名模组")
                .subtitle(format!("原名称：{mod_name}"))
                .body(dialog_input())
                .when_some(busy_notice, Dialog::notice)
                .action(cancel_button())
                .action(confirm)
        },
        ActiveModal::RenameSubMod { mod_name, child_name } => {

            let confirm = confirm_button("modal-rename-sub-confirm", "确定", ButtonVariant::Primary);

            Dialog::new("modal-rename-sub", "重命名子模组")
                .subtitle(format!("所属整合包：{mod_name}\n原名称：{child_name}"))
                .body(dialog_input())
                .when_some(busy_notice, Dialog::notice)
                .action(cancel_button())
                .action(confirm)
        },
        ActiveModal::RenameFile {
            rel_path,
            is_package_file,
            ..
        } => {

            let desc = is_package_file.then(|| {

                let suffix = &Session::config(cx).game.rename_suffix;

                let hint = "若同目录存在同名的 .pak、.ucas 和 .utoc 文件，将自动联动重命名。";

                if suffix.is_empty() {

                    hint.to_owned()
                } else {

                    format!("{hint}文件主名须以「{suffix}」结尾。")
                }
            });

            let confirm = confirm_button("modal-rename-file-confirm", "确定", ButtonVariant::Primary);

            Dialog::new("modal-rename-file", "重命名文件")
                .subtitle(format!("文件：{rel_path}"))
                .when_some(desc, Dialog::description)
                .body(dialog_input())
                .when_some(busy_notice, Dialog::notice)
                .action(cancel_button())
                .action(confirm)
        },
        ActiveModal::ConfirmEndGame { description, .. } => {
            let confirm = confirm_button("modal-end-game-confirm", "结束进程", ButtonVariant::Danger);
            Dialog::new("modal-end-game", "结束游戏进程")
                .description(description.clone())
                .when_some(busy_notice, Dialog::notice)
                .action(cancel_button())
                .action(confirm)
        },
        ActiveModal::ConfirmDeleteMod { mod_name } => {
            let desc =
                format!("将永久删除“{mod_name}”的备份文件及已安装的模组文件。此操作无法撤销。");
            let confirm = confirm_button("modal-delete-confirm", "删除", ButtonVariant::Danger);
            Dialog::new("modal-delete", "删除模组")
                .description(desc)
                .when_some(busy_notice, Dialog::notice)
                .action(cancel_button())
                .action(confirm)
        },
        ActiveModal::InstallChoice { request, selection } => {
            let (index, group) = request.pending()?;
            let count = request.conflicts.len();
            let mut options = div()
                .id(("install-candidates", index))
                .role(Role::ListBox)
                .aria_label("可选模组")
                .text_size(ty.label)
                .max_h(px(230.))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(d.small_gap);
            for (idx, (name, installed)) in group.candidates.iter().enumerate() {
                let checked = *selection == Some(idx);
                let aria = if *installed {
                    format!("{name}（已安装）")
                } else {
                    name.clone()
                };
                options = options.child(
                    dialog_option_row(
                        theme,
                        ("install-choice", idx),
                        move || format!("install-choice-{idx}"),
                        aria,
                        checked,
                        interactive,
                        false,
                    )
                    .h(d.control_height)
                    .items_center()
                    .gap(d.gap)
                    .when(interactive, |el| {
                        el.on_click(cx.listener(move |this, _, window, cx| {
                            if let Some(ActiveModal::InstallChoice { selection, .. }) = this.modal.active_mut() {
                                *selection = Some(idx);
                                window.focus(&this.overlay_focus, cx);
                                cx.notify();
                            }
                        }))
                    })
                    .child(div().flex_1().min_w_0().truncate().child(name.clone()))
                    .when(*installed, |el| {
                        el.child(div().flex_shrink_0().text_size(ty.caption).child("已安装"))
                    }),
                );
            }
            let last = index + 1 == count;
            let confirm = confirm_button(
                "install-choice-next",
                if last { "确认安装" } else { "下一组" },
                ButtonVariant::Primary,
            );
            Dialog::new(
                "modal-install-choice",
                format!("选择要安装的模组（{}／{count}）", index + 1),
            )
            .subtitle(format!("{}-{}", group.category, group.group))
            .description("同组只能安装一个模组。")
            .body(options)
            .action(cancel_button())
            .action(confirm)
        },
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
            let confirm = confirm_button("modal-batch-delete-confirm", "删除", ButtonVariant::Danger);
            Dialog::new("modal-batch-delete", "删除模组")
                .description(desc)
                .when_some(busy_notice, Dialog::notice)
                .action(cancel_button())
                .action(confirm)
        },
        ActiveModal::CommunityDownload { file, auto_install } => {

            let source = file.source();

            let subtitle = match file.size {
                Some(size) => format!("{}（{}）", file.name, format_bytes(size)),
                None => file.name.clone(),
            };

            let desc = if can_confirm {

                "请输入保存到模组库的名称。"
            } else {

                "当前游戏尚未配置模组库，请先补全游戏规则和模组目录。"
            };

            let switch_row = dialog_switch_row(
                theme,
                "modal-community-auto-install",
                "下载完成后安装",
                *auto_install,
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
            let confirm = confirm_button("modal-community-dl-confirm", "开始下载", ButtonVariant::Primary);

            Dialog::new("modal-download", format!("下载 {} 模组", source.label()))
                .subtitle(subtitle)
                .description(desc)
                .body(dialog_input())
                .body(switch_row)
                .when_some(busy_notice, Dialog::notice)
                .action(cancel_button())
                .action(confirm)
        },
        ActiveModal::ClearCache { selection, clearing } => {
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
                    gpui::SharedString::from(format!("modal-cache-check-{idx}")),
                    ToggleKind::Checkbox,
                    kind.label(),
                )
                .surface(Surface::Inverse)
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
                    .when(*clearing, |r| r.opacity(theme.busy_opacity))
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

            let confirm = confirm_button(
                "modal-clear-cache-confirm",
                if *clearing { "正在清理…" } else { "清理所选项目" },
                ButtonVariant::Danger,
            );

            Dialog::new("modal-clear-cache", "清除缓存")
                .description("勾选需要清理的项目。")
                .body(list)
                .action(cancel_button())
                .action(confirm)
        },
    };

    let mut title = controls.typography.heading;
    title.size = ty.dialog_heading;
    title.weight = ty.semibold;
    // 旧版标题继承 GPUI 的默认相对行高。
    title.line_height = gpui::phi().to_pixels(title.size.into(), ty.base);
    let mut subtitle = controls.typography.subtitle;
    subtitle.weight = ty.medium;
    let panel = panel
        .surface(Surface::Inverse)
        .title_style(title)
        .subtitle_style(subtitle)
        .notice_style(controls.typography.body)
        .into_panel();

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
            .when(can_dismiss, |overlay| {
                overlay.on_click(cx.listener(|this, _, _, cx| this.close_modal(cx)))
            })
            .child(
                container
                    .relative()
                    .top(px(panel_offset_y))
                    .opacity(progress)
                    .font_family(ty.family)
                    .child(panel),
            ),
    )
}

pub(in crate::app) fn dialog_option_row(
    theme: &ResolvedTheme,
    id: impl Into<ElementId>,
    selector: impl Fn() -> String+'static,
    aria_label: impl Into<SharedString>,
    selected: bool,
    interactive: bool,
    focusable: bool,
) -> Stateful<Div> {
    let colors = theme.colors;
    let d = theme.dimensions;
    let ty = theme.typography;
    div()
        .id(id)
        .debug_selector(selector)
        .role(Role::ListBoxOption)
        .aria_label(aria_label)
        .aria_selected(selected)
        .flex_shrink_0()
        .flex()
        .px(d.gap)
        .rounded(d.control_radius)
        .text_size(ty.label)
        .bg(if selected { colors.accent } else { colors.inverse_header })
        .text_color(if selected { colors.canvas } else { colors.inverse_body })
        .when(interactive, |el| {
            el.cursor_pointer()
                .when(focusable, |el| {
                    el.focusable()
                        .tab_stop(true)
                        .focus_visible(move |style| style.shadow(d.focus_ring(colors.canvas)))
                })
                .when(!selected, |el| el.hover(|style| style.bg(colors.inverse_control_hover)))
        })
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
    F: Fn(&bool, &mut Window, &mut gpui::App)+'static,
{
    let colors = &theme.colors;
    let d = theme.dimensions;
    div()
        .pt(px(12.0))
        .border_t(d.border)
        .border_color(colors.inverse_rule)
        .flex()
        .items_center()
        .justify_between()
        .gap(d.block_gap)
        .child(div().text_color(colors.canvas).child(label))
        .child(
            Toggle::new(id, ToggleKind::Switch, label)
                .surface(Surface::Inverse)
                .checked(checked)
                .disabled(!interactive)
                .on_change(on_change),
        )
}
