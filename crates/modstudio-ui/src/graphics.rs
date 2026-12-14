//! 纯 GPUI `canvas` 与 `PathBuilder` 高保真矢量纹理与动画组件。
//!
//! 精确复刻原版所有非矩形几何图形与动态视觉效果：
//! - 品牌条朱红斜杠（`skew(-28deg)`）与黑白条形码（`80×20`）
//! - 启动游戏按钮 40 秒循环横向滚动城市天际线剪影与斜拉大桥
//! - 模组分组斜切墨黑梯形标签
//! - 角色侧边栏 6 秒 4 色呼吸发光边框、流光底纹与 620ms 点击波纹

use gpui_kit::component::StyledExt as _;
use gpui_kit::{
    Bounds, Hsla, IntoElement, ParentElement as _, PathBuilder, Pixels, Styled as _, canvas, div,
    fill, point, px, size,
};

use crate::theme;

/// 角色点击扩散涟漪参数。
#[derive(Debug, Clone, Copy)]
pub struct CharacterWave {
    /// 点击点相对角色行左上角的局部坐标（像素）。
    pub local_x: f32,
    pub local_y: f32,
    /// 动画进度 `0.0..=1.0`（对应原版 `620ms ease-out`）。
    pub progress: f32,
}

/// 品牌条朱红斜杠：`6×21px`，严格等价于原版 `transform: skew(-28deg)`。
pub fn brand_slash() -> impl IntoElement + use<> {
    let color = theme::vermilion();
    // tan(28deg) ≈ 0.53171，高度 21px 时水平偏移约 11.17px，总占位宽约 18px。
    canvas(
        |_, _, _| (),
        move |bounds: Bounds<Pixels>, _, window, _| {
            let ox = f32::from(bounds.origin.x);
            let oy = f32::from(bounds.origin.y);
            let h = 21.0_f32;
            let bar_w = 6.0_f32;
            let shift = 11.0_f32;
            let mut pb = PathBuilder::fill();
            pb.add_polygon(
                &[
                    point(px(ox + shift), px(oy)),
                    point(px(ox + shift + bar_w), px(oy)),
                    point(px(ox + bar_w), px(oy + h)),
                    point(px(ox), px(oy + h)),
                ],
                true,
            );
            if let Ok(path) = pb.build() {
                window.paint_path(path, color);
            }
        },
    )
    .w(px(17.0))
    .h(px(21.0))
    .mx(px(2.0))
    .flex_shrink_0()
}

/// 品牌条 80×20 精准条形码（完全对齐原版 `repeating-linear-gradient(90deg, var(--paper) 0 1px, transparent 1px 3px, var(--paper) 3px 5px, transparent 5px 8px)`，`opacity: 0.65`）。
pub fn brand_barcode() -> impl IntoElement + use<> {
    let color = theme::rgb_with_alpha(0xf3efe6, 0.65);
    canvas(
        |_, _, _| (),
        move |bounds: Bounds<Pixels>, _, window, _| {
            let ox = f32::from(bounds.origin.x);
            let oy = f32::from(bounds.origin.y);
            let h = f32::from(bounds.size.height);
            let total_w = f32::from(bounds.size.width);
            let mut x = 0.0_f32;
            while x < total_w {
                // 0..1px 细竖线
                window.paint_quad(fill(
                    Bounds::new(point(px(ox + x), px(oy)), size(px(1.0), px(h))),
                    color,
                ));
                // 3..5px 粗竖线
                if x + 3.0 < total_w {
                    let w = (total_w - (x + 3.0)).min(2.0);
                    window.paint_quad(fill(
                        Bounds::new(point(px(ox + x + 3.0), px(oy)), size(px(w), px(h))),
                        color,
                    ));
                }
                x += 8.0;
            }
        },
    )
    .w(px(80.0))
    .h(px(20.0))
    .ml(px(12.0))
    .flex_shrink_0()
}

