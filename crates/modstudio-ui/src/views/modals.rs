//! 统一暗暖墨模态弹层（严格对齐原版 `.dialog-panel`：`#272623` 主体、`#302d28` 头部、`#24231f` 页脚、`2px solid #82796c` 框）。

use std::collections::VecDeque;
use std::path::PathBuf;

use gpui_kit::component::StyledExt as _;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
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
                    "modal-toggle-keep",
                    "导入后删除原压缩包",
                    !keep_archive,
                    cx.listener(|this, _, _, cx| {
                        if let Some(ActiveModal::ImportItem { keep_archive, .. }) =
                            &mut this.modal.active
                        {
                            *keep_archive = !*keep_archive;
                            cx.notify();
                        }
                    }),
                )
            });

            let skip_btn = dialog_secondary_btn(
                "modal-import-skip",
                if remaining.is_empty() {
                    "取消"
                } else {
                    "跳过此项"
                },
                cx.listener(|this, _, window, cx| {
                    this.advance_import_queue(window, cx);
                    this.sync_webview_airspace(cx);
                    cx.notify();
                }),
            );
            let src = source.clone();
            let rem_clone = remaining.clone();
            let confirm_btn = dialog_primary_btn(
                "modal-import-confirm",
                "确认导入",
                false,
                cx.listener(move |this, _, window, cx| {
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
                }),
            );

            dark_dialog_shell(
                title,
                Some(desc),
                div()
                    .flex()
                    .flex_col()
                    .gap(px(16.0))
                    .child(dialog_input_box(&app.modal.text_input))
                    .when_some(switch_row, |col, row| col.child(row)),
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(skip_btn)
                    .child(confirm_btn),
                busy,
            )
        }
        ActiveModal::PackageImport { source_dir } => {
            let desc = format!(
                "源目录：{}\n将依次执行 Morph Target 修复、repak V11 压包与 retoc UE5.6 IO Store 封包。",
                source_dir.display()
            );
            let cancel_btn = dialog_secondary_btn(
                "modal-cancel",
                "取消",
                cx.listener(|this, _, _, cx| {
                    this.modal.close();
                    this.sync_webview_airspace(cx);
                    cx.notify();
                }),
            );
            let dir = source_dir.clone();
            let confirm_btn = dialog_primary_btn(
                "modal-pkg-confirm",
                "开始打包并导入",
                false,
                cx.listener(move |this, _, _, cx| {
                    let name = this.modal.text_input.read(cx).value().trim().to_string();
                    if name.is_empty() {
                        return;
                    }
                    this.modal.close();
                    this.sync_webview_airspace(cx);
                    this.start_package_and_import(dir.clone(), name, cx);
                }),
            );
            dark_dialog_shell(
                "原生打包并导入模组".to_string(),
                Some(desc),
                dialog_input_box(&app.modal.text_input),
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(cancel_btn)
                    .child(confirm_btn),
                busy,
            )
        }
        ActiveModal::RenameMod { mod_name } => {
            let desc = format!("原名称：{mod_name}");
            let cancel_btn = dialog_secondary_btn(
                "modal-cancel",
                "取消",
                cx.listener(|this, _, _, cx| {
                    this.modal.close();
                    this.sync_webview_airspace(cx);
                    cx.notify();
                }),
            );
            let old_name = mod_name.clone();
            let confirm_btn = dialog_primary_btn(
                "modal-rename-mod-confirm",
                "确定",
                false,
                cx.listener(move |this, _, _, cx| {
                    let next = this.modal.text_input.read(cx).value().trim().to_string();
                    if next.is_empty() {
                        return;
                    }
                    this.modal.close();
                    this.sync_webview_airspace(cx);
                    this.start_rename_mod(old_name.clone(), next, cx);
                }),
            );
            dark_dialog_shell(
                "重命名模组".to_string(),
                Some(desc),
                dialog_input_box(&app.modal.text_input),
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(cancel_btn)
                    .child(confirm_btn),
                busy,
            )
        }
        ActiveModal::RenameSubMod {
            mod_name,
            child_name,
        } => {
            let desc = format!("所属整合包：{mod_name}\n原名称：{child_name}");
            let cancel_btn = dialog_secondary_btn(
                "modal-cancel",
                "取消",
                cx.listener(|this, _, _, cx| {
                    this.modal.close();
                    this.sync_webview_airspace(cx);
                    cx.notify();
                }),
            );
            let m_name = mod_name.clone();
            let c_name = child_name.clone();
            let confirm_btn = dialog_primary_btn(
                "modal-rename-sub-confirm",
                "确定",
                false,
                cx.listener(move |this, _, _, cx| {
                    let next = this.modal.text_input.read(cx).value().trim().to_string();
                    if next.is_empty() {
                        return;
                    }
                    this.modal.close();
                    this.sync_webview_airspace(cx);
                    this.start_rename_sub_mod(m_name.clone(), c_name.clone(), next, cx);
                }),
            );
            dark_dialog_shell(
                "重命名子模组".to_string(),
                Some(desc),
                dialog_input_box(&app.modal.text_input),
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(cancel_btn)
                    .child(confirm_btn),
                busy,
            )
        }
        ActiveModal::RenameFile {
            mod_name,
            rel_path,
            is_package_file,
        } => {
            let desc = if is_package_file {
                format!(
                    "文件：{rel_path}\n将自动联动重命名同目录 .pak ／ .ucas ／ .utoc 三件套（须保留 _P 后缀）。"
                )
            } else {
                format!("文件：{rel_path}")
            };
            let cancel_btn = dialog_secondary_btn(
                "modal-cancel",
                "取消",
                cx.listener(|this, _, _, cx| {
                    this.modal.close();
                    this.sync_webview_airspace(cx);
                    cx.notify();
                }),
            );
            let m_name = mod_name.clone();
            let r_path = rel_path.clone();
            let confirm_btn = dialog_primary_btn(
                "modal-rename-file-confirm",
                "确定",
                false,
                cx.listener(move |this, _, _, cx| {
                    let next = this.modal.text_input.read(cx).value().trim().to_string();
                    if next.is_empty() {
                        return;
                    }
                    this.modal.close();
                    this.sync_webview_airspace(cx);
                    this.start_rename_file(m_name.clone(), r_path.clone(), next, cx);
                }),
            );
            dark_dialog_shell(
                "重命名文件".to_string(),
                Some(desc),
                dialog_input_box(&app.modal.text_input),
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(cancel_btn)
                    .child(confirm_btn),
                busy,
            )
        }
        ActiveModal::ConfirmDeleteMod { mod_name } => {
            let desc =
                format!("将永久删除“{mod_name}”的备份文件及已安装的模组文件。此操作无法撤销。");
            let cancel_btn = dialog_secondary_btn(
                "modal-cancel",
                "取消",
                cx.listener(|this, _, _, cx| {
                    this.modal.close();
                    this.sync_webview_airspace(cx);
                    cx.notify();
                }),
            );
            let target = mod_name.clone();
            let confirm_btn = dialog_primary_btn(
                "modal-delete-confirm",
                "删除",
                true,
                cx.listener(move |this, _, _, cx| {
                    this.modal.close();
                    this.sync_webview_airspace(cx);
                    this.start_remove_mod(target.clone(), cx);
                }),
            );
            dark_dialog_shell(
                "删除模组".to_string(),
                Some(desc),
                div(),
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(cancel_btn)
                    .child(confirm_btn),
                busy,
            )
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
            let cancel_btn = dialog_secondary_btn(
                "modal-cancel",
                "取消",
                cx.listener(|this, _, _, cx| {
                    this.modal.close();
                    this.sync_webview_airspace(cx);
                    cx.notify();
                }),
            );
            let targets = mod_names.clone();
            let confirm_btn = dialog_primary_btn(
                "modal-batch-delete-confirm",
                "删除",
                true,
                cx.listener(move |this, _, _, cx| {
                    this.modal.close();
                    this.sync_webview_airspace(cx);
                    this.start_batch_action(BatchModAction::Remove, targets.clone(), cx);
                }),
            );
            dark_dialog_shell(
                "删除模组".to_string(),
                Some(desc),
                div(),
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(cancel_btn)
                    .child(confirm_btn),
                busy,
            )
        }
        ActiveModal::CommunityDownload {
            source,
            file_name,
            download_url,
            size_bytes,
            auto_install,
        } => {
            let size_hint = size_bytes
                .map(|s| format!("（{}）", format_bytes(s)))
                .unwrap_or_default();
            let desc = format!("即将下载 {file_name}{size_hint}，请输入保存到模组库的名称：");
            let switch_row = dialog_switch_row(
                "modal-community-auto-install",
                "下载完成后安装",
                auto_install,
                cx.listener(|this, _, _, cx| {
                    if let Some(ActiveModal::CommunityDownload {
                        auto_install: flag, ..
                    }) = &mut this.modal.active
                    {
                        *flag = !*flag;
                        cx.notify();
                    }
                }),
            );
            let cancel_btn = dialog_secondary_btn(
                "modal-cancel",
                "取消",
                cx.listener(|this, _, _, cx| {
                    this.modal.close();
                    this.sync_webview_airspace(cx);
                    cx.notify();
                }),
            );
            let f_name = file_name.clone();
            let dl_url = download_url.clone();
            let confirm_btn = dialog_primary_btn(
                "modal-community-dl-confirm",
                "开始下载",
                false,
                cx.listener(move |this, _, _, cx| {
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
                }),
            );
            dark_dialog_shell(
                format!("下载 {} 模组", source.label()),
                Some(desc),
                div()
                    .flex()
                    .flex_col()
                    .gap(px(16.0))
                    .child(dialog_input_box(&app.modal.text_input))
                    .child(switch_row),
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(cancel_btn)
                    .child(confirm_btn),
                busy,
            )
        }
    };

    Some(
        div()
            .id("modal-overlay-root")
            .absolute()
            .inset_0()
            .bg(theme::dialog_overlay())
            .flex()
            .items_center()
            .justify_center()
            .p(px(20.0))
            .child(panel),
    )
}

