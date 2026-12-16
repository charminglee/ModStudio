//! 工作台原生资源浏览器：CUE4Parse 百万级目录索引、快照差异对比、四合一预览（贴图／离线 3D／JSON／蓝图高亮）与批量导出。

use crate::app::Session;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::StyledImage as _;
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::input::InputState;
use gpui_kit::{
    AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    RenderImage, StatefulInteractiveElement as _, Styled as _, Window, div, img, px,
};
use image::{Frame, RgbaImage};
use modstudio_core::logger::AppLogger;
use modstudio_ui_kit::button::{Button, ButtonSize, ButtonVariant};
use modstudio_ui_kit::form::TextInput;
use modstudio_workbench::assets::{
    AssetDirectory, AssetEntry, AssetIndexCache, AssetMode, AssetPreview, AssetPreviewFormat,
    AssetPreviewMode, AssetQuery, export_assets, list_snapshots, preview_asset,
};
use modstudio_workbench::blueprint_lex::{
    TokenKind, find_matching_lines, lex_blueprint_line, lex_json_line,
};
use smallvec::smallvec;

use super::WorkbenchPage;
use crate::assets::svg_icon;
use crate::motion::{
    MOTION_NORMAL, MotionCurve, OneShotTransition, clamp_opacity, content_in_offset_y,
};
use modstudio_ui_kit::theme::ThemeManager;

mod tree;

pub(super) use tree::{render_assets_toolbar, render_assets_view};

#[derive(Clone, Copy, PartialEq, Eq)]
enum AssetJob {
    Rebuild,
    Snapshot,
    Export,
}

enum RenderedAssetPreview {
    Empty,
    Loading,
    Failed(String),
    Texture {
        name: String,
        image: Arc<RenderImage>,
    },
    Model {
        name: String,
        pending: Option<Vec<u8>>,
    },
    Code {
        name: String,
        is_blueprint: bool,
        lines: Vec<String>,
    },
}

pub struct AssetBrowserState {
    index_cache: Arc<AssetIndexCache>,
    pub(super) query_task: Option<gpui::Task<()>>,
    pub(super) query_dirty: bool,
    query_error: Option<String>,
    tree_scroll: gpui::UniformListScrollHandle,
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
    selected: BTreeMap<String, AssetEntry>,
    pub active_entry: Option<AssetEntry>,
    pub preview_mode: AssetPreviewMode,
    preview: RenderedAssetPreview,
    preview_running: bool,
    preview_pending: bool,
    pub last_export_dir: Option<PathBuf>,
    job: Option<AssetJob>,
    pub status_notice: Option<String>,
    list_enter: OneShotTransition,
    preview_enter: OneShotTransition,
}

