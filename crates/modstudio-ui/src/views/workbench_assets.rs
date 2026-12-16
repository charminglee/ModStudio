//! 工作台原生资源浏览器：CUE4Parse 百万级目录索引、快照差异对比、四合一预览（贴图／离线 3D／JSON／蓝图高亮）与批量导出。

use crate::app::Session;
use crate::motion::InteractionHost as _;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::component::Sizable as _;
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, RenderImage, StatefulInteractiveElement as _, Styled as _, Window, div,
    img, px, rgb,
};
use image::{Frame, RgbaImage};
use modstudio_core::cache::format_bytes;
use modstudio_core::config::{LayoutChange, SplitLayout};
use modstudio_core::logger::AppLogger;
use modstudio_ui_kit::split::SplitPane;
use modstudio_workbench::assets::{
    AssetDirectory, AssetEntry, AssetIndexCache, AssetMode, AssetPreviewFormat, AssetPreviewMode,
    AssetQuery, export_assets, list_snapshots, preview_asset,
};
use modstudio_workbench::blueprint_lex::{
    TokenKind, find_matching_lines, lex_blueprint_line, lex_json_line,
};
use smallvec::smallvec;

use crate::assets::{spinning_loader_icon, svg_icon};
use crate::motion::{
    MOTION_NORMAL, MotionCurve, OneShotTransition, clamp_opacity, content_in_offset_y,
};
use crate::{ModStudioApp, theme};

const PAGE_LIMIT: usize = 200;

pub enum RenderedAssetPreview {
    Empty,
    Texture {
        name: String,
        image: Arc<RenderImage>,
    },
    Model {
        name: String,
    },
    Code {
        name: String,
        is_blueprint: bool,
        lines: Vec<String>,
    },
}

pub struct AssetBrowserState {
    index_cache: Arc<AssetIndexCache>,
    query_generation: u64,
    pub total_count: usize,
    pub effective_count: usize,
    pub snapshots: Vec<String>,
    pub selected_snapshot_idx: usize,
    pub mode: AssetMode,
    pub only_ht_content: bool,
    pub current_dir: String,
    pub search_input: Entity<InputState>,
    pub code_find_input: Entity<InputState>,
    pub code_find_case_sensitive: bool,
    pub code_find_cursor: usize,
    pub directory_view: AssetDirectory,
    pub visible_limit: usize,
    pub selected_keys: HashSet<String>,
    pub active_entry: Option<AssetEntry>,
    pub preview_mode: AssetPreviewMode,
    pub preview: RenderedAssetPreview,
    pub pending_glb: Option<(String, Vec<u8>)>,
    pub last_export_dir: Option<PathBuf>,
    pub busy: bool,
    pub status_notice: Option<String>,
    list_enter: OneShotTransition,
    preview_enter: OneShotTransition,
}

impl AssetBrowserState {
    pub fn new(window: &mut Window, cx: &mut Context<ModStudioApp>) -> Self {
        let search_input = cx.new(|cx| InputState::new(window, cx).placeholder("搜索资源"));
        let code_find_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("在预览文本中查找……"));
        Self {
            index_cache: Arc::default(),
            query_generation: 0,
            total_count: 0,
            effective_count: 0,
            snapshots: Vec::new(),
            selected_snapshot_idx: 0,
            mode: AssetMode::Effective,
            only_ht_content: true,
            current_dir: String::new(),
            search_input,
            code_find_input,
            code_find_case_sensitive: false,
            code_find_cursor: 0,
            directory_view: AssetDirectory::default(),
            visible_limit: PAGE_LIMIT,
            selected_keys: HashSet::new(),
            active_entry: None,
            preview_mode: AssetPreviewMode::Auto,
            preview: RenderedAssetPreview::Empty,
            pending_glb: None,
            last_export_dir: None,
            busy: false,
            status_notice: None,
            list_enter: OneShotTransition::settled(),
            preview_enter: OneShotTransition::settled(),
        }
    }

    pub fn invalidate_index(&mut self) {
        self.index_cache = Arc::default();
        self.total_count = 0;
        self.effective_count = 0;
        self.snapshots.clear();
        self.selected_snapshot_idx = 0;
        self.current_dir.clear();
        self.selected_keys.clear();
        self.directory_view = AssetDirectory::default();
        self.active_entry = None;
        self.preview = RenderedAssetPreview::Empty;
        self.pending_glb = None;
        self.status_notice = Some("资源配置已更改，请重新建立索引。".into());
    }

    pub fn trigger_list_enter(&mut self, now: Instant, reduced_motion: bool) {
        self.list_enter = if reduced_motion {
            OneShotTransition::settled()
        } else {
            OneShotTransition::start(now, MOTION_NORMAL, MotionCurve::MotionOut)
        };
    }

    pub fn trigger_preview_enter(&mut self, now: Instant, reduced_motion: bool) {
        self.preview_enter = if reduced_motion {
            OneShotTransition::settled()
        } else {
            OneShotTransition::start(now, MOTION_NORMAL, MotionCurve::MotionOut)
        };
    }

    pub fn advance_motion(&mut self, now: Instant, reduced_motion: bool) -> bool {
        let a = self.list_enter.advance(now, reduced_motion);
        let b = self.preview_enter.advance(now, reduced_motion);
        a || b
    }

    pub fn has_pending_motion(&self, now: Instant, reduced_motion: bool) -> bool {
        self.list_enter.is_active(now, reduced_motion)
            || self.preview_enter.is_active(now, reduced_motion)
    }

    pub fn is_showing_3d_model(&self) -> bool {
        matches!(self.preview, RenderedAssetPreview::Model { .. })
    }
}

