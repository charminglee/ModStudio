//! 工作台 Spine 2D 编辑器：游戏内提取、UE 二进制解析、IceBone 骨骼姿态检查器与 wgpu 2D 实时离屏画布。

use crate::app::Session;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use gpui::{InteractiveElement as _, StyledImage as _};
use gpui_kit::{
    AppContext as _, Context, Entity, IntoElement, ParentElement as _, RenderImage, Styled as _,
    Window, div, img, px,
};
use image::{Frame, RgbaImage};
use modstudio_core::cache::format_bytes;
use modstudio_core::config::{LayoutChange, SplitLayout};
use modstudio_core::logger::AppLogger;
use modstudio_render::{SpineOffscreenRenderer, SpineVertex};
use modstudio_ui_kit::button::{Button, ButtonSize, ButtonVariant};
use modstudio_ui_kit::feedback::InlineNotice;
use modstudio_ui_kit::form::{InputState, TextInput};
use modstudio_ui_kit::split::SplitPane;
use modstudio_workbench::spine_native::{
    SolvedBone, SpineFile, SpineJsonDocument, load_game_spine, load_local_spine, save_spine_files,
    skeleton_files, solve_spine_json_pose,
};
use smallvec::smallvec;

use super::{WorkbenchPage, WorkbenchSubTab};
use crate::assets::svg_icon;
use modstudio_ui_kit::theme::ThemeManager;
use modstudio_ui_kit::tokens::Colors;

struct SpineDocument {
    files: Arc<[SpineFile]>,
    json: Option<Arc<SpineJsonDocument>>,
}

