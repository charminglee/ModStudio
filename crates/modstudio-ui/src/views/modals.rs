//! Phase 2 轻量模态弹层：导入确认队列、原生打包导入、模组／子模组／文件重命名与危险删除确认。

use std::collections::VecDeque;
use std::path::PathBuf;

use gpui_kit::component::Sizable as _;
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::{
    AppContext as _, Context, Entity, IntoElement, ParentElement as _, Styled as _, Window, div,
    px, rgba,
};
use modstudio_community::DownloadSource;
use modstudio_core::cache::format_bytes;
use modstudio_mods::BatchModAction;

use crate::{ModStudioApp, theme};

/// 当前打开的模态对话框种类。
#[derive(Debug, Clone)]
pub enum ActiveModal {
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
    /// 重命名模组内文件（支持 `_P` 三件套联动）。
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
        source: DownloadSource,
        file_name: String,
        download_url: String,
        size_bytes: Option<u64>,
        auto_install: bool,
    },
}

pub struct ModalState {
    pub active: Option<ActiveModal>,
    pub text_input: Entity<InputState>,
}

impl ModalState {
    pub fn new(window: &mut Window, cx: &mut Context<ModStudioApp>) -> Self {
        let text_input = cx.new(|cx| InputState::new(window, cx).placeholder("请输入名称……"));
        Self {
            active: None,
            text_input,
        }
    }

    pub fn open_with_text(
        &mut self,
        modal: ActiveModal,
        initial_text: impl Into<String>,
        window: &mut Window,
        cx: &mut Context<ModStudioApp>,
    ) {
        let text = initial_text.into();
        self.text_input
            .update(cx, |state, cx| state.set_value(text, window, cx));
        self.active = Some(modal);
    }

    pub fn close(&mut self) {
        self.active = None;
    }
}