impl ModStudioApp {
    /// 后台调用 CUE4Parse 建立完整游戏资源索引。
    pub(crate) fn wb_rebuild_asset_index(&mut self, cx: &mut Context<Self>) {
        if self.workbench.assets.busy {
            return;
        }
        self.workbench.assets.busy = true;
        self.workbench.assets.status_notice =
            Some("正在调用 CUE4Parse 建立游戏资源索引……".to_string());
        cx.notify();

        let cfg = Session::config(cx).clone();
        let original = Arc::clone(&self.workbench.assets.index_cache);
        let runtime = Session::runtime(cx);
        cx.spawn(async move |this, cx| {
            let res = runtime
                .spawn_blocking(move || {
                    let mut next = AssetIndexCache::default();
                    next.rebuild(&cfg).map(|summary| (Arc::new(next), summary))
                })
                .await;

            let _ = this.update(cx, |view, cx| {
                view.workbench.assets.busy = false;
                if !Arc::ptr_eq(&original, &view.workbench.assets.index_cache) {
                    cx.notify();
                    return;
                }
                match res {
                    Ok(Ok((next, summary))) => {
                        view.workbench.assets.invalidate_index();
                        view.workbench.assets.index_cache = next;
                        view.workbench.assets.total_count = summary.total_count;
                        view.workbench.assets.effective_count = summary.effective_count;
                        view.workbench.assets.snapshots = summary.snapshots;
                        view.workbench.assets.current_dir.clear();
                        view.workbench.assets.visible_limit = PAGE_LIMIT;
                        view.workbench.assets.status_notice = Some(format!(
                            "索引已就绪：总计 {} 条，当前生效 {} 条，挂载容器 {} 个。",
                            summary.total_count,
                            summary.effective_count,
                            summary.archives.len()
                        ));
                        view.wb_refresh_asset_query(cx);
                    }
                    Ok(Err(error)) => {
                        view.workbench.assets.status_notice =
                            Some(format!("建立索引失败：{error:#}"));
                    }
                    Err(error) => {
                        view.workbench.assets.status_notice =
                            Some(format!("索引任务异常：{error}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// 保存当前生效索引为历史对比快照。
    pub(crate) fn wb_save_snapshot(&mut self, cx: &mut Context<Self>) {
        let cfg = Session::config(cx).clone();
        let original = self.workbench.assets.index_cache.clone();
        let index = original.clone();
        let job = Session::runtime(cx).spawn_blocking(move || {
            index
                .save_snapshot(&cfg)
                .map(|name| (name, list_snapshots(&cfg)))
        });
        cx.spawn(async move |this, cx| {
            let result = job.await.map_err(anyhow::Error::from).and_then(|r| r);
            let _ = this.update(cx, |view, cx| {
                let state = &mut view.workbench.assets;
                if !Arc::ptr_eq(&original, &state.index_cache) {
                    return;
                }
                match result {
                    Ok((name, snapshots)) => {
                        state.snapshots = snapshots;
                        state.selected_snapshot_idx =
                            state.snapshots.iter().position(|s| s == &name).unwrap_or(0);
                        state.status_notice = Some(format!("已保存快照：{name}"));
                        view.wb_refresh_asset_query(cx);
                    }
                    Err(error) => state.status_notice = Some(format!("保存快照失败：{error:#}")),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// 按当前筛选条件刷新内存目录树视图（毫秒级本地查询）。
    pub(crate) fn wb_refresh_asset_query(&mut self, cx: &mut Context<Self>) {
        let snapshot = self
            .workbench
            .assets
            .snapshots
            .get(self.workbench.assets.selected_snapshot_idx)
            .cloned()
            .unwrap_or_default();
        let search = self
            .workbench
            .assets
            .search_input
            .read(cx)
            .value()
            .to_string();
        let query = AssetQuery {
            mode: Some(self.workbench.assets.mode),
            archives: Vec::new(),
            snapshot,
            search,
            directory: self.workbench.assets.current_dir.clone(),
            only_ht_content: self.workbench.assets.only_ht_content,
        };
        let cfg = Session::config(cx).clone();
        let state = &mut self.workbench.assets;
        state.query_generation = state.query_generation.wrapping_add(1);
        let generation = state.query_generation;
        let original = state.index_cache.clone();
        let runtime = Session::runtime(cx);
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(60))
                .await;
            if !this
                .read_with(cx, |view, _| {
                    view.workbench.assets.query_generation == generation
                        && Arc::ptr_eq(&view.workbench.assets.index_cache, &original)
                })
                .unwrap_or(false)
            {
                return;
            }
            let index = original.clone();
            let result = runtime
                .spawn_blocking(move || index.query(&cfg, &query))
                .await
                .map_err(anyhow::Error::from)
                .and_then(|r| r);
            let _ = this.update(cx, |view, cx| {
                let state = &mut view.workbench.assets;
                if generation != state.query_generation
                    || !Arc::ptr_eq(&original, &state.index_cache)
                {
                    return;
                }
                match result {
                    Ok(dir) => {
                        state.directory_view = dir;
                        state.visible_limit = PAGE_LIMIT;
                        state.trigger_list_enter(Instant::now(), view.reduced_motion);
                    }
                    Err(error) => state.status_notice = Some(format!("查询失败：{error:#}")),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// 预览选中的游戏资源（贴图／离线 3D GLB／JSON／蓝图伪代码）。
    pub(crate) fn wb_preview_entry(
        &mut self,
        entry: AssetEntry,
        mode: AssetPreviewMode,
        cx: &mut Context<Self>,
    ) {
        if self.workbench.assets.busy {
            return;
        }
        let original = Arc::clone(&self.workbench.assets.index_cache);
        self.workbench.assets.active_entry = Some(entry.clone());
        self.workbench.assets.preview_mode = mode;
        self.workbench.assets.busy = true;
        self.workbench.assets.status_notice = Some(format!("正在解析预览：{}……", entry.path));
        cx.notify();

        let cfg = Session::config(cx).clone();
        let runtime = Session::runtime(cx);
        cx.spawn(async move |this, cx| {
            let res = runtime
                .spawn_blocking(move || preview_asset(&cfg, &entry, mode))
                .await;

            let _ = this.update(cx, |view, cx| {
                view.workbench.assets.busy = false;
                if !Arc::ptr_eq(&original, &view.workbench.assets.index_cache) {
                    cx.notify();
                    return;
                }
                match res {
                    Ok(Ok(prev)) => {
                        match prev.format {
                            AssetPreviewFormat::Texture => {
                                if let Some(img_rc) = decode_png_to_render_image(&prev.bytes) {
                                    view.workbench.assets.preview = RenderedAssetPreview::Texture {
                                        name: prev.name,
                                        image: img_rc,
                                    };
                                    view.workbench.assets.status_notice = None;
                                } else {
                                    view.workbench.assets.status_notice =
                                        Some("贴图字节解码失败。".to_string());
                                }
                            }
                            AssetPreviewFormat::Model => {
                                view.workbench.assets.pending_glb =
                                    Some((prev.name.clone(), prev.bytes));
                                view.workbench.assets.preview =
                                    RenderedAssetPreview::Model { name: prev.name };
                                view.workbench.assets.status_notice = None;
                            }
                            AssetPreviewFormat::Json | AssetPreviewFormat::Blueprint => {
                                let text = String::from_utf8_lossy(&prev.bytes).into_owned();
                                let lines: Vec<String> = text.lines().map(str::to_string).collect();
                                view.workbench.assets.code_find_cursor = 0;
                                view.workbench.assets.preview = RenderedAssetPreview::Code {
                                    name: prev.name,
                                    is_blueprint: prev.format == AssetPreviewFormat::Blueprint,
                                    lines,
                                };
                                view.workbench.assets.status_notice = None;
                            }
                        }
                        view.workbench
                            .assets
                            .trigger_preview_enter(Instant::now(), view.reduced_motion);
                        view.sync_webview_airspace(cx);
                    }
                    Ok(Err(error)) => {
                        view.workbench.assets.status_notice = Some(format!("预览失败：{error:#}"));
                    }
                    Err(error) => {
                        view.workbench.assets.status_notice =
                            Some(format!("预览任务异常：{error}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// 将多选或当前激活的资源批量导出至用户指定目录（自动记忆上次导出目录）。
    pub(crate) fn wb_export_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.workbench.assets.busy {
            return;
        }
        let mut targets: Vec<AssetEntry> = self
            .workbench
            .assets
            .directory_view
            .rows
            .iter()
            .filter(|r| self.workbench.assets.selected_keys.contains(&entry_key(r)))
            .cloned()
            .collect();
        if targets.is_empty()
            && let Some(active) = &self.workbench.assets.active_entry
        {
            targets.push(active.clone());
        }
        if targets.is_empty() {
            self.workbench.assets.status_notice =
                Some("请先勾选或选择一个资源再导出。".to_string());
            cx.notify();
            return;
        }

        let mut dlg = rfd::AsyncFileDialog::new()
            .set_parent(window)
            .set_title("选择资源导出目录");
        if let Some(prev) = &self.workbench.assets.last_export_dir
            && prev.is_dir()
        {
            dlg = dlg.set_directory(prev);
        }
        Session::run_file_dialog(
            window,
            cx,
            || dlg.pick_folder(),
            move |this, handle, _, cx| {
                if this.workbench.assets.busy {
                    return;
                }
                let dest_dir = PathBuf::from(handle);
                this.workbench.assets.last_export_dir = Some(dest_dir.clone());
                this.workbench.assets.busy = true;
                this.workbench.assets.status_notice = Some(format!(
                    "正在导出 {} 项资源到 {}……",
                    targets.len(),
                    dest_dir.display()
                ));
                cx.notify();

                let cfg = Session::config(cx).clone();
                let runtime = Session::runtime(cx);
                cx.spawn(async move |this, cx| {
                    let res = runtime
                        .spawn_blocking(move || export_assets(&cfg, &targets, &dest_dir))
                        .await;
                    let _ = this.update(cx, |view, cx| {
                        view.workbench.assets.busy = false;
                        match res {
                            Ok(Ok(rep)) => {
                                let msg = if rep.failures.is_empty() {
                                    format!(
                                        "导出完成：共 {} 项 → {}",
                                        rep.exported,
                                        rep.directory.display()
                                    )
                                } else {
                                    format!(
                                        "导出完成 {} 项，失败 {} 项（详见日志）",
                                        rep.exported,
                                        rep.failures.len()
                                    )
                                };
                                view.workbench.assets.status_notice = Some(msg);
                            }
                            Ok(Err(error)) => {
                                AppLogger::global().error(format!("资源导出失败：{error:#}"));
                                view.workbench.assets.status_notice =
                                    Some(format!("导出失败：{error:#}"));
                            }
                            Err(error) => {
                                view.workbench.assets.status_notice =
                                    Some(format!("导出任务异常：{error}"));
                            }
                        }
                        cx.notify();
                    });
                })
                .detach();
            },
        );
    }
}

fn entry_key(entry: &AssetEntry) -> String {
    format!("{}::{}", entry.archive, entry.path)
}

fn decode_png_to_render_image(bytes: &[u8]) -> Option<Arc<RenderImage>> {
    let decoded = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (w, h) = (decoded.width(), decoded.height());
    let mut bgra = decoded.into_raw();
    for px_bytes in bgra.as_chunks_mut::<4>().0 {
        px_bytes.swap(0, 2);
    }
    let buf = RgbaImage::from_raw(w, h, bgra)?;
    Some(Arc::new(RenderImage::new(smallvec![Frame::new(buf)])))
}

/// 工作台标题栏右侧内嵌的原生资源工具栏（严格对齐原版 `workbench-assets-toolbar`）。
pub fn render_assets_toolbar(
    app: &ModStudioApp,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<> {
    let st = &app.workbench.assets;
    let mode = st.mode;
    let only_ht = st.only_ht_content;
    let busy = st.busy;
    let reduced = app.reduced_motion;

    let search_border = theme::lerp_hsla(
        theme::border_control(),
        theme::vermilion(),
        app.interaction_sample("input-wb-search").hover_fast,
    );
    let search_box = div()
        .w(px(290.0))
        .h(px(36.0))
        .px(px(10.0))
        .rounded(px(6.0))
        .bg(theme::cream())
        .border_1()
        .border_color(search_border)
        .flex()
        .items_center()
        .gap(px(6.0))
        .child(svg_icon("icons/search.svg", 15.0, theme::muted_ink()))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(Input::new(&st.search_input).appearance(false)),
        );

    let mode_label = if st.total_count == 0 {
        "选择包体"
    } else {
        mode.label()
    };
    let next_mode = match mode {
        AssetMode::Effective => AssetMode::All,
        AssetMode::All => AssetMode::New,
        AssetMode::New => AssetMode::Modified,
        AssetMode::Modified => AssetMode::Effective,
    };
    let mode_s = app.interaction_sample("wb-mode-cycle");
    let mode_btn = div()
        .id("wb-mode-cycle")
        .relative()
        .h(px(36.0))
        .px(px(12.0))
        .cursor_pointer()
        .on_hover(ModStudioApp::bind_hover(cx, "wb-mode-cycle"))
        .on_mouse_down(
            MouseButton::Left,
            ModStudioApp::bind_press_down(cx, "wb-mode-cycle"),
        )
        .on_mouse_up(
            MouseButton::Left,
            ModStudioApp::bind_press_up(cx, "wb-mode-cycle"),
        )
        .on_click(cx.listener(move |this, _, _, cx| {
            this.workbench.assets.mode = next_mode;
            this.wb_refresh_asset_query(cx);
        }))
        .flex()
        .items_center()
        .child(
            div()
                .absolute()
                .inset(px(mode_s.press_inset(reduced)))
                .rounded(px(6.0))
                .bg(theme::lerp_hsla(
                    theme::cream(),
                    theme::sand_pill(),
                    mode_s.hover_fast,
                ))
                .border_1()
                .border_color(theme::border_control()),
        )
        .child(
            div()
                .relative()
                .flex()
                .items_center()
                .gap(px(6.0))
                .text_size(px(13.0))
                .font_semibold()
                .text_color(theme::ink())
                .child(mode_label)
                .child(svg_icon("icons/chevron-down.svg", 14.0, theme::muted_ink())),
        );

    // 「加载」＋ 下拉保存快照组合按钮（加载中显示零重绘旋转图标）
    let rebuild_s = app.interaction_sample("wb-idx-rebuild");
    let snap_s = app.interaction_sample("wb-idx-snap");
    let load_group = div()
        .h(px(36.0))
        .rounded(px(6.0))
        .overflow_hidden()
        .bg(theme::cream())
        .border_1()
        .border_color(theme::border_control())
        .flex()
        .items_center()
        .child(
            div()
                .id("wb-idx-rebuild")
                .h_full()
                .px(px(14.0))
                .bg(theme::lerp_hsla(
                    theme::cream(),
                    theme::sand_pill(),
                    rebuild_s.hover_fast,
                ))
                .cursor_pointer()
                .on_hover(ModStudioApp::bind_hover(cx, "wb-idx-rebuild"))
                .flex()
                .items_center()
                .gap(px(6.0))
                .text_size(px(13.0))
                .font_semibold()
                .text_color(theme::ink())
                .on_click(cx.listener(|this, _, _, cx| {
                    this.wb_rebuild_asset_index(cx);
                }))
                .when(busy, |el| {
                    el.child(spinning_loader_icon(14.0, theme::ink(), !reduced))
                })
                .child(if busy { "加载中……" } else { "加载" }),
        )
        .child(div().w(px(1.0)).h_full().bg(theme::rule()))
        .child(
            div()
                .id("wb-idx-snap")
                .w(px(30.0))
                .h_full()
                .bg(theme::lerp_hsla(
                    theme::cream(),
                    theme::sand_pill(),
                    snap_s.hover_fast,
                ))
                .cursor_pointer()
                .on_hover(ModStudioApp::bind_hover(cx, "wb-idx-snap"))
                .flex()
                .items_center()
                .justify_center()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.wb_save_snapshot(cx);
                }))
                .child(svg_icon("icons/chevron-down.svg", 14.0, theme::muted_ink())),
        );

    let filter_s = app.interaction_sample("wb-only-ht");
    let filter_bg = if only_ht {
        theme::lerp_hsla(theme::cream(), theme::sand_pill(), filter_s.hover_fast)
    } else {
        theme::lerp_hsla(
            theme::vermilion(),
            theme::vermilion_hover(),
            filter_s.hover_fast,
        )
    };
    let filter_btn = div()
        .id("wb-only-ht")
        .relative()
        .w(px(36.0))
        .h(px(36.0))
        .cursor_pointer()
        .on_hover(ModStudioApp::bind_hover(cx, "wb-only-ht"))
        .on_mouse_down(
            MouseButton::Left,
            ModStudioApp::bind_press_down(cx, "wb-only-ht"),
        )
        .on_mouse_up(
            MouseButton::Left,
            ModStudioApp::bind_press_up(cx, "wb-only-ht"),
        )
        .on_click(cx.listener(|this, _, _, cx| {
            this.workbench.assets.only_ht_content = !this.workbench.assets.only_ht_content;
            this.wb_refresh_asset_query(cx);
        }))
        .child(
            div()
                .absolute()
                .inset(px(filter_s.press_inset(reduced)))
                .rounded(px(6.0))
                .bg(filter_bg)
                .border_1()
                .border_color(if only_ht {
                    theme::border_control()
                } else {
                    theme::vermilion()
                })
                .flex()
                .items_center()
                .justify_center()
                .child(svg_icon(
                    "icons/funnel.svg",
                    15.0,
                    if only_ht {
                        theme::ink()
                    } else {
                        theme::cream()
                    },
                )),
        );

    let mut row = div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(search_box)
        .child(mode_btn)
        .child(load_group)
        .child(filter_btn);

    if !st.selected_keys.is_empty() {
        let count = st.selected_keys.len();
        let exp_s = app.interaction_sample("wb-idx-export");
        row = row.child(
            div()
                .id("wb-idx-export")
                .relative()
                .h(px(36.0))
                .px(px(14.0))
                .cursor_pointer()
                .on_hover(ModStudioApp::bind_hover(cx, "wb-idx-export"))
                .on_mouse_down(
                    MouseButton::Left,
                    ModStudioApp::bind_press_down(cx, "wb-idx-export"),
                )
                .on_mouse_up(
                    MouseButton::Left,
                    ModStudioApp::bind_press_up(cx, "wb-idx-export"),
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    this.wb_export_selected(window, cx);
                }))
                .flex()
                .items_center()
                .child(
                    div()
                        .absolute()
                        .inset(px(exp_s.press_inset(reduced)))
                        .rounded(px(6.0))
                        .bg(theme::lerp_hsla(
                            theme::vermilion(),
                            theme::vermilion_hover(),
                            exp_s.hover_fast,
                        )),
                )
                .child(
                    div()
                        .relative()
                        .text_size(px(13.0))
                        .font_semibold()
                        .text_color(theme::cream())
                        .child(format!("导出（{count}）")),
                ),
        );
    }

    row
}

pub fn render_assets_view(
    app: &ModStudioApp,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<> {
    let st = &app.workbench.assets;
    let cur_dir = st.current_dir.clone();
    let up_btn = (!cur_dir.is_empty()).then(|| {
        let parent = cur_dir
            .rsplit_once('/')
            .map(|(p, _)| p.to_string())
            .unwrap_or_default();
        Button::new("wb-dir-up")
            .secondary()
            .xsmall()
            .label("↑ 返回上级")
            .on_click(cx.listener(move |this, _, _, cx| {
                this.workbench.assets.current_dir = parent.clone();
                this.wb_refresh_asset_query(cx);
            }))
    });

    let list_p = st
        .list_enter
        .sample(app.frame_now, Duration::ZERO, app.reduced_motion)
        .0;
    let list_dy = if app.reduced_motion {
        0.0
    } else {
        content_in_offset_y(list_p)
    };
    let mut tree_list = div()
        .id("wb-asset-tree-scroll")
        .relative()
        .top(px(list_dy))
        .opacity(clamp_opacity(list_p))
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .p(px(8.0))
        .flex()
        .flex_col()
        .gap_1();

    if st.total_count == 0 {
        tree_list = tree_list.child(
            div()
                .size_full()
                .min_h(px(260.0))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(10.0))
                .p(px(16.0))
                .child(svg_icon("icons/folder.svg", 24.0, theme::muted_ink()))
                .child(
                    div()
                        .text_size(px(13.0))
                        .text_color(theme::muted_ink())
                        .child("选择包体，或点击「加载」读取游戏资源。"),
                ),
        );
    } else {
        for (idx, folder) in st.directory_view.folders.iter().enumerate() {
            let target_dir = folder.clone();
            let display_name = folder.rsplit('/').next().unwrap_or(folder).to_string();
            tree_list = tree_list.child(
                div()
                    .id(("wb-folder", idx))
                    .px_2()
                    .py_1()
                    .rounded(px(5.0))
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::peach()))
                    .text_xs()
                    .font_semibold()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.workbench.assets.current_dir = target_dir.clone();
                        this.wb_refresh_asset_query(cx);
                    }))
                    .child(format!("▸ {display_name}")),
            );
        }

        let visible_rows = st.directory_view.rows.len().min(st.visible_limit);
        let active_key = st.active_entry.as_ref().map(entry_key);
        for (idx, entry) in st.directory_view.rows.iter().take(visible_rows).enumerate() {
            let key = entry_key(entry);
            let is_active = active_key.as_deref() == Some(key.as_str());
            let is_checked = st.selected_keys.contains(&key);
            let file_name = entry
                .path
                .rsplit('/')
                .next()
                .unwrap_or(&entry.path)
                .to_string();
            let class_tag = entry.asset_class.clone().unwrap_or_default();
            let entry_click = entry.clone();
            let key_toggle = key.clone();

            tree_list = tree_list.child(
                div()
                    .id(("wb-row", idx))
                    .px_2()
                    .py_1()
                    .rounded(px(5.0))
                    .cursor_pointer()
                    .bg(if is_active {
                        theme::peach()
                    } else {
                        gpui_kit::transparent_black()
                    })
                    .hover(|s| s.bg(theme::peach()))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .text_xs()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.wb_preview_entry(
                            entry_click.clone(),
                            this.workbench.assets.preview_mode,
                            cx,
                        );
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .min_w_0()
                            .flex_1()
                            .child(
                                div()
                                    .id(("wb-chk", idx))
                                    .w(px(16.0))
                                    .h(px(16.0))
                                    .rounded(px(3.0))
                                    .border_1()
                                    .border_color(if is_checked {
                                        theme::vermilion()
                                    } else {
                                        theme::rule()
                                    })
                                    .bg(if is_checked {
                                        theme::vermilion()
                                    } else {
                                        theme::paper()
                                    })
                                    .text_color(theme::paper())
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        if !this.workbench.assets.selected_keys.remove(&key_toggle)
                                        {
                                            this.workbench
                                                .assets
                                                .selected_keys
                                                .insert(key_toggle.clone());
                                        }
                                        cx.notify();
                                    }))
                                    .child(if is_checked { "✓" } else { "" }),
                            )
                            .child(div().truncate().child(file_name)),
                    )
                    .child(div().flex_shrink_0().text_color(theme::muted_ink()).child(
                        if class_tag.is_empty() {
                            format_bytes(entry.size)
                        } else {
                            format!("{class_tag} · {}", format_bytes(entry.size))
                        },
                    )),
            );
        }

        if st.directory_view.rows.len() > visible_rows {
            let remaining = st.directory_view.rows.len() - visible_rows;
            tree_list = tree_list.child(
                Button::new("wb-load-more-rows")
                    .secondary()
                    .xsmall()
                    .label(format!("加载更多（剩余 {remaining} 项）"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.workbench.assets.visible_limit += PAGE_LIMIT;
                        cx.notify();
                    })),
            );
        }
    }

    let mut left_col = div()
        .debug_selector(|| "asset-tree-pane".into())
        .w_full()
        .h_full()
        .flex_shrink_0()
        .rounded(px(8.0))
        .overflow_hidden()
        .bg(theme::cream())
        .border_1()
        .border_color(theme::rule())
        .flex()
        .flex_col();

    if st.total_count > 0 {
        let mut left_header =
            div()
                .px_3()
                .py_2()
                .border_b_1()
                .border_color(theme::rule())
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .text_xs()
                .child(div().truncate().text_color(theme::muted_ink()).child(
                    if cur_dir.is_empty() {
                        format!("根目录（匹配 {} 项）", st.directory_view.total_matches)
                    } else {
                        format!("{cur_dir}（匹配 {} 项）", st.directory_view.total_matches)
                    },
                ));
        if let Some(btn) = up_btn {
            left_header = left_header.child(btn);
        }
        left_col = left_col.child(left_header);
    }
    left_col = left_col.child(tree_list);

    let right_col = render_preview_pane(app, cx);

    let mut root = div().flex().flex_col().size_full().gap(px(12.0));

    if let Some(notice) = st.status_notice.clone() {
        root = root.child(
            div()
                .px(px(14.0))
                .py(px(8.0))
                .rounded(px(6.0))
                .bg(theme::peach())
                .border_1()
                .border_color(theme::rule())
                .text_xs()
                .text_color(theme::ink())
                .child(notice),
        );
    }

    let split = SplitPane::horizontal("workbench-assets", left_col, right_col)
        .first_size(px(f32::from(
            Session::config(cx).split_layout.assets_tree_width,
        )))
        .minimums(px(f32::from(SplitLayout::TREE_MIN)), px(300.0))
        .on_resize(cx.listener(|this, &width, window, cx| {
            this.save_split_layout(
                LayoutChange::AssetsTree(f32::from(width).round() as u16),
                window,
                cx,
            );
        }));
    root.child(div().flex_1().min_h_0().child(split))
}

fn render_preview_pane(
    app: &ModStudioApp,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<> {
    let st = &app.workbench.assets;
    let mode = st.preview_mode;
    let active_entry = st.active_entry.clone();

    let pmode_btn = |id: &'static str,
                     label: &'static str,
                     target: AssetPreviewMode,
                     cx: &mut Context<ModStudioApp>| {
        let entry_opt = active_entry.clone();
        let b = Button::new(id).xsmall().label(label);
        let b = if mode == target {
            b.primary()
        } else {
            b.secondary()
        };
        b.on_click(cx.listener(move |this, _, _, cx| {
            this.workbench.assets.preview_mode = target;
            if let Some(entry) = &entry_opt {
                this.wb_preview_entry(entry.clone(), target, cx);
            } else {
                cx.notify();
            }
        }))
    };

    let b_auto = pmode_btn("wb-pm-auto", "自动预览", AssetPreviewMode::Auto, cx);
    let b_json = pmode_btn("wb-pm-json", "JSON", AssetPreviewMode::Json, cx);
    let b_bp = pmode_btn("wb-pm-bp", "蓝图反编译", AssetPreviewMode::Blueprint, cx);

    let title_text = active_entry
        .as_ref()
        .map(|e| e.path.clone())
        .unwrap_or_else(|| "未选择资源".to_string());

    let content = match &st.preview {
        RenderedAssetPreview::Empty => div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(10.0))
            .p(px(24.0))
            .child(svg_icon("icons/package.svg", 24.0, theme::muted_ink()))
            .child(
                div()
                    .text_size(px(13.0))
                    .text_color(theme::muted_ink())
                    .child("单击文件以查看预览。"),
            )
            .into_any_element(),
        RenderedAssetPreview::Texture { name, image } => div()
            .size_full()
            .p_4()
            .bg(theme::surface_ink())
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_2()
            .child(
                div()
                    .text_xs()
                    .text_color(theme::ink_muted())
                    .child(format!("贴图：{name}")),
            )
            .child(img(image.clone()).max_w(px(640.0)).max_h(px(520.0)))
            .into_any_element(),
        RenderedAssetPreview::Model { name } => {
            if let Some(hosted) = &app.model_webview {
                div()
                    .size_full()
                    .child(hosted.entity().clone())
                    .into_any_element()
            } else {
                div()
                    .p_6()
                    .text_xs()
                    .text_color(theme::muted_ink())
                    .child(format!("正在初始化离线 3D 预览宿主以加载 {name}……"))
                    .into_any_element()
            }
        }
        RenderedAssetPreview::Code {
            name,
            is_blueprint,
            lines,
        } => {
            let query = st.code_find_input.read(cx).value().to_string();
            let case_sensitive = st.code_find_case_sensitive;
            let matches = find_matching_lines(lines, &query, case_sensitive);
            let match_count = matches.len();
            let cur_match_line = matches
                .get(st.code_find_cursor % match_count.max(1))
                .copied();

            let case_btn = {
                let b = Button::new("wb-find-case").xsmall().label("区分大小写");
                let b = if case_sensitive {
                    b.primary()
                } else {
                    b.secondary()
                };
                b.on_click(cx.listener(|this, _, _, cx| {
                    this.workbench.assets.code_find_case_sensitive =
                        !this.workbench.assets.code_find_case_sensitive;
                    this.workbench.assets.code_find_cursor = 0;
                    cx.notify();
                }))
            };
            let prev_hit = Button::new("wb-find-prev")
                .secondary()
                .xsmall()
                .label("↑")
                .on_click(cx.listener(move |this, _, _, cx| {
                    if match_count > 0 {
                        this.workbench.assets.code_find_cursor =
                            (this.workbench.assets.code_find_cursor + match_count - 1)
                                % match_count;
                        cx.notify();
                    }
                }));
            let next_hit = Button::new("wb-find-next")
                .secondary()
                .xsmall()
                .label("↓")
                .on_click(cx.listener(move |this, _, _, cx| {
                    if match_count > 0 {
                        this.workbench.assets.code_find_cursor =
                            (this.workbench.assets.code_find_cursor + 1) % match_count;
                        cx.notify();
                    }
                }));

            // 窗口化渲染：大文本默认显示当前命中行附近或前 600 行，保持 60fps 流畅滚动。
            let start_line = cur_match_line.map(|m| m.saturating_sub(20)).unwrap_or(0);
            let end_line = (start_line + 600).min(lines.len());

            let mut code_scroll = div()
                .id("wb-code-preview-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p_3()
                .bg(theme::paper())
                .flex()
                .flex_col()
                .gap(px(2.0));

            for (offset, line) in lines[start_line..end_line].iter().enumerate() {
                let line_no = start_line + offset;
                let is_hit = cur_match_line == Some(line_no);
                let tokens = if *is_blueprint {
                    lex_blueprint_line(line)
                } else {
                    lex_json_line(line)
                };
                let mut line_row = div()
                    .flex()
                    .gap_2()
                    .px_1()
                    .rounded(px(3.0))
                    .bg(if is_hit {
                        theme::peach()
                    } else {
                        gpui_kit::transparent_black()
                    })
                    .text_xs()
                    .child(
                        div()
                            .w(px(44.0))
                            .flex_shrink_0()
                            .text_color(theme::muted_ink())
                            .child(format!("{:>4}", line_no + 1)),
                    );

                let mut spans = div().flex().flex_wrap().flex_1();
                for tok in tokens {
                    let color = match tok.kind {
                        TokenKind::Keyword | TokenKind::BoolOrNull => rgb(0x9c362c),
                        TokenKind::TypeName | TokenKind::Property => rgb(0x244e76),
                        TokenKind::Function => rgb(0x6e417f),
                        TokenKind::LabelOrOp | TokenKind::Number => rgb(0x79532e),
                        TokenKind::String => rgb(0x316149),
                        TokenKind::Comment => rgb(0x625b51),
                        TokenKind::Plain => rgb(0x20201e),
                    };
                    spans = spans.child(div().text_color(color).child(tok.text));
                }
                line_row = line_row.child(spans);
                code_scroll = code_scroll.child(line_row);
            }

            div()
                .flex()
                .flex_col()
                .size_full()
                .child(
                    div()
                        .px_3()
                        .py_1()
                        .bg(theme::surface_cream())
                        .border_b_1()
                        .border_color(theme::rule())
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(div().w(px(200.0)).child(Input::new(&st.code_find_input)))
                                .child(case_btn)
                                .child(prev_hit)
                                .child(next_hit)
                                .child(div().text_xs().text_color(theme::muted_ink()).child(
                                    if query.is_empty() {
                                        format!("{name}（共 {} 行）", lines.len())
                                    } else {
                                        format!("匹配 {match_count} 行")
                                    },
                                )),
                        ),
                )
                .child(code_scroll)
                .into_any_element()
        }
    };

    let mut pane = div()
        .flex_1()
        .min_w_0()
        .h_full()
        .rounded(px(8.0))
        .overflow_hidden()
        .bg(theme::cream())
        .border_1()
        .border_color(theme::rule())
        .flex()
        .flex_col();

    if active_entry.is_some() {
        pane = pane.child(
            div()
                .px_3()
                .py_2()
                .bg(theme::cream())
                .border_b_1()
                .border_color(theme::rule())
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .text_xs()
                        .font_semibold()
                        .truncate()
                        .flex_1()
                        .child(title_text),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(b_auto)
                        .child(b_json)
                        .child(b_bp),
                ),
        );
    }

    let preview_p = st
        .preview_enter
        .sample(app.frame_now, Duration::ZERO, app.reduced_motion)
        .0;
    let preview_dy = if app.reduced_motion {
        0.0
    } else {
        content_in_offset_y(preview_p)
    };
    pane.child(
        div()
            .relative()
            .top(px(preview_dy))
            .opacity(clamp_opacity(preview_p))
            .flex_1()
            .min_h_0()
            .size_full()
            .child(content),
    )
}