impl SpineDocument {
    fn parse(files: Vec<SpineFile>) -> anyhow::Result<Self> {
        let files = skeleton_files(files)?;
        let json = if files[0].name.to_ascii_lowercase().ends_with(".json") {
            let doc: SpineJsonDocument = serde_json::from_slice(&files[0].bytes)?;
            anyhow::ensure!(!doc.bones.is_empty(), "JSON 中没有骨骼。");
            Some(Arc::new(doc))
        } else {
            None
        };
        Ok(Self {
            files: files.into(),
            json,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SpineJob {
    Extract,
    Import,
    Export,
}

enum SpineUpdate {
    Loaded(SpineDocument),
    Exported(PathBuf),
}

pub(super) struct SpineEditorState {
    skeleton_query_input: Entity<InputState>,
    document: Option<SpineDocument>,
    job: Option<SpineJob>,
    solved_bones: Arc<[SolvedBone]>,
    scroll: gpui::UniformListScrollHandle,
    anim_phase: f32,
    zoom: f32,
    rendering: bool,
    render_pending: bool,
    pub(super) renderer: Option<SpineOffscreenRenderer>,
    adapter_name: String,
    last_render_ms: f64,
    frame: Option<Arc<RenderImage>>,
    render_error: Option<String>,
    notice: Option<String>,
}

impl SpineEditorState {
    pub(super) fn new(window: &mut Window, cx: &mut Context<WorkbenchPage>) -> Self {
        let skeleton_query_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder("SP_YEMJX_Data");
            s.set_value("SP_YEMJX_Data".to_string(), window, cx);
            s
        });
        Self {
            skeleton_query_input,
            document: None,
            job: None,
            scroll: Default::default(),
            solved_bones: Arc::default(),
            anim_phase: 0.0,
            zoom: 1.0,
            rendering: false,
            render_pending: false,
            renderer: None,
            adapter_name: String::new(),
            last_render_ms: 0.0,
            frame: None,
            render_error: None,
            notice: None,
        }
    }

    fn finish_job(&mut self, result: anyhow::Result<SpineUpdate>) {
        let job = self.job.take();
        self.notice = match result {
            Ok(SpineUpdate::Loaded(document)) => {
                AppLogger::global()
                    .info(format!("已载入 Spine 骨架「{}」。", document.files[0].name));
                self.render_pending = document.json.is_some();
                self.document = Some(document);
                self.solved_bones = Arc::default();
                self.scroll = Default::default();
                self.anim_phase = 0.;
                self.frame = None;
                self.last_render_ms = 0.;
                self.render_error = None;
                None
            }
            Ok(SpineUpdate::Exported(directory)) => {
                let message = format!("已导出 Spine 骨架至「{}」。", directory.display());
                AppLogger::global().info(&message);
                Some(message)
            }
            Err(error) => {
                let label = if job == Some(SpineJob::Export) {
                    "导出"
                } else {
                    "载入"
                };
                let message = format!("{label}骨架失败：{error:#}");
                AppLogger::global().error(&message);
                Some(message)
            }
        };
    }
}

/// 将 `IceBone` 求解出的骨骼节点转换为 NDC 三角形菱形骨棒顶点数组供 `wgpu` 绘制。
fn build_bone_vertices(bones: &[SolvedBone], zoom: f32, colors: Colors) -> Vec<SpineVertex> {
    let mut verts = Vec::with_capacity(bones.len() * 6);
    let scale_x = zoom / 240.0;
    let scale_y = zoom / 160.0;

    let accent: gpui::Rgba = colors.accent.into();
    let canvas: gpui::Rgba = colors.canvas.into();
    let tip_color = [accent.r, accent.g, accent.b, accent.a];
    for (idx, b) in bones.iter().enumerate() {
        let sx = b.world_x * scale_x;
        let sy = b.world_y * scale_y;
        let ex = b.tip_x * scale_x;
        let ey = b.tip_y * scale_y;
        let dx = ex - sx;
        let dy = ey - sy;
        let len = (dx * dx + dy * dy).sqrt().max(0.01);
        let nx = -dy / len * 0.024 * zoom.clamp(0.6, 1.8);
        let ny = dx / len * 0.024 * zoom.clamp(0.6, 1.8);
        let mid_x = sx + dx * 0.22;
        let mid_y = sy + dy * 0.22;

        let color = if idx == 0 {
            tip_color
        } else {
            [canvas.r, canvas.g, canvas.b, canvas.a * 0.95]
        };

        // 骨根小三角
        verts.push(SpineVertex {
            pos: [sx, sy],
            color,
        });
        verts.push(SpineVertex {
            pos: [mid_x + nx, mid_y + ny],
            color,
        });
        verts.push(SpineVertex {
            pos: [mid_x - nx, mid_y - ny],
            color,
        });
        // 骨身主三角
        verts.push(SpineVertex {
            pos: [mid_x + nx, mid_y + ny],
            color,
        });
        verts.push(SpineVertex {
            pos: [mid_x - nx, mid_y - ny],
            color,
        });
        verts.push(SpineVertex {
            pos: [ex, ey],
            color: tip_color,
        });
    }
    verts
}

impl WorkbenchPage {
    pub(crate) fn spine_job_running(&self) -> bool {
        self.spine.job.is_some()
    }

    fn request_spine_frame(&mut self, cx: &mut Context<Self>) {
        self.spine.render_pending = true;
        self.resume_spine(cx);
    }

    pub(super) fn resume_spine(&mut self, cx: &mut Context<Self>) {
        let st = &mut self.spine;
        if !st.render_pending || st.rendering || !self.visible || self.tab != WorkbenchSubTab::Spine
        {
            return;
        }
        st.render_pending = false;
        let Some(json) = st.document.as_ref().and_then(|doc| doc.json.clone()) else {
            return;
        };
        let source = json.clone();
        let mut renderer = st.renderer.take();
        st.rendering = true;
        st.render_error = None;
        let phase = st.anim_phase;
        let zoom = st.zoom;
        let colors = ThemeManager::current(cx).colors;
        let job = Session::runtime(cx).spawn_blocking(move || {
            let bones: Arc<[_]> = solve_spine_json_pose(&source, phase).into();
            let vertices = build_bone_vertices(&bones, zoom, colors);
            let mut render = || -> anyhow::Result<_> {
                let gpu = match renderer.as_mut() {
                    Some(gpu) => gpu,
                    None => renderer.insert(SpineOffscreenRenderer::new()?),
                };
                let started = Instant::now();
                let frame = gpu.render_triangles(680, 420, &vertices)?;
                let image = RgbaImage::from_raw(frame.width, frame.height, frame.bgra_pixels)
                    .ok_or_else(|| anyhow::anyhow!("离屏帧尺寸异常。"))?;
                Ok((started.elapsed().as_secs_f64() * 1000., image))
            };
            let frame = render();
            (renderer, bones, frame)
        });
        cx.spawn(async move |page, cx| {
            let result = job.await;
            let _ = page.update(cx, |page, cx| {
                let st = &mut page.spine;
                st.rendering = false;
                let current = !st.render_pending
                    && st
                        .document
                        .as_ref()
                        .and_then(|doc| doc.json.as_ref())
                        .is_some_and(|active| Arc::ptr_eq(active, &json));
                let frame = match result {
                    Ok((renderer, bones, frame)) => {
                        st.renderer = renderer;
                        if current {
                            st.solved_bones = bones;
                        }
                        frame
                    }
                    Err(error) => Err(error.into()),
                };
                if current {
                    match frame {
                        Ok((elapsed, image)) => {
                            if let Some(gpu) = &st.renderer {
                                st.adapter_name = gpu.adapter_name().to_owned();
                            }
                            st.last_render_ms = elapsed;
                            st.frame =
                                Some(Arc::new(RenderImage::new(smallvec![Frame::new(image)])));
                        }
                        Err(error) => {
                            let message = format!("wgpu 渲染骨骼帧失败：{error:#}");
                            AppLogger::global().error(&message);
                            st.frame = None;
                            st.last_render_ms = 0.;
                            st.adapter_name = "不可用".into();
                            st.render_error = Some(message);
                        }
                    }
                }
                page.resume_spine(cx);
                if page.visible && page.tab == WorkbenchSubTab::Spine {
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn run_spine_job(
        &mut self,
        kind: SpineJob,
        notice: String,
        work: impl FnOnce() -> anyhow::Result<SpineUpdate> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.spine_job_running() {
            return;
        }
        self.spine.job = Some(kind);
        AppLogger::global().info(&notice);
        self.spine.notice = Some(notice);
        cx.notify();

        let job = Session::runtime(cx).spawn_blocking(work);
        cx.spawn(async move |page, cx| {
            let result = job.await.map_err(anyhow::Error::from).and_then(|r| r);
            let _ = page.update(cx, |page, cx| {
                page.spine.finish_job(result);
                page.resume_spine(cx);
                if page.visible && page.tab == WorkbenchSubTab::Spine {
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn wb_spine_load_from_game(&mut self, cx: &mut Context<Self>) {
        let name = self
            .spine
            .skeleton_query_input
            .read(cx)
            .value()
            .trim()
            .to_string();
        if name.is_empty() {
            self.spine.notice = Some("请先输入游戏骨架资源名，例如 SP_YEMJX_Data。".to_string());
            cx.notify();
            return;
        }
        let config = Session::config(cx).clone();
        self.run_spine_job(
            SpineJob::Extract,
            format!("正在从游戏容器中提取骨架「{name}」……"),
            move || {
                let files = load_game_spine(&config, &name)?;
                SpineDocument::parse(files).map(SpineUpdate::Loaded)
            },
            cx,
        );
    }

    fn wb_spine_import_local(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dialog = rfd::AsyncFileDialog::new()
            .set_parent(window)
            .set_title("选择 Spine JSON、SKEL 或 UE 原生 .uasset／.uexp 文件")
            .add_filter("Spine 资产", &["json", "uasset", "uexp", "skel", "atlas"]);
        Session::run_file_dialog(
            window,
            cx,
            || dialog.pick_files(),
            |page, handles, _, cx| {
                let paths: Vec<_> = handles
                    .into_iter()
                    .map(|file| file.path().to_owned())
                    .collect();
                page.run_spine_job(
                    SpineJob::Import,
                    "正在载入本地骨架……".into(),
                    move || {
                        let files = load_local_spine(&paths)?;
                        SpineDocument::parse(files).map(SpineUpdate::Loaded)
                    },
                    cx,
                );
            },
        );
    }

    fn wb_spine_export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(document) = &self.spine.document else {
            return;
        };
        let files = document.files.clone();
        let mut dialog = rfd::AsyncFileDialog::new()
            .set_parent(window)
            .set_title("选择 Spine 导出保存目录");
        let directory = &Session::config(cx).workbench_exports;
        if !directory.is_empty() {
            dialog = dialog.set_directory(directory);
        }
        Session::run_file_dialog(
            window,
            cx,
            || dialog.pick_folder(),
            move |page, handle, _, cx| {
                let directory = handle.path().to_owned();
                page.run_spine_job(
                    SpineJob::Export,
                    "正在导出骨架文件……".into(),
                    move || save_spine_files(&files, &directory).map(SpineUpdate::Exported),
                    cx,
                );
            },
        );
    }
}

pub(super) fn render_spine_toolbar(
    app: &WorkbenchPage,
    cx: &mut Context<WorkbenchPage>,
) -> impl IntoElement + use<> {
    let theme = ThemeManager::current(cx);
    let d = theme.dimensions;
    let st = &app.spine;
    let busy = st.job.is_some();
    div()
        .flex()
        .items_center()
        .justify_end()
        .w_full()
        .min_w_0()
        .gap(d.gap)
        .child(
            div()
                .flex_1()
                .max_w(px(320.0))
                .min_w_0()
                .child(TextInput::new(&st.skeleton_query_input)),
        )
        .child(
            Button::new("wb-spine-extract")
                .label("从游戏载入")
                .variant(ButtonVariant::Primary)
                .disabled(busy)
                .loading(st.job == Some(SpineJob::Extract))
                .on_click(cx.listener(|this, _, _, cx| this.wb_spine_load_from_game(cx))),
        )
        .child(
            Button::new("wb-spine-import")
                .label("打开本地骨架")
                .icon("icons/folder-open.svg")
                .loading(st.job == Some(SpineJob::Import))
                .disabled(busy)
                .on_click(
                    cx.listener(|this, _, window, cx| this.wb_spine_import_local(window, cx)),
                ),
        )
}

pub(super) fn render_spine_editor_view(
    app: &WorkbenchPage,
    cx: &mut Context<WorkbenchPage>,
) -> impl IntoElement + use<> {
    let theme = ThemeManager::current(cx);
    let ty = theme.typography;
    let d = theme.dimensions;
    let colors = theme.colors;
    let st = &app.spine;
    let mut root = div().flex().flex_col().size_full().gap(d.block_gap);

    if let Some(notice) = st.notice.clone() {
        root = root.child(InlineNotice::new("spine-notice", notice));
    }
    if let Some(error) = st.render_error.clone() {
        root = root.child(InlineNotice::new("spine-render-error", error));
    }
    let Some(document) = &st.document else {
        return root.child(
            div()
                .w_full()
                .h(px(280.0))
                .rounded(d.panel_radius)
                .bg(colors.surface)
                .border(d.border)
                .border_color(colors.rule)
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(d.block_gap)
                .p(px(24.0))
                .child(svg_icon("icons/layers.svg", 32.0, colors.text_muted))
                .child(
                    div()
                        .text_size(ty.section_heading)
                        .font_weight(ty.bold)
                        .text_color(colors.text)
                        .child(if st.job.is_some() {
                            "正在载入骨架……"
                        } else if st.notice.is_some() {
                            "骨架载入失败"
                        } else {
                            "尚未载入骨架"
                        }),
                )
                .child(
                    div()
                        .text_size(ty.caption)
                        .text_color(colors.text_muted)
                        .child(
                            "从游戏载入，或打开 Spine 4.2 的 JSON、SKEL、配对的 .uasset 与 .uexp。",
                        ),
                ),
        );
    };

    let export_btn = Button::new("wb-spine-export")
        .size(ButtonSize::Small)
        .label("导出骨架文件")
        .disabled(st.job.is_some())
        .loading(st.job == Some(SpineJob::Export))
        .on_click(cx.listener(|this, _, window, cx| this.wb_spine_export(window, cx)));
    if document.json.is_none() {
        return root.child(
            div()
                .w_full()
                .p_3()
                .rounded(d.panel_radius)
                .bg(colors.surface)
                .border(d.border)
                .border_color(colors.rule)
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(svg_icon("icons/layers.svg", 18., colors.text_muted))
                        .child(
                            div()
                                .flex_1()
                                .font_weight(ty.semibold)
                                .text_sm()
                                .child("骨架文件"),
                        )
                        .child(export_btn),
                )
                .children(document.files.iter().map(|file| {
                    div()
                        .w_full()
                        .p_2()
                        .flex()
                        .gap_2()
                        .bg(colors.canvas)
                        .rounded(d.badge_radius)
                        .text_xs()
                        .child(div().flex_1().min_w_0().truncate().child(file.name.clone()))
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_color(colors.text_muted)
                                .child(format_bytes(file.bytes.len() as u64)),
                        )
                }))
                .child(
                    div()
                        .text_xs()
                        .text_color(colors.text_muted)
                        .child("当前格式支持导出。打开 Spine JSON 可预览骨骼姿态。"),
                ),
        );
    }
    let step_btn = Button::new("wb-spine-step")
        .size(ButtonSize::Small)
        .label("步进姿态")
        .on_click(cx.listener(|this, _, _, cx| {
            this.spine.anim_phase = (this.spine.anim_phase + 0.125) % 1.0;
            this.request_spine_frame(cx);
            cx.notify();
        }));
    let zoom_out = Button::new("wb-spine-zout")
        .size(ButtonSize::Small)
        .label("缩小")
        .disabled(st.zoom <= 0.5)
        .on_click(cx.listener(|this, _, _, cx| {
            this.spine.zoom = (this.spine.zoom - 0.25).max(0.5);
            this.request_spine_frame(cx);
            cx.notify();
        }));
    let zoom_in = Button::new("wb-spine-zin")
        .size(ButtonSize::Small)
        .label("放大")
        .disabled(st.zoom >= 2.5)
        .on_click(cx.listener(|this, _, _, cx| {
            this.spine.zoom = (this.spine.zoom + 0.25).min(2.5);
            this.request_spine_frame(cx);
            cx.notify();
        }));

    let solved = st.solved_bones.clone();
    let bone_list =
        gpui::uniform_list("wb-spine-bones-scroll", solved.len(), move |range, _, _| {
            range
                .map(|idx| {
                    let bone = &solved[idx];
                    div()
                        .debug_selector(move || format!("wb-spine-bone-{idx}"))
                        .w_full()
                        .h(px(32.))
                        .pb_1()
                        .child(
                            div()
                                .size_full()
                                .px_2()
                                .rounded(d.badge_radius)
                                .bg(colors.canvas)
                                .border(d.border)
                                .border_color(colors.rule)
                                .flex()
                                .items_center()
                                .gap_1()
                                .text_xs()
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .font_weight(ty.semibold)
                                        .truncate()
                                        .child(bone.name.clone()),
                                )
                                .child(div().flex_shrink_0().text_color(colors.text_muted).child(
                                    format!(
                                        "（{:.0}，{:.0}）{:.0}°",
                                        bone.world_x, bone.world_y, bone.world_rotation
                                    ),
                                )),
                        )
                })
                .collect()
        })
        .track_scroll(&st.scroll)
        .flex_1()
        .min_h_0()
        .w_full();

    let info_line = format!(
        "骨骼 {} 根 ｜ 缩放 {:.2}× ｜ 单帧回读 {:.2} ms",
        st.solved_bones.len(),
        st.zoom,
        st.last_render_ms
    );

    let bones = div()
        .debug_selector(|| "spine-bones-pane".into())
        .w_full()
        .h_full()
        .flex_shrink_0()
        .p_3()
        .rounded(d.panel_radius)
        .bg(colors.surface)
        .border(d.border)
        .border_color(colors.rule)
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_xs()
                        .font_weight(ty.semibold)
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child("骨骼世界姿态（IceBone）"),
                )
                .child(export_btn),
        )
        .child(bone_list);
    let preview = div()
        .w_full()
        .min_w_0()
        .overflow_hidden()
        .h_full()
        .p_3()
        .rounded(d.panel_radius)
        .bg(colors.surface)
        .border(d.border)
        .border_color(colors.rule)
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .w_full()
                .min_w_0()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_xs()
                        .text_color(colors.text_muted)
                        .child(if st.adapter_name.is_empty() {
                            "wgpu".into()
                        } else {
                            format!("wgpu ｜ {}", st.adapter_name)
                        }),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .flex_shrink_0()
                        .gap_1()
                        .child(step_btn)
                        .child(zoom_out)
                        .child(zoom_in),
                ),
        )
        .child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .w_full()
                .rounded(d.panel_radius)
                .bg(colors.inverse_surface)
                .flex()
                .items_center()
                .justify_center()
                .overflow_hidden()
                .child(match st.frame.clone() {
                    Some(frame) => img(frame)
                        .absolute()
                        .inset_0()
                        .size_full()
                        .max_w(gpui::relative(1.))
                        .max_h(gpui::relative(1.))
                        .object_fit(gpui::ObjectFit::Contain)
                        .into_any_element(),
                    None => div()
                        .text_xs()
                        .text_color(colors.inverse_text_muted)
                        .child(if st.rendering {
                            "正在渲染骨架……"
                        } else {
                            "暂无可显示的离屏骨骼帧"
                        })
                        .into_any_element(),
                }),
        )
        .child(
            div()
                .text_xs()
                .truncate()
                .text_color(colors.text_muted)
                .child(info_line),
        );
    let split = SplitPane::horizontal("workbench-spine", bones, preview)
        .first_size(px(f32::from(
            Session::config(cx).split_layout.spine_bones_width,
        )))
        .reset_size(px(f32::from(SplitLayout::default().spine_bones_width)))
        .minimums(px(f32::from(SplitLayout::BONES_MIN)), px(300.0))
        .on_resize(cx.listener(|_, &width, _, cx| {
            cx.emit(super::WorkbenchEvent::Layout(LayoutChange::SpineBones(
                f32::from(width).round() as u16,
            )));
        }));
    root.child(div().flex_1().min_h_0().child(split))
}

#[cfg(test)]
#[path = "../../tests/features/workbench/spine.rs"]
mod tests;