/// 模组分组斜切墨黑梯形标签（精确 `polygon(0 0, 100% 0, calc(100% - 9px) 100%, 0 100%)` ＋ 底部通栏 1px 黑线）。
pub fn trapezoid_group_heading(label: String) -> impl IntoElement + use<> {
    let ink = theme::ink();
    let paper = theme::paper();

    div()
        .flex()
        .items_end()
        .w_full()
        .border_b_1()
        .border_color(ink)
        .mb(px(8.0))
        .child(
            div()
                .relative()
                .min_w(px(60.0))
                .px(px(10.0))
                .pr(px(20.0))
                .py(px(3.0))
                .child(
                    canvas(
                        |_, _, _| (),
                        move |bounds: Bounds<Pixels>, _, window, _| {
                            let x0 = f32::from(bounds.origin.x);
                            let y0 = f32::from(bounds.origin.y);
                            let w = f32::from(bounds.size.width);
                            let h = f32::from(bounds.size.height);
                            let cut = 9.0_f32.min(w * 0.4);
                            let mut pb = PathBuilder::fill();
                            pb.add_polygon(
                                &[
                                    point(px(x0), px(y0)),
                                    point(px(x0 + w), px(y0)),
                                    point(px(x0 + w - cut), px(y0 + h)),
                                    point(px(x0), px(y0 + h)),
                                ],
                                true,
                            );
                            if let Ok(path) = pb.build() {
                                window.paint_path(path, ink);
                            }
                        },
                    )
                    .absolute()
                    .inset_0(),
                )
                .child(
                    div()
                        .relative()
                        .text_size(px(18.0))
                        .font_extrabold()
                        .text_color(paper)
                        .line_height(px(24.0))
                        .child(label),
                ),
        )
}

/// 启动游戏按钮内部 40 秒横向无限卷动的原版城市天际线建筑群＋斜拉大桥剪影。
///
/// 坐标 1:1 取自原版 `app-header.tsx` 内联 `<svg viewBox="0 0 1440 100">`（单段周期 720 单位）。
pub fn launch_city_canvas(scroll_phase: f32) -> impl IntoElement + use<> {
    let color = theme::rgb_with_alpha(0x8b8376, 0.28);
    let phase = scroll_phase.rem_euclid(1.0);

    canvas(
        |_, _, _| (),
        move |bounds: Bounds<Pixels>, _, window, _| {
            // 原版 preserveAspectRatio="xMinYMax meet"：按高度 100 缩放到按钮高度（约 38px）
            let ox = f32::from(bounds.origin.x);
            let oy = f32::from(bounds.origin.y);
            let bh = f32::from(bounds.size.height).max(1.0);
            let scale = bh / 100.0;
            let period_px = 720.0 * scale;
            let shift_x = -phase * period_px;

            // 原版 720×100 城市建筑剪影矩形表 (x, y, w, h)
            const BUILDINGS: &[(f32, f32, f32, f32)] = &[
                (0.0, 95.0, 720.0, 5.0),
                (6.0, 78.0, 24.0, 17.0),
                (36.0, 64.0, 23.0, 31.0),
                (64.0, 82.0, 18.0, 13.0),
                (88.0, 46.0, 27.0, 49.0),
                (95.0, 28.0, 13.0, 20.0),
                (99.0, 12.0, 5.0, 20.0),
                (123.0, 73.0, 24.0, 22.0),
                (154.0, 57.0, 24.0, 38.0),
                (161.0, 39.0, 10.0, 19.0),
                (183.0, 80.0, 16.0, 15.0),
                (206.0, 28.0, 8.0, 67.0),
                (203.0, 44.0, 14.0, 4.0),
                (207.0, 14.0, 6.0, 18.0),
                (209.0, 2.0, 2.0, 14.0),
                (227.0, 62.0, 29.0, 33.0),
                (264.0, 74.0, 18.0, 21.0),
                // 悬索大桥桥面与双主塔
                (288.0, 75.0, 70.0, 4.0),
                (300.0, 35.0, 4.0, 60.0),
                (340.0, 35.0, 4.0, 60.0),
                // 大桥右侧楼群
                (365.0, 81.0, 25.0, 14.0),
                (397.0, 60.0, 22.0, 35.0),
                (403.0, 46.0, 10.0, 14.0),
                (427.0, 72.0, 18.0, 23.0),
                (453.0, 35.0, 30.0, 60.0),
                (459.0, 26.0, 18.0, 9.0),
                (467.0, 12.0, 3.0, 14.0),
                (491.0, 77.0, 23.0, 18.0),
                (522.0, 55.0, 26.0, 40.0),
                (529.0, 43.0, 12.0, 12.0),
                (556.0, 69.0, 20.0, 26.0),
                (584.0, 47.0, 29.0, 48.0),
                (590.0, 37.0, 17.0, 10.0),
                (620.0, 78.0, 20.0, 17.0),
                (650.0, 57.0, 24.0, 38.0),
                (657.0, 41.0, 10.0, 16.0),
                (683.0, 73.0, 25.0, 22.0),
            ];

            // 绘制两份连续周期实现无缝循环卷动
            for tile in 0..2 {
                let base_x = ox + shift_x + tile as f32 * period_px;
                if base_x > ox + f32::from(bounds.size.width) + 2.0 {
                    continue;
                }
                for &(rx, ry, rw, rh) in BUILDINGS {
                    window.paint_quad(fill(
                        Bounds::new(
                            point(px(base_x + rx * scale), px(oy + ry * scale)),
                            size(px((rw * scale).max(0.8)), px((rh * scale).max(0.8))),
                        ),
                        color,
                    ));
                }
                // 悬索大桥主缆二次贝塞尔弧线与 6 根竖拉索
                let mut stroke = PathBuilder::stroke(px((2.0 * scale).max(0.9)));
                stroke.move_to(point(px(base_x + 288.0 * scale), px(oy + 75.0 * scale)));
                stroke.curve_to(
                    point(px(base_x + 302.0 * scale), px(oy + 37.0 * scale)),
                    point(px(base_x + 296.0 * scale), px(oy + 66.0 * scale)),
                );
                stroke.curve_to(
                    point(px(base_x + 342.0 * scale), px(oy + 37.0 * scale)),
                    point(px(base_x + 322.0 * scale), px(oy + 83.0 * scale)),
                );
                stroke.curve_to(
                    point(px(base_x + 358.0 * scale), px(oy + 75.0 * scale)),
                    point(px(base_x + 348.0 * scale), px(oy + 66.0 * scale)),
                );
                for &(sx, sy, sh) in &[
                    (294.0_f32, 65.0_f32, 10.0_f32),
                    (310.0, 52.0, 23.0),
                    (318.0, 59.0, 16.0),
                    (326.0, 59.0, 16.0),
                    (334.0, 52.0, 23.0),
                    (352.0, 67.0, 8.0),
                ] {
                    stroke.move_to(point(px(base_x + sx * scale), px(oy + sy * scale)));
                    stroke.line_to(point(px(base_x + sx * scale), px(oy + (sy + sh) * scale)));
                }
                if let Ok(path) = stroke.build() {
                    window.paint_path(path, color);
                }
            }
        },
    )
    .absolute()
    .inset_0()
}