impl AssetBrowserState {
    pub fn new(window: &mut Window, cx: &mut Context<WorkbenchPage>) -> Self {
        let search_input = cx.new(|cx| InputState::new(window, cx).placeholder("搜索资源"));
        let code_find_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("在预览文本中查找……"));
        Self {
            index_cache: Arc::default(),
            query_task: None,
            query_dirty: false,
            query_error: None,
            tree_scroll: gpui::UniformListScrollHandle::new(),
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
            selected: BTreeMap::new(),
            active_entry: None,
            preview_mode: AssetPreviewMode::Auto,
            preview: RenderedAssetPreview::Empty,
            preview_running: false,
            preview_pending: false,
            last_export_dir: None,
            job: None,
            status_notice: None,
            list_enter: OneShotTransition::settled(),
            preview_enter: OneShotTransition::settled(),
        }
    }

    pub(crate) fn take_pending_glb(&mut self) -> Option<(String, Vec<u8>)> {
        if let RenderedAssetPreview::Model { name, pending } = &mut self.preview {
            pending.take().map(|bytes| (name.clone(), bytes))
        } else {
            None
        }
    }

    pub(super) fn invalidate_index(&mut self, cx: &Context<WorkbenchPage>) {
        let old = std::mem::take(&mut self.index_cache);
        let directory = std::mem::take(&mut self.directory_view);
        cx.background_executor()
            .spawn(async move {
                drop((old, directory));
            })
            .detach();
        self.query_task = None;
        self.query_dirty = false;
        self.query_error = None;
        self.total_count = 0;
        self.effective_count = 0;
        self.snapshots.clear();
        self.selected_snapshot_idx = 0;
        self.current_dir.clear();
        self.selected.clear();
        self.active_entry = None;
        self.preview = RenderedAssetPreview::Empty;
        self.preview_pending = false;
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

impl WorkbenchPage {
    fn run_asset_job<T: Send + 'static>(
        &mut self,
        operation: AssetJob,
        cx: &mut Context<Self>,
        work: impl FnOnce(modstudio_core::config::AppConfigData) -> anyhow::Result<T> + Send + 'static,
        publish: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
    ) {
        if self.assets.job.is_some() {
            return;
        }
        self.assets.job = Some(operation);
        let label = match operation {
            AssetJob::Rebuild => "建立资源索引",
            AssetJob::Snapshot => "保存资源快照",
            AssetJob::Export => "导出勾选资源",
        };
        let message = format!("正在{label}……");
        AppLogger::global().info(&message);
        self.assets.status_notice = Some(message);
        cx.notify();
        let original = Arc::downgrade(&self.assets.index_cache);
        let cfg = Session::config(cx).clone();
        let task = Session::runtime(cx).spawn_blocking(move || work(cfg));
        cx.spawn(async move |page, cx| {
            let result = task
                .await
                .map_err(anyhow::Error::from)
                .and_then(|r| r)
                .map_err(|error| {
                    let message = format!("{label}失败：{error:#}");
                    AppLogger::global().error(&message);
                    message
                });
            let _ = page.update(cx, |page, cx| {
                page.assets.job = None;
                if original.ptr_eq(&Arc::downgrade(&page.assets.index_cache)) {
                    match result {
                        Ok(result) => publish(page, result, cx),
                        Err(message) => page.assets.status_notice = Some(message),
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn rebuild_index(&mut self, cx: &mut Context<Self>) {
        self.run_asset_job(
            AssetJob::Rebuild,
            cx,
            |cfg| {
                let mut next = AssetIndexCache::default();
                next.rebuild(&cfg).map(|summary| (Arc::new(next), summary))
            },
            |page, (next, summary), cx| {
                page.snapshots_read = None;
                page.assets.invalidate_index(cx);
                cx.emit(super::WorkbenchEvent::ModelChanged);
                let state = &mut page.assets;
                state.index_cache = next;
                state.total_count = summary.total_count;
                state.effective_count = summary.effective_count;
                state.snapshots = summary.snapshots;
                state.status_notice = Some(format!(
                    "索引已就绪：总计 {} 条，当前生效 {} 条，挂载容器 {} 个。",
                    summary.total_count,
                    summary.effective_count,
                    summary.archives.len()
                ));
                page.refresh_query(cx);
            },
        );
    }

    fn save_snapshot(&mut self, cx: &mut Context<Self>) {
        let index = self.assets.index_cache.clone();
        self.run_asset_job(
            AssetJob::Snapshot,
            cx,
            move |cfg| {
                index
                    .save_snapshot(&cfg)
                    .map(|name| (name, list_snapshots(&cfg)))
            },
            |page, (name, snapshots), cx| {
                page.snapshots_read = None;
                let state = &mut page.assets;
                state.snapshots = snapshots;
                state.selected_snapshot_idx =
                    state.snapshots.iter().position(|s| s == &name).unwrap_or(0);
                state.status_notice = Some(format!("已保存快照：{name}"));
                page.refresh_query(cx);
            },
        );
    }

    fn export_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.assets.job.is_some() || self.assets.selected.is_empty() {
            return;
        }
        let targets: Vec<_> = self.assets.selected.values().cloned().collect();
        let original = Arc::downgrade(&self.assets.index_cache);
        let mut dlg = rfd::AsyncFileDialog::new()
            .set_parent(window)
            .set_title("选择资源导出目录");
        if let Some(prev) = &self.assets.last_export_dir {
            dlg = dlg.set_directory(prev);
        }
        Session::run_file_dialog(
            window,
            cx,
            || dlg.pick_folder(),
            move |page, handle, _, cx| {
                if !original.ptr_eq(&Arc::downgrade(&page.assets.index_cache)) {
                    return;
                }
                let dest_dir = PathBuf::from(handle);
                page.assets.last_export_dir = Some(dest_dir.clone());
                page.run_asset_job(
                    AssetJob::Export,
                    cx,
                    move |cfg| export_assets(&cfg, &targets, &dest_dir),
                    |page, report, _| {
                        let message = if report.failures.is_empty() {
                            format!(
                                "已导出 {} 项资源到 {}。",
                                report.exported,
                                report.directory.display()
                            )
                        } else {
                            format!(
                                "导出完成 {} 项，失败 {} 项，详情见日志。",
                                report.exported,
                                report.failures.len()
                            )
                        };
                        page.assets.status_notice = Some(message);
                    },
                );
            },
        );
    }

    pub(super) fn refresh_query(&mut self, cx: &mut Context<Self>) {
        self.assets.query_task = None;
        self.assets.query_error = None;
        self.assets.query_dirty = true;
        cx.notify();
        if !self.visible || self.tab != super::WorkbenchSubTab::Assets {
            return;
        }

        let snapshot = self
            .assets
            .snapshots
            .get(self.assets.selected_snapshot_idx)
            .cloned()
            .unwrap_or_default();
        let search = self.assets.search_input.read(cx).value().to_string();
        let query = AssetQuery {
            mode: Some(self.assets.mode),
            archives: Vec::new(),
            snapshot,
            search,
            directory: self.assets.current_dir.clone(),
            only_ht_content: self.assets.only_ht_content,
        };
        let cfg = Session::config(cx).clone();
        let state = &mut self.assets;
        let index = state.index_cache.clone();
        state.query_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(60))
                .await;
            let result = cx
                .background_executor()
                .spawn(async move { index.query(&cfg, &query) })
                .await;
            let _ = this.update(cx, |view, cx| {
                let state = &mut view.assets;
                state.query_dirty = false;
                match result {
                    Ok(dir) => {
                        state.directory_view = dir;
                        state
                            .tree_scroll
                            .scroll_to_item_strict(0, gpui::ScrollStrategy::Top);
                        state.trigger_list_enter(Instant::now(), view.reduced_motion);
                    }
                    Err(error) => {
                        let message = format!("查询失败：{error:#}");
                        AppLogger::global().warning(&message);
                        state.directory_view = AssetDirectory::default();
                        state.query_error = Some(message);
                    }
                }
                cx.notify();
            });
        }));
    }

    fn preview_entry(&mut self, entry: AssetEntry, mode: AssetPreviewMode, cx: &mut Context<Self>) {
        let state = &mut self.assets;
        state.active_entry = Some(entry);
        state.preview_mode = mode;
        state.preview = RenderedAssetPreview::Loading;
        state.preview_pending = true;
        state.code_find_cursor = 0;
        cx.emit(super::WorkbenchEvent::ModelChanged);
        self.start_preview(cx);
        cx.notify();
    }

    // CUE4Parse 在外部进程运行，连续选择期间最多保留当前任务和最后一次选择。
    pub(super) fn start_preview(&mut self, cx: &mut Context<Self>) {
        let state = &mut self.assets;
        if !self.visible
            || self.tab != super::WorkbenchSubTab::Assets
            || state.preview_running
            || !state.preview_pending
        {
            return;
        }
        let Some(entry) = state.active_entry.clone() else {
            return;
        };
        state.preview_running = true;
        state.preview_pending = false;
        let mode = state.preview_mode;
        let cfg = Session::config(cx).clone();
        let task = Session::runtime(cx).spawn_blocking(move || {
            let preview = preview_asset(&cfg, &entry, mode)?;
            RenderedAssetPreview::try_from(preview)
        });
        cx.spawn(async move |view, cx| {
            let result = task.await.map_err(anyhow::Error::from).and_then(|r| r);
            let _ = view.update(cx, |page, cx| page.finish_preview(result, cx));
        })
        .detach();
    }

    fn finish_preview(
        &mut self,
        result: anyhow::Result<RenderedAssetPreview>,
        cx: &mut Context<Self>,
    ) {
        let state = &mut self.assets;
        state.preview_running = false;
        if state.preview_pending {
            self.start_preview(cx);
            return;
        }
        if !matches!(state.preview, RenderedAssetPreview::Loading) {
            return;
        }
        state.preview = result.unwrap_or_else(|error| {
            let reason = format!("预览失败：{error:#}");
            AppLogger::global().warning(&reason);
            RenderedAssetPreview::Failed(reason)
        });
        state.trigger_preview_enter(Instant::now(), self.reduced_motion);
        cx.emit(super::WorkbenchEvent::ModelChanged);
        cx.notify();
    }
}

impl TryFrom<AssetPreview> for RenderedAssetPreview {
    type Error = anyhow::Error;
    fn try_from(preview: AssetPreview) -> anyhow::Result<Self> {
        let AssetPreview {
            name,
            format,
            bytes,
        } = preview;
        Ok(match format {
            AssetPreviewFormat::Texture => Self::Texture {
                name,
                image: decode_png_to_render_image(&bytes)
                    .ok_or_else(|| anyhow::anyhow!("贴图字节解码失败。"))?,
            },
            AssetPreviewFormat::Model => Self::Model {
                name,
                pending: Some(bytes),
            },
            AssetPreviewFormat::Json | AssetPreviewFormat::Blueprint => Self::Code {
                name,
                is_blueprint: format == AssetPreviewFormat::Blueprint,
                lines: String::from_utf8_lossy(&bytes)
                    .lines()
                    .map(str::to_owned)
                    .collect(),
            },
        })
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

fn render_preview_pane(
    app: &WorkbenchPage,
    cx: &mut Context<WorkbenchPage>,
) -> impl IntoElement + use<> {
    let colors = ThemeManager::current(cx).colors;
    let st = &app.assets;
    let mode = st.preview_mode;
    let active_entry = st.active_entry.clone();

    let pmode_btn = |id: &'static str,
                     label: &'static str,
                     target: AssetPreviewMode,
                     cx: &mut Context<WorkbenchPage>| {
        let entry_opt = active_entry.clone();
        let b = Button::new(id).size(ButtonSize::Small).label(label);
        let b = if mode == target {
            b.variant(ButtonVariant::Primary)
        } else {
            b
        };
        b.on_click(cx.listener(move |this, _, _, cx| {
            this.assets.preview_mode = target;
            if let Some(entry) = &entry_opt {
                this.preview_entry(entry.clone(), target, cx);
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
            .child(svg_icon("icons/package.svg", 24.0, colors.text_muted))
            .child(
                div()
                    .text_size(px(13.0))
                    .text_color(colors.text_muted)
                    .child("单击文件以查看预览。"),
            )
            .into_any_element(),
        RenderedAssetPreview::Loading => div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .text_sm()
            .text_color(colors.text_muted)
            .child("正在解析预览……")
            .into_any_element(),
        RenderedAssetPreview::Failed(reason) => div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .p_4()
            .text_sm()
            .text_color(colors.danger)
            .child(reason.clone())
            .into_any_element(),
        RenderedAssetPreview::Texture { name, image } => div()
            .size_full()
            .p_4()
            .bg(colors.inverse_surface)
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_2()
            .child(
                div()
                    .text_xs()
                    .text_color(colors.inverse_text_muted)
                    .child(format!("贴图：{name}")),
            )
            .child(
                div().flex_1().w_full().min_h_0().child(
                    img(image.clone())
                        .size_full()
                        .object_fit(gpui::ObjectFit::Contain),
                ),
            )
            .into_any_element(),
        RenderedAssetPreview::Model { name, .. } => {
            if let Some(hosted) = &app.model_webview {
                div().size_full().child(hosted.clone()).into_any_element()
            } else {
                div()
                    .p_6()
                    .text_xs()
                    .text_color(colors.text_muted)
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
                let b = Button::new("wb-find-case")
                    .size(ButtonSize::Small)
                    .label("区分大小写");
                let b = if case_sensitive {
                    b.variant(ButtonVariant::Primary)
                } else {
                    b
                };
                b.on_click(cx.listener(|this, _, _, cx| {
                    this.assets.code_find_case_sensitive = !this.assets.code_find_case_sensitive;
                    this.assets.code_find_cursor = 0;
                    cx.notify();
                }))
            };
            let prev_hit = Button::new("wb-find-prev")
                .size(ButtonSize::Small)
                .label("↑")
                .on_click(cx.listener(move |this, _, _, cx| {
                    if match_count > 0 {
                        this.assets.code_find_cursor =
                            (this.assets.code_find_cursor + match_count - 1) % match_count;
                        cx.notify();
                    }
                }));
            let next_hit = Button::new("wb-find-next")
                .size(ButtonSize::Small)
                .label("↓")
                .on_click(cx.listener(move |this, _, _, cx| {
                    if match_count > 0 {
                        this.assets.code_find_cursor =
                            (this.assets.code_find_cursor + 1) % match_count;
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
                .bg(colors.canvas)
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
                        colors.highlight
                    } else {
                        gpui_kit::transparent_black()
                    })
                    .text_xs()
                    .child(
                        div()
                            .w(px(44.0))
                            .flex_shrink_0()
                            .text_color(colors.text_muted)
                            .child(format!("{:>4}", line_no + 1)),
                    );

                let mut spans = div().flex().flex_wrap().flex_1();
                for tok in tokens {
                    let color = match tok.kind {
                        TokenKind::Keyword | TokenKind::BoolOrNull => colors.syntax_keyword,
                        TokenKind::TypeName | TokenKind::Property => colors.syntax_property,
                        TokenKind::Function => colors.syntax_function,
                        TokenKind::LabelOrOp | TokenKind::Number => colors.syntax_number,
                        TokenKind::String => colors.syntax_string,
                        TokenKind::Comment => colors.syntax_comment,
                        TokenKind::Plain => colors.text,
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
                        .bg(colors.surface_translucent)
                        .border_b_1()
                        .border_color(colors.rule)
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .w(px(200.0))
                                        .child(TextInput::new(&st.code_find_input)),
                                )
                                .child(case_btn)
                                .child(prev_hit)
                                .child(next_hit)
                                .child(div().text_xs().text_color(colors.text_muted).child(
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
        .bg(colors.surface)
        .border_1()
        .border_color(colors.rule)
        .flex()
        .flex_col();

    if active_entry.is_some() {
        pane = pane.child(
            div()
                .px_3()
                .py_2()
                .bg(colors.surface)
                .border_b_1()
                .border_color(colors.rule)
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

#[cfg(test)]
mod tests;
