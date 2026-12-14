//! 工作台 Spine 2D 编辑器：游戏内提取、UE 二进制解析、IceBone 骨骼姿态检查器与 wgpu 2D 实时离屏画布。

use std::fs;
use std::sync::Arc;
use std::time::Instant;

use gpui_kit::component::Sizable as _;
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, RenderImage, StatefulInteractiveElement as _, Styled as _, Window, div,
    img, px,
};
use image::{Frame, RgbaImage};
use modstudio_render::{SpineOffscreenRenderer, SpineVertex};
use modstudio_workbench::spine_native::{
    SolvedBone, SpineFile, SpineJsonDocument, load_game_spine, save_spine_files,
    solve_spine_json_pose, unpack_native_skeleton,
};
use smallvec::smallvec;

use crate::assets::{spinning_loader_icon, svg_icon};
use crate::{ModStudioApp, theme};

const DEFAULT_SAMPLE_SPINE_JSON: &str = r#"{
  "skeleton": { "spine": "4.2", "width": 260, "height": 340 },
  "bones": [
    { "name": "root", "x": 0, "y": -110, "length": 45, "rotation": 90 },
    { "name": "pelvis", "parent": "root", "x": 45, "y": 0, "length": 55, "rotation": 0 },
    { "name": "chest", "parent": "pelvis", "x": 55, "y": 0, "length": 60, "rotation": 0 },
    { "name": "head", "parent": "chest", "x": 60, "y": 0, "length": 42, "rotation": 4 },
    { "name": "arm_L", "parent": "chest", "x": 42, "y": -18, "length": 58, "rotation": -115 },
    { "name": "arm_R", "parent": "chest", "x": 42, "y": 18, "length": 58, "rotation": 115 },
    { "name": "leg_L", "parent": "pelvis", "x": 8, "y": -14, "length": 68, "rotation": -165 },
    { "name": "leg_R", "parent": "pelvis", "x": 8, "y": 14, "length": 68, "rotation": 165 }
  ],
  "animations": { "idle": {} }
}"#;

pub struct SpineEditorState {
    pub skeleton_query_input: Entity<InputState>,
    pub document: SpineJsonDocument,
    pub solved_bones: Vec<SolvedBone>,
    pub loaded_files: Vec<SpineFile>,
    pub has_loaded_skeleton: bool,
    pub anim_phase: f32,
    pub zoom: f32,
    pub renderer: Option<SpineOffscreenRenderer>,
    pub adapter_name: String,
    pub last_render_ms: f64,
    pub frame: Option<Arc<RenderImage>>,
    pub notice: Option<String>,
    pub busy: bool,
}

impl SpineEditorState {
    pub fn new(window: &mut Window, cx: &mut Context<ModStudioApp>) -> Self {
        let skeleton_query_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder("SP_YEMJX_Data");
            s.set_value("SP_YEMJX_Data".to_string(), window, cx);
            s
        });
        let document: SpineJsonDocument =
            serde_json::from_str(DEFAULT_SAMPLE_SPINE_JSON).expect("解析默认示例骨架失败");
        let solved_bones = solve_spine_json_pose(&document, 0.0);

        let mut state = Self {
            skeleton_query_input,
            document,
            solved_bones,
            loaded_files: Vec::new(),
            has_loaded_skeleton: false,
            anim_phase: 0.0,
            zoom: 1.0,
            renderer: None,
            adapter_name: String::new(),
            last_render_ms: 0.0,
            frame: None,
            notice: None,
            busy: false,
        };
        state.rerender_wgpu();
        state
    }

    pub fn rerender_wgpu(&mut self) {
        self.solved_bones = solve_spine_json_pose(&self.document, self.anim_phase);
        let vertices = build_bone_vertices(&self.solved_bones, self.zoom);
        if self.renderer.is_none() {
            match SpineOffscreenRenderer::new() {
                Ok(renderer) => {
                    self.adapter_name = renderer.adapter_name().to_string();
                    self.renderer = Some(renderer);
                }
                Err(error) => {
                    self.adapter_name = "不可用".to_string();
                    self.notice = Some(format!("初始化 wgpu 离屏渲染器失败：{error:#}"));
                    return;
                }
            }
        }
        if let Some(renderer) = &self.renderer {
            let started = Instant::now();
            match renderer.render_triangles(680, 420, &vertices) {
                Ok(offscreen) => {
                    self.last_render_ms = started.elapsed().as_secs_f64() * 1000.0;
                    self.frame = RgbaImage::from_raw(
                        offscreen.width,
                        offscreen.height,
                        offscreen.bgra_pixels,
                    )
                    .map(|buf| Arc::new(RenderImage::new(smallvec![Frame::new(buf)])));
                }
                Err(error) => {
                    self.notice = Some(format!("wgpu 渲染骨骼帧失败：{error:#}"));
                }
            }
        }
    }
}