/// 角色侧边栏选中行专属特效：
/// 1. 1px 内缩、9px 圆角、2px 宽的 6 秒 4 色平滑呼吸发光边框；
/// 2. 12% 不透明度主色调微光底纹（还原 `.character-edge-gpu`）；
/// 3. 点击触发的 620ms 扩散消隐圆环波纹（还原 `.character-wave`）。
pub fn character_selection_overlay(
    palette: [u32; 4],
    color_phase: f32,
    wave: Option<CharacterWave>,
) -> impl IntoElement + use<> {
    let border_color = theme::sample_character_color(palette, color_phase, 1.0);
    let glow_tint = theme::rgb_with_alpha(palette[0], 0.12);
    let wave_hex = palette[0];

    div()
        .absolute()
        .inset(px(1.0))
        .rounded(px(9.0))
        .border_2()
        .border_color(border_color)
        .bg(glow_tint)
        .overflow_hidden()
        .child(
            canvas(
                |_, _, _| (),
                move |bounds: Bounds<Pixels>, _, window, _| {
                    let Some(w) = wave else {
                        return;
                    };
                    let t = w.progress.clamp(0.0, 1.0);
                    let eased = 1.0 - (1.0 - t).powi(3);
                    let radius = 1.2 + eased * 240.0;
                    let alpha = (1.0 - eased).clamp(0.0, 1.0);
                    if alpha <= 0.01 {
                        return;
                    }
                    let cx = f32::from(bounds.origin.x) + w.local_x;
                    let cy = f32::from(bounds.origin.y) + w.local_y;

                    // 扩散外圈描边 + 柔光半透明填充圈
                    let ring_color = theme::rgb_with_alpha(wave_hex, alpha * 0.9);
                    let fill_color = theme::rgb_with_alpha(wave_hex, alpha * 0.22);
                    if let Ok(path) = build_circle_path(cx, cy, radius, true) {
                        window.paint_path(path, fill_color);
                    }
                    if let Ok(path) = build_circle_path(cx, cy, radius, false) {
                        window.paint_path(path, ring_color);
                    }
                },
            )
            .absolute()
            .inset_0(),
        )
}