pub fn render_active_modal(
    app: &ModStudioApp,
    cx: &mut Context<ModStudioApp>,
) -> Option<impl IntoElement + use<>> {
    let modal = app.modal.active.clone()?;
    let busy = app.busy_activity.is_some();

    let card = match modal {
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
                    "导入模组压缩包"
                }
            );
            let source_display = source.display().to_string();

            let toggle_keep = (!is_folder).then(|| {
                let btn = Button::new("modal-toggle-keep")
                    .xsmall()
                    .label(if keep_archive {
                        "保留原压缩包"
                    } else {
                        "导入后删除原压缩包"
                    });
                let btn = if keep_archive {
                    btn.primary()
                } else {
                    btn.secondary()
                };
                btn.on_click(cx.listener(|this, _, _, cx| {
                    if let Some(ActiveModal::ImportItem {
                        keep_archive: flag, ..
                    }) = &mut this.modal.active
                    {
                        *flag = !*flag;
                        cx.notify();
                    }
                }))
            });

            let skip_btn = (!remaining.is_empty()).then(|| {
                Button::new("modal-import-skip")
                    .secondary()
                    .small()
                    .label("跳过此项")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.advance_import_queue(window, cx);
                    }))
            });

            let cancel_btn = Button::new("modal-cancel")
                .secondary()
                .small()
                .label("取消")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.modal.close();
                    this.sync_webview_airspace(cx);
                    cx.notify();
                }));

            let confirm_btn = Button::new("modal-import-confirm")
                .primary()
                .small()
                .label("确认导入")
                .on_click(cx.listener(move |this, _, window, cx| {
                    if this.busy_activity.is_some() {
                        return;
                    }
                    let name = this.modal.text_input.read(cx).value().trim().to_string();
                    this.confirm_import_item(
                        source.clone(),
                        is_folder,
                        keep_archive,
                        name,
                        remaining.clone(),
                        window,
                        cx,
                    );
                }));

            let mut footer = div().flex().items_center().justify_end().gap_2();
            if let Some(btn) = skip_btn {
                footer = footer.child(btn);
            }
            footer = footer.child(cancel_btn).child(confirm_btn);

            let mut box_el = modal_card_shell()
                .child(div().text_base().font_semibold().child(title))
                .child(
                    div()
                        .text_xs()
                        .text_color(theme::muted_ink())
                        .child(format!("来源：{source_display}")),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(div().text_xs().font_semibold().child("模组名称"))
                        .child(Input::new(&app.modal.text_input)),
                );
            if let Some(toggle) = toggle_keep {
                box_el = box_el.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme::muted_ink())
                                .child("原文件处理"),
                        )
                        .child(toggle),
                );
            }
            box_el.child(footer)
        }
        ActiveModal::PackageImport { source_dir } => {
            let src_text = source_dir.display().to_string();
            let cancel_btn = Button::new("modal-cancel")
                .secondary()
                .small()
                .label("取消")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.modal.close();
                    this.sync_webview_airspace(cx);
                    cx.notify();
                }));
            let confirm_btn = Button::new("modal-pack-confirm")
                .primary()
                .small()
                .label("开始封包并导入")
                .on_click(cx.listener(move |this, _, _, cx| {
                    if this.busy_activity.is_some() {
                        return;
                    }
                    let name = this.modal.text_input.read(cx).value().trim().to_string();
                    this.modal.close();
                    this.sync_webview_airspace(cx);
                    this.start_package_and_import(source_dir.clone(), name, cx);
                }));
            modal_card_shell()
                .child(
                    div()
                        .text_base()
                        .font_semibold()
                        .child("原生封包并导入新模组"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme::muted_ink())
                        .child(format!("源目录：{src_text}")),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(div().text_xs().font_semibold().child("新模组名称"))
                        .child(Input::new(&app.modal.text_input)),
                )
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .child(cancel_btn)
                        .child(confirm_btn),
                )
        }
        ActiveModal::RenameMod { mod_name } => {
            let cancel_btn = Button::new("modal-cancel")
                .secondary()
                .small()
                .label("取消")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.modal.close();
                    this.sync_webview_airspace(cx);
                    cx.notify();
                }));
            let old_name = mod_name.clone();
            let confirm_btn = Button::new("modal-rename-mod-confirm")
                .primary()
                .small()
                .label("确认重命名")
                .on_click(cx.listener(move |this, _, _, cx| {
                    if this.busy_activity.is_some() {
                        return;
                    }
                    let next = this.modal.text_input.read(cx).value().trim().to_string();
                    this.modal.close();
                    this.sync_webview_airspace(cx);
                    this.start_rename_mod(old_name.clone(), next, cx);
                }));
            modal_card_shell()
                .child(div().text_base().font_semibold().child("重命名模组"))
                .child(
                    div()
                        .text_xs()
                        .text_color(theme::muted_ink())
                        .child(format!("原名称：{mod_name}")),
                )
                .child(Input::new(&app.modal.text_input))
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .child(cancel_btn)
                        .child(confirm_btn),
                )
        }
        ActiveModal::RenameSubMod {
            mod_name,
            child_name,
        } => {
            let cancel_btn = Button::new("modal-cancel")
                .secondary()
                .small()
                .label("取消")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.modal.close();
                    this.sync_webview_airspace(cx);
                    cx.notify();
                }));
            let m_name = mod_name.clone();
            let c_name = child_name.clone();
            let confirm_btn = Button::new("modal-rename-sub-confirm")
                .primary()
                .small()
                .label("确认重命名")
                .on_click(cx.listener(move |this, _, _, cx| {
                    if this.busy_activity.is_some() {
                        return;
                    }
                    let next = this.modal.text_input.read(cx).value().trim().to_string();
                    this.modal.close();
                    this.sync_webview_airspace(cx);
                    this.start_rename_sub_mod(m_name.clone(), c_name.clone(), next, cx);
                }));
            modal_card_shell()
                .child(
                    div()
                        .text_base()
                        .font_semibold()
                        .child("重命名整合包子模组"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme::muted_ink())
                        .child(format!("所属模组：{mod_name} ／ 子模组：{child_name}")),
                )
                .child(Input::new(&app.modal.text_input))
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .child(cancel_btn)
                        .child(confirm_btn),
                )
        }
        ActiveModal::RenameFile {
            mod_name,
            rel_path,
            is_package_file,
        } => {
            let cancel_btn = Button::new("modal-cancel")
                .secondary()
                .small()
                .label("取消")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.modal.close();
                    this.sync_webview_airspace(cx);
                    cx.notify();
                }));
            let m_name = mod_name.clone();
            let r_path = rel_path.clone();
            let confirm_btn = Button::new("modal-rename-file-confirm")
                .primary()
                .small()
                .label("确认重命名")
                .on_click(cx.listener(move |this, _, _, cx| {
                    if this.busy_activity.is_some() {
                        return;
                    }
                    let next = this.modal.text_input.read(cx).value().trim().to_string();
                    this.modal.close();
                    this.sync_webview_airspace(cx);
                    this.start_rename_file(m_name.clone(), r_path.clone(), next, cx);
                }));
            modal_card_shell()
                .child(div().text_base().font_semibold().child("重命名模组文件"))
                .child(
                    div()
                        .text_xs()
                        .text_color(theme::muted_ink())
                        .child(if is_package_file {
                            format!(
                                "文件：{rel_path}（将自动联动重命名同名 .pak／.ucas／.utoc，主名须以「_P」结尾）"
                            )
                        } else {
                            format!("文件：{rel_path}")
                        }),
                )
                .child(Input::new(&app.modal.text_input))
                .child(div().flex().justify_end().gap_2().child(cancel_btn).child(confirm_btn))
        }
        ActiveModal::ConfirmDeleteMod { mod_name } => {
            let cancel_btn = Button::new("modal-cancel")
                .secondary()
                .small()
                .label("取消")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.modal.close();
                    this.sync_webview_airspace(cx);
                    cx.notify();
                }));
            let target = mod_name.clone();
            let confirm_btn = Button::new("modal-delete-confirm")
                .primary()
                .small()
                .label("确认永久删除")
                .on_click(cx.listener(move |this, _, _, cx| {
                    if this.busy_activity.is_some() {
                        return;
                    }
                    this.modal.close();
                    this.sync_webview_airspace(cx);
                    this.start_remove_mod(target.clone(), cx);
                }));
            modal_card_shell()
                .child(div().text_base().font_semibold().child("确认删除模组"))
                .child(
                    div()
                        .text_xs()
                        .text_color(theme::muted_ink())
                        .child(format!(
                            "确定永久删除「{mod_name}」吗？该操作会同时移除已安装文件与备份源文件夹，且不可恢复。"
                        )),
                )
                .child(div().flex().justify_end().gap_2().child(cancel_btn).child(confirm_btn))
        }
        ActiveModal::ConfirmBatchDelete { mod_names } => {
            let count = mod_names.len();
            let cancel_btn = Button::new("modal-cancel")
                .secondary()
                .small()
                .label("取消")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.modal.close();
                    this.sync_webview_airspace(cx);
                    cx.notify();
                }));
            let targets = mod_names.clone();
            let confirm_btn = Button::new("modal-batch-delete-confirm")
                .primary()
                .small()
                .label(format!("永久删除 {count} 个模组"))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if this.busy_activity.is_some() {
                        return;
                    }
                    this.modal.close();
                    this.sync_webview_airspace(cx);
                    this.start_batch_action(BatchModAction::Remove, targets.clone(), cx);
                }));
            modal_card_shell()
                .child(div().text_base().font_semibold().child("确认批量删除模组"))
                .child(
                    div()
                        .text_xs()
                        .text_color(theme::muted_ink())
                        .child(format!(
                            "确定永久删除已选中的 {count} 个模组吗？已安装文件与备份文件夹将被一并清除。"
                        )),
                )
                .child(div().flex().justify_end().gap_2().child(cancel_btn).child(confirm_btn))
        }
        ActiveModal::CommunityDownload {
            source,
            file_name,
            download_url,
            size_bytes,
            auto_install,
        } => {
            let size_hint = size_bytes
                .filter(|&n| n > 0)
                .map(|n| format!("（{}）", format_bytes(n)))
                .unwrap_or_default();
            let toggle_auto = {
                let b = Button::new("modal-dl-toggle-auto")
                    .xsmall()
                    .label(if auto_install {
                        "下载导入后自动安装"
                    } else {
                        "仅下载并导入"
                    });
                let b = if auto_install {
                    b.primary()
                } else {
                    b.secondary()
                };
                b.on_click(cx.listener(|this, _, _, cx| {
                    if let Some(ActiveModal::CommunityDownload {
                        auto_install: flag, ..
                    }) = &mut this.modal.active
                    {
                        *flag = !*flag;
                        cx.notify();
                    }
                }))
            };
            let cancel_btn = Button::new("modal-cancel")
                .secondary()
                .small()
                .label("取消")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.modal.close();
                    this.sync_webview_airspace(cx);
                    cx.notify();
                }));
            let f_name = file_name.clone();
            let dl_url = download_url.clone();
            let confirm_btn = Button::new("modal-community-dl-confirm")
                .primary()
                .small()
                .label("开始下载")
                .on_click(cx.listener(move |this, _, _, cx| {
                    let mod_name = this.modal.text_input.read(cx).value().trim().to_string();
                    if mod_name.is_empty() {
                        return;
                    }
                    this.modal.close();
                    this.sync_webview_airspace(cx);
                    this.start_community_download(
                        source,
                        mod_name,
                        f_name.clone(),
                        dl_url.clone(),
                        size_bytes,
                        auto_install,
                        cx,
                    );
                }));
            modal_card_shell()
                .child(
                    div()
                        .text_base()
                        .font_semibold()
                        .child(format!("从 {} 下载模组", source.label())),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme::muted_ink())
                        .child(format!("文件：{file_name}{size_hint}")),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(div().text_xs().font_semibold().child("导入模组名称"))
                        .child(Input::new(&app.modal.text_input)),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme::muted_ink())
                                .child("完成后操作"),
                        )
                        .child(toggle_auto),
                )
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .child(cancel_btn)
                        .child(confirm_btn),
                )
        }
    };

    let mut card = card;
    if busy {
        card = card.child(
            div()
                .text_xs()
                .text_color(theme::warning())
                .child("当前有后台模组任务正在执行，请稍候……"),
        );
    }

    Some(
        div()
            .absolute()
            .inset_0()
            .bg(rgba(0x20201e99))
            .flex()
            .items_center()
            .justify_center()
            .child(card),
    )
}

fn modal_card_shell() -> gpui_kit::Div {
    div()
        .w(px(460.0))
        .p_5()
        .rounded(px(8.0))
        .bg(theme::surface_panel())
        .border_1()
        .border_color(theme::rule())
        .flex()
        .flex_col()
        .gap_3()
}