/// 原版 `.dialog-panel` 暗暖墨壳体（`#272623` 本体、`#302d28` 头部、`#24231f` 页脚、`2px solid #82796c`、`rounded 12px`）。
fn dark_dialog_shell(
    title: String,
    description: Option<String>,
    body: impl IntoElement,
    footer: impl IntoElement,
    busy: bool,
) -> gpui_kit::Div {
    div()
        .w(px(500.0))
        .max_w_full()
        .rounded(px(12.0))
        .overflow_hidden()
        .bg(theme::dark_panel())
        .text_color(theme::paper())
        .border_2()
        .border_color(theme::dark_border())
        .flex()
        .flex_col()
        .child(
            div()
                .px(px(30.0))
                .pt(px(23.0))
                .pb(px(20.0))
                .bg(theme::dark_header())
                .border_b_1()
                .border_color(theme::dark_rule())
                .flex()
                .flex_col()
                .gap(px(7.0))
                .child(
                    div()
                        .text_size(px(24.0))
                        .font_semibold()
                        .text_color(theme::paper())
                        .child(title),
                )
                .when_some(description, |hdr, desc| {
                    hdr.child(
                        div()
                            .text_size(px(14.0))
                            .text_color(theme::paper())
                            .child(desc),
                    )
                }),
        )
        .child(
            div()
                .px(px(30.0))
                .py(px(22.0))
                .bg(theme::dark_panel())
                .flex()
                .flex_col()
                .gap(px(16.0))
                .child(body)
                .when(busy, |b| {
                    b.child(
                        div()
                            .text_size(px(12.0))
                            .text_color(gpui_kit::rgb(0xefbf69))
                            .child("当前有后台模组任务正在执行，请稍候……"),
                    )
                }),
        )
        .child(
            div()
                .px(px(30.0))
                .py(px(16.0))
                .bg(theme::dark_footer())
                .border_t_1()
                .border_color(gpui_kit::rgb(0x514b42))
                .flex()
                .items_center()
                .justify_end()
                .child(footer),
        )
}