fn build_circle_path(
    cx: f32,
    cy: f32,
    radius: f32,
    filled: bool,
) -> anyhow::Result<gpui_kit::Path> {
    const SEGMENTS: usize = 36;
    let mut pts = Vec::with_capacity(SEGMENTS);
    for i in 0..SEGMENTS {
        let angle = (i as f32 / SEGMENTS as f32) * std::f32::consts::TAU;
        pts.push(point(
            px(cx + radius * angle.cos()),
            px(cy + radius * angle.sin()),
        ));
    }
    let mut pb = if filled {
        PathBuilder::fill()
    } else {
        PathBuilder::stroke(px(1.5))
    };
    pb.add_polygon(&pts, true);
    pb.build()
}

/// 顶栏底缘悬浮朱红操作进度条（对齐 `.operation-progress` ＋ 1.4s 扫光动画）。
pub fn operation_progress_bar(
    message: String,
    percent: Option<u8>,
    sweep_phase: f32,
) -> impl IntoElement + use<> {
    let vermilion = theme::vermilion();
    let cream = theme::cream();
    let ink = theme::ink();
    let track_bg = theme::rgb_with_alpha(0xfffcf6, 0.26);

    div()
        .relative()
        .w_full()
        .px(px(20.0))
        .py(px(8.0))
        .bg(vermilion)
        .text_color(cream)
        .border_b_2()
        .border_color(ink)
        .flex()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(12.0))
                .child(message),
        )
        .child(
            div()
                .text_size(px(12.0))
                .child(percent.map(|p| format!("{p}%")).unwrap_or_default()),
        )
        .child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom_0()
                .h(px(3.0))
                .bg(track_bg)
                .overflow_hidden()
                .child(
                    canvas(
                        |_, _, _| (),
                        move |bounds: Bounds<Pixels>, _, window, _| {
                            let ox = f32::from(bounds.origin.x);
                            let oy = f32::from(bounds.origin.y);
                            let w = f32::from(bounds.size.width).max(1.0);
                            let h = f32::from(bounds.size.height);
                            let (bar_x, bar_w) = if let Some(p) = percent {
                                (ox, w * (p.min(100) as f32 / 100.0))
                            } else {
                                let seg_w = w * 0.28;
                                let t = sweep_phase.rem_euclid(1.0);
                                let eased = 0.5 - 0.5 * (t * std::f32::consts::PI).cos();
                                let x = ox - seg_w + eased * (w + seg_w);
                                (x.max(ox), seg_w.min((ox + w - x.max(ox)).max(0.0)))
                            };
                            if bar_w > 0.5 {
                                window.paint_quad(fill(
                                    Bounds::new(point(px(bar_x), px(oy)), size(px(bar_w), px(h))),
                                    cream,
                                ));
                            }
                        },
                    )
                    .size_full(),
                ),
        )
}

/// 右下角原版 Toast 浮动通知卡片（`.toast-surface`：`w(360px)`、`#fffcf6` 底、`1px solid #20201e` 框、`8px` 圆角、左侧朱红状态图标）。
pub fn toast_card_view(
    success: bool,
    message: String,
    icon_path: &'static str,
    accent: Hsla,
) -> impl IntoElement + use<> {
    let border = if success {
        theme::ink()
    } else {
        theme::vermilion()
    };
    div()
        .w(px(360.0))
        .p(px(16.0))
        .rounded(px(8.0))
        .bg(theme::cream())
        .text_color(theme::ink())
        .border_1()
        .border_color(border)
        .flex()
        .items_center()
        .gap(px(12.0))
        .child(crate::assets::svg_icon(icon_path, 20.0, accent))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(13.0))
                .font_medium()
                .child(message),
        )
}