/// 将 `IceBone` 求解出的骨骼节点转换为 NDC 三角形菱形骨棒顶点数组供 `wgpu` 绘制。
fn build_bone_vertices(bones: &[SolvedBone], zoom: f32) -> Vec<SpineVertex> {
    let mut verts = Vec::with_capacity(bones.len() * 6);
    let scale_x = zoom / 240.0;
    let scale_y = zoom / 160.0;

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
            [0.808, 0.243, 0.208, 1.0]
        } else {
            [0.953, 0.937, 0.902, 0.95]
        };
        let tip_color = [0.808, 0.243, 0.208, 1.0];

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

impl ModStudioApp {
    pub(crate) fn wb_spine_load_from_game(&mut self, cx: &mut Context<Self>) {
        if self.workbench.spine.busy {
            return;
        }
        let name = self
            .workbench
            .spine
            .skeleton_query_input
            .read(cx)
            .value()
            .trim()
            .to_string();
        if name.is_empty() {
            self.workbench.spine.notice =
                Some("请先输入游戏骨架资源名，例如 SP_YEMJX_Data。".to_string());
            cx.notify();
            return;
        }
        self.workbench.spine.busy = true;
        self.workbench.spine.notice = Some(format!("正在从游戏容器中提取骨架「{name}」……"));
        cx.notify();

        let cfg = self.config.clone();
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let res = runtime
                .spawn_blocking(move || load_game_spine(&cfg, &name))
                .await;
            let _ = this.update(cx, |view, cx| {
                view.workbench.spine.busy = false;
                match res {
                    Ok(Ok(files)) => {
                        let count = files.len();
                        view.workbench.spine.loaded_files = files;
                        view.workbench.spine.notice = Some(format!(
                            "已从游戏提取完整 Spine 资产（共 {count} 个文件）。"
                        ));
                    }
                    Ok(Err(error)) => {
                        view.workbench.spine.notice = Some(format!("提取失败：{error:#}"));
                    }
                    Err(error) => {
                        view.workbench.spine.notice = Some(format!("提取任务异常：{error}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn wb_spine_import_local(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dialog = rfd::AsyncFileDialog::new()
            .set_parent(window)
            .set_title("选择 Spine JSON 或 UE 原生 .uasset／.uexp 文件")
            .add_filter("Spine 资产", &["json", "uasset", "uexp", "skel", "atlas"]);
        self.run_file_dialog(window, cx, dialog.pick_files(), |this, handles, _, cx| {
            let mut loaded = Vec::new();
            for handle in &handles {
                let path = handle.path();
                if let Ok(bytes) = fs::read(path) {
                    let name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default();
                    if name.to_ascii_lowercase().ends_with(".json")
                        && let Ok(doc) = serde_json::from_slice::<SpineJsonDocument>(&bytes)
                    {
                        this.workbench.spine.document = doc;
                        this.workbench.spine.has_loaded_skeleton = true;
                        this.workbench.spine.anim_phase = 0.0;
                        this.workbench.spine.rerender_wgpu();
                        this.workbench.spine.notice = Some(format!(
                            "已载入 Spine JSON 骨架「{name}」（{} 根骨骼）。",
                            this.workbench.spine.solved_bones.len()
                        ));
                    }
                    loaded.push(SpineFile { name, bytes });
                }
            }

            // 若同时导入了 .uasset 与 .uexp，校验 UE 5.6 原生 Spine 二进制布局。
            let uasset = loaded
                .iter()
                .find(|f| f.name.to_ascii_lowercase().ends_with(".uasset"));
            let uexp = loaded
                .iter()
                .find(|f| f.name.to_ascii_lowercase().ends_with(".uexp"));
            if let (Some(h), Some(b)) = (uasset, uexp) {
                match unpack_native_skeleton(h, b) {
                    Ok(native) => {
                        this.workbench.spine.notice = Some(format!(
                            "已解析 UE 5.6 原生骨架：内部 .skel 二进制 {} 字节。",
                            native.skeleton_bytes.len()
                        ));
                    }
                    Err(error) => {
                        this.workbench.spine.notice = Some(format!("原生资产校验提示：{error:#}"));
                    }
                }
            }
            if !loaded.is_empty() {
                this.workbench.spine.has_loaded_skeleton = true;
            }
            this.workbench.spine.loaded_files = loaded;
            cx.notify();
        });
    }

    pub(crate) fn wb_spine_export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.workbench.spine.loaded_files.is_empty() {
            self.workbench.spine.notice = Some("当前没有可导出的已载入 Spine 文件。".to_string());
            cx.notify();
            return;
        }
        let dialog = rfd::AsyncFileDialog::new()
            .set_parent(window)
            .set_title("选择 Spine 导出保存目录");
        self.run_file_dialog(window, cx, dialog.pick_folder(), |this, handle, _, cx| {
            let parent = handle.path();
            let to_save: Vec<SpineFile> = this
                .workbench
                .spine
                .loaded_files
                .iter()
                .take(2)
                .cloned()
                .collect();
            match save_spine_files(&to_save, parent) {
                Ok(out_dir) => {
                    this.workbench.spine.notice = Some(format!("已导出至：{}", out_dir.display()));
                }
                Err(error) => {
                    this.workbench.spine.notice = Some(format!("导出失败：{error:#}"));
                }
            }
            cx.notify();
        });
    }
}

/// 工作台标题栏右侧内嵌的 Spine 编辑器工具栏（严格对齐原版 `step_20_shot_1.png`）。
pub fn render_spine_toolbar(
    app: &ModStudioApp,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<> {
    let st = &app.workbench.spine;
    let busy = st.busy;

    let query_box = div()
        .w(px(195.0))
        .h(px(36.0))
        .px(px(10.0))
        .rounded(px(6.0))
        .bg(theme::cream())
        .border_1()
        .border_color(theme::border_control())
        .flex()
        .items_center()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(Input::new(&st.skeleton_query_input).appearance(false)),
        );

    let reduced = app.reduced_motion;
    let ext_s = app.interaction_sample("wb-spine-extract");
    let extract_btn = div()
        .id("wb-spine-extract")
        .relative()
        .h(px(36.0))
        .px(px(16.0))
        .cursor_pointer()
        .on_hover(ModStudioApp::bind_hover(cx, "wb-spine-extract"))
        .on_mouse_down(
            MouseButton::Left,
            ModStudioApp::bind_press_down(cx, "wb-spine-extract"),
        )
        .on_mouse_up(
            MouseButton::Left,
            ModStudioApp::bind_press_up(cx, "wb-spine-extract"),
        )
        .on_click(cx.listener(|this, _, _, cx| {
            this.workbench.spine.has_loaded_skeleton = true;
            this.wb_spine_load_from_game(cx);
        }))
        .flex()
        .items_center()
        .child(
            div()
                .absolute()
                .inset(px(ext_s.press_inset(reduced)))
                .rounded(px(6.0))
                .bg(theme::lerp_hsla(
                    theme::vermilion(),
                    theme::vermilion_hover(),
                    ext_s.hover_fast,
                ))
                .border_1()
                .border_color(theme::vermilion()),
        )
        .child(
            div()
                .relative()
                .flex()
                .items_center()
                .gap(px(6.0))
                .text_size(px(14.0))
                .font_semibold()
                .text_color(theme::cream())
                .when(busy, |el| {
                    el.child(spinning_loader_icon(14.0, theme::cream(), !reduced))
                })
                .child(if busy {
                    "载入中……"
                } else {
                    "从游戏载入"
                }),
        );

    let imp_s = app.interaction_sample("wb-spine-import");
    let import_btn = div()
        .id("wb-spine-import")
        .relative()
        .h(px(36.0))
        .px(px(14.0))
        .cursor_pointer()
        .on_hover(ModStudioApp::bind_hover(cx, "wb-spine-import"))
        .on_mouse_down(
            MouseButton::Left,
            ModStudioApp::bind_press_down(cx, "wb-spine-import"),
        )
        .on_mouse_up(
            MouseButton::Left,
            ModStudioApp::bind_press_up(cx, "wb-spine-import"),
        )
        .on_click(cx.listener(|this, _, window, cx| this.wb_spine_import_local(window, cx)))
        .flex()
        .items_center()
        .child(
            div()
                .absolute()
                .inset(px(imp_s.press_inset(reduced)))
                .rounded(px(6.0))
                .bg(theme::lerp_hsla(
                    theme::cream(),
                    theme::sand_pill(),
                    imp_s.hover_fast,
                ))
                .border_1()
                .border_color(theme::border_control()),
        )
        .child(
            div()
                .relative()
                .flex()
                .items_center()
                .gap(px(7.0))
                .text_size(px(14.0))
                .font_semibold()
                .text_color(theme::ink())
                .child(svg_icon("icons/folder-open.svg", 15.0, theme::ink()))
                .child("打开本地骨架"),
        );

    div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(query_box)
        .child(extract_btn)
        .child(import_btn)
}

pub fn render_spine_editor_view(
    app: &ModStudioApp,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<> {
    let st = &app.workbench.spine;
    let mut root = div().flex().flex_col().size_full().gap(px(12.0));

    if let Some(notice) = st.notice.clone() {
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

    if !st.has_loaded_skeleton {
        return root.child(
            div()
                .w_full()
                .h(px(280.0))
                .rounded(px(8.0))
                .bg(theme::cream())
                .border_1()
                .border_color(theme::rule())
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(12.0))
                .p(px(24.0))
                .child(svg_icon("icons/layers.svg", 32.0, theme::muted_ink()))
                .child(
                    div()
                        .text_size(px(18.0))
                        .font_bold()
                        .text_color(theme::ink())
                        .child("尚未载入骨架"),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(theme::muted_ink())
                        .child("从游戏载入，或打开 Spine 4.2 的 JSON、SKEL、配对的 .uasset 与 .uexp。可同时选择图集和 PNG。"),
                ),
        );
    }

    let export_btn = Button::new("wb-spine-export")
        .secondary()
        .xsmall()
        .label("导出骨架文件")
        .on_click(cx.listener(|this, _, window, cx| this.wb_spine_export(window, cx)));
    let step_btn = Button::new("wb-spine-step")
        .secondary()
        .xsmall()
        .label("步进姿态")
        .on_click(cx.listener(|this, _, _, cx| {
            this.workbench.spine.anim_phase = (this.workbench.spine.anim_phase + 0.125) % 1.0;
            this.workbench.spine.rerender_wgpu();
            cx.notify();
        }));
    let zoom_out = Button::new("wb-spine-zout")
        .secondary()
        .xsmall()
        .label("缩小")
        .on_click(cx.listener(|this, _, _, cx| {
            this.workbench.spine.zoom = (this.workbench.spine.zoom - 0.25).max(0.5);
            this.workbench.spine.rerender_wgpu();
            cx.notify();
        }));
    let zoom_in = Button::new("wb-spine-zin")
        .secondary()
        .xsmall()
        .label("放大")
        .on_click(cx.listener(|this, _, _, cx| {
            this.workbench.spine.zoom = (this.workbench.spine.zoom + 0.25).min(2.5);
            this.workbench.spine.rerender_wgpu();
            cx.notify();
        }));

    let mut bone_list = div()
        .id("wb-spine-bones-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap_1();

    for bone in &st.solved_bones {
        bone_list = bone_list.child(
            div()
                .px_2()
                .py_1()
                .rounded(px(4.0))
                .bg(theme::paper())
                .border_1()
                .border_color(theme::rule())
                .flex()
                .items_center()
                .justify_between()
                .text_xs()
                .child(div().font_semibold().truncate().child(bone.name.clone()))
                .child(div().text_color(theme::muted_ink()).child(format!(
                    "({:.0}, {:.0}) {:.0}°",
                    bone.world_x, bone.world_y, bone.world_rotation
                ))),
        );
    }

    let info_line = format!(
        "wgpu 适配器：{} ｜ 骨骼 {} 根 ｜ 缩放 {:.2}× ｜ 单帧回读 {:.2} ms",
        st.adapter_name,
        st.solved_bones.len(),
        st.zoom,
        st.last_render_ms
    );

    root.child(
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .gap(px(16.0))
            .child(
                div()
                    .w(px(280.0))
                    .h_full()
                    .flex_shrink_0()
                    .p_3()
                    .rounded(px(8.0))
                    .bg(theme::cream())
                    .border_1()
                    .border_color(theme::rule())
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
                                    .font_semibold()
                                    .child("骨骼世界姿态（IceBone）"),
                            )
                            .child(export_btn),
                    )
                    .child(bone_list),
            )
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .p_3()
                    .rounded(px(8.0))
                    .bg(theme::cream())
                    .border_1()
                    .border_color(theme::rule())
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
                                    .text_color(theme::muted_ink())
                                    .child(info_line),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .child(step_btn)
                                    .child(zoom_out)
                                    .child(zoom_in),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .rounded(px(8.0))
                            .bg(theme::surface_ink())
                            .flex()
                            .items_center()
                            .justify_center()
                            .overflow_hidden()
                            .child(match st.frame.clone() {
                                Some(frame) => {
                                    img(frame).w(px(680.0)).h(px(420.0)).into_any_element()
                                }
                                None => div()
                                    .text_xs()
                                    .text_color(theme::ink_muted())
                                    .child("暂无可显示的离屏骨骼帧")
                                    .into_any_element(),
                            }),
                    ),
            ),
    )
}