fn dialog_input_box(state: &Entity<InputState>) -> impl IntoElement + use<> {
    div()
        .w_full()
        .h(px(38.0))
        .px(px(12.0))
        .rounded(px(6.0))
        .bg(theme::cream())
        .text_color(theme::ink())
        .border_1()
        .border_color(theme::dark_border())
        .flex()
        .items_center()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(Input::new(state).appearance(false)),
        )
}

fn dialog_switch_row<F>(
    id: &'static str,
    label: &'static str,
    checked: bool,
    on_click: F,
) -> impl IntoElement + use<F>
where
    F: Fn(&gpui_kit::ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
{
    div()
        .pt(px(12.0))
        .border_t_1()
        .border_color(theme::dark_rule())
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .child(
            div()
                .text_size(px(14.0))
                .text_color(theme::paper())
                .child(label),
        )
        .child(
            div()
                .id(id)
                .w(px(36.0))
                .h(px(20.0))
                .rounded_full()
                .cursor_pointer()
                .relative()
                .bg(if checked {
                    theme::vermilion()
                } else {
                    theme::rgb_with_alpha(0xf3efe6, 0.22)
                })
                .on_click(on_click)
                .child(
                    div()
                        .absolute()
                        .top(px(2.0))
                        .left(if checked { px(18.0) } else { px(2.0) })
                        .w(px(16.0))
                        .h(px(16.0))
                        .rounded_full()
                        .bg(gpui_kit::rgb(0xffffff)),
                ),
        )
}

fn dialog_secondary_btn<F>(
    id: &'static str,
    label: &'static str,
    on_click: F,
) -> impl IntoElement + use<F>
where
    F: Fn(&gpui_kit::ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
{
    div()
        .id(id)
        .h(px(36.0))
        .px(px(16.0))
        .rounded(px(6.0))
        .bg(theme::cream())
        .border_1()
        .border_color(theme::border_control())
        .cursor_pointer()
        .hover(|s| s.bg(theme::sand_pill()))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(14.0))
        .font_semibold()
        .text_color(theme::ink())
        .on_click(on_click)
        .child(label)
}

fn dialog_primary_btn<F>(
    id: &'static str,
    label: &'static str,
    destructive: bool,
    on_click: F,
) -> impl IntoElement + use<F>
where
    F: Fn(&gpui_kit::ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
{
    let bg = if destructive {
        theme::destructive()
    } else {
        theme::vermilion()
    };
    div()
        .id(id)
        .h(px(36.0))
        .px(px(16.0))
        .rounded(px(6.0))
        .bg(bg)
        .border_1()
        .border_color(bg)
        .cursor_pointer()
        .hover(|s| s.bg(theme::vermilion_hover()))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(14.0))
        .font_semibold()
        .text_color(theme::cream())
        .on_click(on_click)
        .child(label)
}
