//! 统一暗暖墨模态弹层（严格对齐原版 `.dialog-panel`：`#272623` 主体、`#302d28` 头部、`#24231f` 页脚、`2px solid #82796c` 框）。
//!
//! 集成 280ms `--motion-out` 弹入、160ms `ease-in` 退场保留快照与 240ms 开关滑块过渡。

use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::Instant;

use gpui_kit::component::StyledExt as _;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use modstudio_community::DownloadSource;
use modstudio_core::cache::{CacheKind, format_bytes};
use modstudio_core::config::AppConfigPatch;
use modstudio_mods::BatchModAction;

use crate::assets::svg_icon;

use crate::motion::{
    MOTION_DIALOG_IN, MOTION_DIALOG_OVERLAY, MOTION_EXIT, MOTION_NORMAL, MotionCurve,
    PresenceTransition, ScalarTransition, clamp_opacity,
};
use crate::{ModStudioApp, theme};

/// 当前打开的模态对话框种类。
#[derive(Debug, Clone)]
pub enum ActiveModal {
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
        mod_id: Option<u64>,
        file_id: Option<String>,
        file_name: String,
        download_url: String,
        size_bytes: Option<u64>,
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
    switch_anim: ScalarTransition,
    pub text_input: Entity<InputState>,
}

impl ModalState {
    pub fn new(window: &mut Window, cx: &mut Context<ModStudioApp>) -> Self {
        let text_input = cx.new(|cx| InputState::new(window, cx).placeholder("请输入名称……"));
        Self {
            presence: PresenceTransition::new(
                MOTION_DIALOG_IN,
                MotionCurve::MotionOut,
                MOTION_EXIT,
                MotionCurve::EaseIn,
            ),
            overlay_presence: PresenceTransition::new(
                MOTION_DIALOG_OVERLAY,
                MotionCurve::EaseOut,
                MOTION_EXIT,
                MotionCurve::EaseIn,
            ),
            switch_anim: ScalarTransition::new(0.0),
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

    pub fn open(&mut self, modal: ActiveModal, now: Instant, reduced_motion: bool) {
        self.sync_switch_initial(&modal);
        self.presence.open(modal, now, reduced_motion);
        self.overlay_presence.open((), now, reduced_motion);
    }

    pub fn open_with_text(
        &mut self,
        modal: ActiveModal,
        initial_text: impl Into<String>,
        now: Instant,
        reduced_motion: bool,
        window: &mut Window,
        cx: &mut Context<ModStudioApp>,
    ) {
        let text = initial_text.into();
        self.text_input
            .update(cx, |state, cx| state.set_value(text, window, cx));
        self.sync_switch_initial(&modal);
        self.presence.open(modal, now, reduced_motion);
        self.overlay_presence.open((), now, reduced_motion);
    }

    pub fn close(&mut self, now: Instant, reduced_motion: bool) {
        self.presence.close(now, reduced_motion);
        self.overlay_presence.close(now, reduced_motion);
    }

    pub fn toggle_switch(&mut self, next_checked: bool, now: Instant, reduced_motion: bool) {
        self.switch_anim.set_target(
            if next_checked { 1.0 } else { 0.0 },
            MOTION_NORMAL,
            MotionCurve::MotionSettle,
            now,
            reduced_motion,
        );
    }

    pub fn advance_motion(&mut self, now: Instant, reduced_motion: bool) -> bool {
        let a = self.presence.advance(now, reduced_motion);
        let b = self.overlay_presence.advance(now, reduced_motion);
        let c = self.switch_anim.advance(now, reduced_motion);
        a || b || c
    }

    fn sync_switch_initial(&mut self, modal: &ActiveModal) {
        let checked = match modal {
            ActiveModal::ImportItem { keep_archive, .. } => !*keep_archive,
            ActiveModal::CommunityDownload { auto_install, .. } => *auto_install,
            _ => false,
        };
        self.switch_anim.snap(if checked { 1.0 } else { 0.0 });
    }
}

pub fn render_active_modal(
    app: &ModStudioApp,
    cx: &mut Context<ModStudioApp>,
) -> Option<impl IntoElement + use<>> {
    let now = app.frame_now;
    let reduced = app.reduced_motion;
    let frame = app.modal.presence.sample(now, reduced)?;
    let modal = frame.value.clone();
    let interactive = !frame.exiting;
    let busy = app.busy_activity.is_some();

    let progress = clamp_opacity(frame.progress);
    let overlay_progress = app
        .modal
        .overlay_presence
        .sample(now, reduced)
        .map(|f| clamp_opacity(f.progress))
        .unwrap_or(progress);
    let overlay_bg = theme::rgb_with_alpha(0x11100e, 0.78 * overlay_progress);
    let panel_offset_y = if reduced || frame.exiting {
        0.0
    } else {
        (1.0 - progress) * 8.0
    };
    let panel_width = if reduced || frame.exiting {
        500.0
    } else {
        500.0 * (0.985 + 0.015 * progress)
    };
    let input_focus_t = app.interaction_sample("input-modal-text").hover_fast;
    let switch_t = app.modal.switch_anim.value(now, reduced).clamp(0.0, 1.0);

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
                    "modal-toggle-keep",
                    "导入后删除原压缩包",
                    !keep_archive,
                    switch_t,
                    interactive,
                    cx.listener(|this, _, _, cx| {
                        let next_checked =
                            if let Some(ActiveModal::ImportItem { keep_archive, .. }) =
                                this.modal.active_mut()
                            {
                                *keep_archive = !*keep_archive;
                                Some(!*keep_archive)
                            } else {
                                None
                            };
                        if let Some(checked) = next_checked {
                            this.modal
                                .toggle_switch(checked, Instant::now(), this.reduced_motion);
                            cx.notify();
                        }
                    }),
                )
            });

            let skip_btn = dialog_secondary_btn(
                app,
                "modal-import-skip",
                if remaining.is_empty() {
                    "取消"
                } else {
                    "跳过此项"
                },
                interactive,
                cx.listener(|this, _, window, cx| {
                    this.advance_import_queue(window, cx);
                }),
                cx,
            );
            let src = source.clone();
            let rem_clone = remaining.clone();
            let confirm_btn = dialog_primary_btn(
                app,
                "modal-import-confirm",
                "确认导入",
                false,
                interactive,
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
                cx,
            );

            dark_dialog_shell(
                title,
                Some(desc),
                div()
                    .flex()
                    .flex_col()
                    .gap(px(16.0))
                    .child(dialog_input_box(&app.modal.text_input, input_focus_t))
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
                app,
                "modal-cancel",
                "取消",
                interactive,
                cx.listener(|this, _, _, cx| {
                    this.close_modal(cx);
                }),
                cx,
            );
            let dir = source_dir.clone();
            let confirm_btn = dialog_primary_btn(
                app,
                "modal-pkg-confirm",
                "开始打包并导入",
                false,
                interactive,
                cx.listener(move |this, _, _, cx| {
                    let name = this.modal.text_input.read(cx).value().trim().to_string();
                    if name.is_empty() {
                        return;
                    }
                    this.close_modal(cx);
                    this.start_package_and_import(dir.clone(), name, cx);
                }),
                cx,
            );
            dark_dialog_shell(
                "原生打包并导入模组".to_string(),
                Some(desc),
                dialog_input_box(&app.modal.text_input, input_focus_t),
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
                app,
                "modal-cancel",
                "取消",
                interactive,
                cx.listener(|this, _, _, cx| {
                    this.close_modal(cx);
                }),
                cx,
            );
            let old_name = mod_name.clone();
            let confirm_btn = dialog_primary_btn(
                app,
                "modal-rename-mod-confirm",
                "确定",
                false,
                interactive,
                cx.listener(move |this, _, _, cx| {
                    let next = this.modal.text_input.read(cx).value().trim().to_string();
                    if next.is_empty() {
                        return;
                    }
                    this.close_modal(cx);
                    this.start_rename_mod(old_name.clone(), next, cx);
                }),
                cx,
            );
            dark_dialog_shell(
                "重命名模组".to_string(),
                Some(desc),
                dialog_input_box(&app.modal.text_input, input_focus_t),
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
                app,
                "modal-cancel",
                "取消",
                interactive,
                cx.listener(|this, _, _, cx| {
                    this.close_modal(cx);
                }),
                cx,
            );
            let m_name = mod_name.clone();
            let c_name = child_name.clone();
            let confirm_btn = dialog_primary_btn(
                app,
                "modal-rename-sub-confirm",
                "确定",
                false,
                interactive,
                cx.listener(move |this, _, _, cx| {
                    let next = this.modal.text_input.read(cx).value().trim().to_string();
                    if next.is_empty() {
                        return;
                    }
                    this.close_modal(cx);
                    this.start_rename_sub_mod(m_name.clone(), c_name.clone(), next, cx);
                }),
                cx,
            );
            dark_dialog_shell(
                "重命名子模组".to_string(),
                Some(desc),
                dialog_input_box(&app.modal.text_input, input_focus_t),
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
                app,
                "modal-cancel",
                "取消",
                interactive,
                cx.listener(|this, _, _, cx| {
                    this.close_modal(cx);
                }),
                cx,
            );
            let m_name = mod_name.clone();
            let r_path = rel_path.clone();
            let confirm_btn = dialog_primary_btn(
                app,
                "modal-rename-file-confirm",
                "确定",
                false,
                interactive,
                cx.listener(move |this, _, _, cx| {
                    let next = this.modal.text_input.read(cx).value().trim().to_string();
                    if next.is_empty() {
                        return;
                    }
                    this.close_modal(cx);
                    this.start_rename_file(m_name.clone(), r_path.clone(), next, cx);
                }),
                cx,
            );
            dark_dialog_shell(
                "重命名文件".to_string(),
                Some(desc),
                dialog_input_box(&app.modal.text_input, input_focus_t),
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
                app,
                "modal-cancel",
                "取消",
                interactive,
                cx.listener(|this, _, _, cx| {
                    this.close_modal(cx);
                }),
                cx,
            );
            let target = mod_name.clone();
            let confirm_btn = dialog_primary_btn(
                app,
                "modal-delete-confirm",
                "删除",
                true,
                interactive,
                cx.listener(move |this, _, _, cx| {
                    this.close_modal(cx);
                    this.start_remove_mod(target.clone(), cx);
                }),
                cx,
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
        ActiveModal::InstallChoice { request, selection } => {
            let (index, group) = request.pending()?;
            let count = request.conflicts.len();
            let mut options = div()
                .id(("install-candidates", index))
                .max_h(px(230.))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(px(5.));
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
                        .rounded(px(6.))
                        .p_2()
                        .flex()
                        .items_center()
                        .gap_2()
                        .bg(if checked {
                            theme::vermilion()
                        } else {
                            theme::dark_header()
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
                                .border_1()
                                .border_color(theme::paper())
                                .when(checked, |el| el.bg(theme::paper())),
                        )
                        .child(label),
                );
            }
            let cancel = dialog_secondary_btn(
                app,
                "modal-cancel",
                "取消",
                interactive,
                cx.listener(|this, _, _, cx| this.close_modal(cx)),
                cx,
            );
            let last = index + 1 == count;
            let confirm = dialog_primary_btn(
                app,
                "install-choice-next",
                if last { "确认安装" } else { "下一组" },
                false,
                interactive && selection.is_some(),
                cx.listener(move |this, _, _, cx| {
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
                }),
                cx,
            )
            .debug_selector(|| "install-choice-next".into())
            .when(selection.is_none(), |b| b.opacity(0.45));
            dark_dialog_shell(
                format!("选择要安装的模组（{}／{count}）", index + 1),
                Some(format!(
                    "{} · {}　同组只能安装一个模组。",
                    group.category, group.group
                )),
                options,
                div().flex().gap_2().child(cancel).child(confirm),
                false,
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
                app,
                "modal-cancel",
                "取消",
                interactive,
                cx.listener(|this, _, _, cx| {
                    this.close_modal(cx);
                }),
                cx,
            );
            let targets = mod_names.clone();
            let confirm_btn = dialog_primary_btn(
                app,
                "modal-batch-delete-confirm",
                "删除",
                true,
                interactive,
                cx.listener(move |this, _, _, cx| {
                    this.close_modal(cx);
                    this.start_batch_action(BatchModAction::Remove, targets.clone(), cx);
                }),
                cx,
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
            mod_id,
            file_id,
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
                switch_t,
                interactive,
                cx.listener(|this, _, window, cx| {
                    let next = if let Some(ActiveModal::CommunityDownload {
                        auto_install: flag,
                        ..
                    }) = this.modal.active_mut()
                    {
                        *flag = !*flag;
                        Some(*flag)
                    } else {
                        None
                    };
                    if let Some(checked) = next {
                        this.modal
                            .toggle_switch(checked, Instant::now(), this.reduced_motion);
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
            let cancel_btn = dialog_secondary_btn(
                app,
                "modal-cancel",
                "取消",
                interactive,
                cx.listener(|this, _, _, cx| {
                    this.close_modal(cx);
                }),
                cx,
            );
            let f_id = file_id.clone();
            let f_name = file_name.clone();
            let dl_url = download_url.clone();
            let confirm_btn = dialog_primary_btn(
                app,
                "modal-community-dl-confirm",
                "开始下载",
                false,
                interactive,
                cx.listener(move |this, _, _, cx| {
                    let mod_name = this.modal.text_input.read(cx).value().trim().to_string();
                    if mod_name.is_empty() {
                        return;
                    }
                    this.close_modal(cx);
                    this.start_community_download(
                        source,
                        mod_id,
                        f_id.clone(),
                        mod_name,
                        f_name.clone(),
                        dl_url.clone(),
                        size_bytes,
                        auto_install,
                        cx,
                    );
                }),
                cx,
            );
            dark_dialog_shell(
                format!("下载 {} 模组", source.label()),
                Some(desc),
                div()
                    .flex()
                    .flex_col()
                    .gap(px(16.0))
                    .child(dialog_input_box(&app.modal.text_input, input_focus_t))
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
        ActiveModal::ClearCache {
            selection,
            clearing,
        } => {
            let mut list = div().flex().flex_col();
            for (idx, kind) in CacheKind::ALL.into_iter().enumerate() {
                let checked = selection.contains(&kind);
                let row_interactive = interactive && !clearing;
                let size_text = app.settings.cache_sizes.format_kind(kind);

                let checkbox = div()
                    .w(px(16.0))
                    .h(px(16.0))
                    .flex_shrink_0()
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(if checked {
                        theme::vermilion()
                    } else {
                        theme::dark_border()
                    })
                    .bg(if checked {
                        theme::vermilion()
                    } else {
                        theme::rgb_with_alpha(0xf3efe6, 0.06)
                    })
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(checked, |c| {
                        c.child(svg_icon("icons/check.svg", 12.0, theme::cream()))
                    });

                let row = div()
                    .id(("modal-cache-item", idx))
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .when(idx > 0, |r| {
                        r.pt(px(12.0)).border_t_1().border_color(theme::dark_rule())
                    })
                    .when(idx + 1 < CacheKind::ALL.len(), |r| r.pb(px(12.0)))
                    .when(clearing, |r| r.opacity(0.6))
                    .when(row_interactive, |r| {
                        r.cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(ActiveModal::ClearCache {
                                    selection,
                                    clearing,
                                }) = this.modal.active_mut()
                                {
                                    if *clearing {
                                        return;
                                    }
                                    if let Some(pos) =
                                        selection.iter().position(|&item| item == kind)
                                    {
                                        selection.remove(pos);
                                    } else {
                                        selection.push(kind);
                                    }
                                    cx.notify();
                                }
                            }))
                    })
                    .child(checkbox)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(14.0))
                            .font_medium()
                            .text_color(theme::paper())
                            .child(kind.label()),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_size(px(14.0))
                            .text_color(theme::ink_muted())
                            .child(size_text),
                    );
                list = list.child(row);
            }

            let cancel_disabled = clearing;
            let confirm_disabled = clearing || selection.is_empty();
            let cancel_btn = dialog_secondary_btn(
                app,
                "modal-cancel",
                "取消",
                interactive && !cancel_disabled,
                cx.listener(|this, _, _, cx| {
                    this.close_modal(cx);
                }),
                cx,
            )
            .when(cancel_disabled, |b| b.opacity(0.45));

            let confirm_btn = dialog_primary_btn(
                app,
                "modal-clear-cache-confirm",
                if clearing {
                    "正在清理…"
                } else {
                    "清理所选项目"
                },
                true,
                interactive && !confirm_disabled,
                cx.listener(|this, _, _, cx| {
                    this.start_clear_cache(cx);
                }),
                cx,
            )
            .when(confirm_disabled, |b| b.opacity(0.45));

            dark_dialog_shell(
                "清除缓存".to_string(),
                Some("勾选需要清理的项目。".to_string()),
                list,
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(cancel_btn)
                    .child(confirm_btn),
                false,
            )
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
                    .occlude()
                    .child(panel),
            ),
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
        .w_full()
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

fn dialog_input_box(state: &Entity<InputState>, focus_t: f32) -> impl IntoElement + use<> {
    let border = theme::lerp_hsla(theme::dark_border(), theme::vermilion(), focus_t);
    div()
        .w_full()
        .h(px(38.0))
        .px(px(12.0))
        .rounded(px(6.0))
        .bg(theme::cream())
        .text_color(theme::ink())
        .border_1()
        .border_color(border)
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
    _checked: bool,
    thumb_t: f32,
    interactive: bool,
    on_click: F,
) -> impl IntoElement + use<F>
where
    F: Fn(&gpui_kit::ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
{
    let track_bg = theme::lerp_hsla(
        theme::rgb_with_alpha(0xf3efe6, 0.22),
        theme::vermilion(),
        thumb_t,
    );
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
                .relative()
                .bg(track_bg)
                .when(interactive, |b| b.cursor_pointer().on_click(on_click))
                .child(crate::graphics::switch_thumb(thumb_t, false)),
        )
}

fn dialog_secondary_btn<F>(
    app: &ModStudioApp,
    id: &'static str,
    label: &'static str,
    interactive: bool,
    on_click: F,
    cx: &mut Context<ModStudioApp>,
) -> gpui_kit::Stateful<gpui_kit::Div>
where
    F: Fn(&gpui_kit::ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
{
    let sample = app.interaction_sample(id);
    let bg = theme::lerp_hsla(
        theme::cream(),
        theme::sand_pill(),
        if interactive { sample.hover_fast } else { 0.0 },
    );
    let inset = if interactive {
        sample.press_inset(app.reduced_motion)
    } else {
        0.0
    };
    div()
        .id(id)
        .relative()
        .h(px(36.0))
        .px(px(16.0))
        .when(interactive, |b| {
            b.cursor_pointer()
                .on_hover(ModStudioApp::bind_hover(cx, id))
                .on_mouse_down(MouseButton::Left, ModStudioApp::bind_press_down(cx, id))
                .on_mouse_up(MouseButton::Left, ModStudioApp::bind_press_up(cx, id))
                .on_click(on_click)
        })
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .absolute()
                .inset(px(inset))
                .rounded(px(6.0))
                .bg(bg)
                .border_1()
                .border_color(theme::border_control()),
        )
        .child(
            div()
                .relative()
                .text_size(px(14.0))
                .font_semibold()
                .text_color(theme::ink())
                .child(label),
        )
}

fn dialog_primary_btn<F>(
    app: &ModStudioApp,
    id: &'static str,
    label: &'static str,
    destructive: bool,
    interactive: bool,
    on_click: F,
    cx: &mut Context<ModStudioApp>,
) -> gpui_kit::Stateful<gpui_kit::Div>
where
    F: Fn(&gpui_kit::ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
{
    let sample = app.interaction_sample(id);
    let base_bg = if destructive {
        theme::destructive()
    } else {
        theme::vermilion()
    };
    let hover_bg = if destructive {
        theme::rgb_with_alpha(0xb93028, 0.9)
    } else {
        theme::vermilion_hover()
    };
    let bg = theme::lerp_hsla(
        base_bg,
        hover_bg,
        if interactive { sample.hover_fast } else { 0.0 },
    );
    let inset = if interactive {
        sample.press_inset(app.reduced_motion)
    } else {
        0.0
    };
    div()
        .id(id)
        .relative()
        .h(px(36.0))
        .px(px(16.0))
        .when(interactive, |b| {
            b.cursor_pointer()
                .on_hover(ModStudioApp::bind_hover(cx, id))
                .on_mouse_down(MouseButton::Left, ModStudioApp::bind_press_down(cx, id))
                .on_mouse_up(MouseButton::Left, ModStudioApp::bind_press_up(cx, id))
                .on_click(on_click)
        })
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .absolute()
                .inset(px(inset))
                .rounded(px(6.0))
                .bg(bg)
                .border_1()
                .border_color(base_bg),
        )
        .child(
            div()
                .relative()
                .text_size(px(14.0))
                .font_semibold()
                .text_color(theme::cream())
                .child(label),
        )
}
