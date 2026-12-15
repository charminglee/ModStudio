//! 纯 GPUI `canvas` 与 `PathBuilder` 高保真矢量纹理与动画组件。
//!
//! 精确复刻原版所有非矩形几何图形与动态视觉效果：
//! - 品牌条朱红斜杠（`skew(-28deg)`）与黑白条形码（`80×20`）
//! - 启动游戏按钮 40 秒循环横向滚动城市天际线剪影与斜拉大桥
//! - 模组分组斜切墨黑梯形标签
//! - 角色侧边栏 6 秒 4 色呼吸发光边框、流光底纹与 620ms 点击波纹

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::component::StyledExt as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Bounds, Hsla, InteractiveElement as _, IntoElement, ParentElement as _, PathBuilder, Pixels,
    Styled as _, TimedTransformation, Transformation, canvas, div, fill, point, px, size, svg,
};

use crate::assets::{spinning_loader_icon, svg_icon_transformed};
use crate::motion::clamp_opacity;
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

/// 启动游戏按钮内部 40 秒横向无限卷动的原版城市天际线剪影（基于 GPUI Scene 级 `TimedTransformation`，
/// 推进时不触发任何视图重绘或布局重算，并原生遵循 `App::reduce_motion`）。
pub fn launch_city_svg(animate: bool) -> impl IntoElement + use<> {
    let color = theme::rgb_with_alpha(0x8b8376, 0.28);
    // 按钮高度 38px，viewBox 1440×100：整幅宽 547.2px，单周期 720 单位对应 273.6px。
    let icon = svg()
        .path("custom/launch-city.svg")
        .w(px(547.2))
        .h(px(38.0))
        .flex_shrink_0()
        .text_color(color);
    let animated = if animate {
        icon.with_timed_transformation(
            TimedTransformation::new(Duration::from_secs(40))
                .from(Transformation::translate(point(px(0.0), px(0.0))))
                .to(Transformation::translate(point(px(-273.6), px(0.0)))),
        )
    } else {
        icon
    };

    div()
        .absolute()
        .inset_0()
        .overflow_hidden()
        .flex()
        .items_end()
        .child(animated)
}

// 布局和矩形绘制都会对齐到整像素，滑动中的高亮用路径保留小数位置。
pub(crate) fn paint_nav_highlight(
    window: &mut gpui_kit::Window,
    bounds: Bounds<Pixels>,
    (x, y, w, h): (f32, f32, f32, f32),
) {
    let left = bounds.left() + px(x);
    let top = bounds.top() + px(y);
    let right = left + px(w);
    let bottom = top + px(h);
    let r = px(6.0_f32.min(w * 0.5).min(h * 0.5));
    let rect = Bounds::from_corners(point(left, top), point(right, bottom));
    if rect == window.pixel_snap_bounds(rect) {
        window.paint_quad(fill(rect, theme::vermilion()).corner_radii(r));
        return;
    }
    let radii = point(r, r);
    let mut path = PathBuilder::fill();
    path.move_to(point(left + r, top));
    path.line_to(point(right - r, top));
    path.arc_to(radii, px(0.), false, true, point(right, top + r));
    path.line_to(point(right, bottom - r));
    path.arc_to(radii, px(0.), false, true, point(right - r, bottom));
    path.line_to(point(left + r, bottom));
    path.arc_to(radii, px(0.), false, true, point(left, bottom - r));
    path.line_to(point(left, top + r));
    path.arc_to(radii, px(0.), false, true, point(left + r, top));
    path.close();
    if let Ok(path) = path.build() {
        window.paint_path(path, theme::vermilion());
    }
}

pub(crate) fn switch_thumb(progress: f32, outlined: bool) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds: Bounds<Pixels>, _, window, _| {
            let x = f32::from(bounds.left()) + 10.0 + progress * 16.0;
            let y = f32::from(bounds.center().y);
            let white = gpui_kit::rgb(0xffffff);
            let border = theme::rgb_with_alpha(0x000000, 0.12);
            if progress == 0.0 || progress == 1.0 {
                let rect = Bounds::new(point(px(x - 8.0), px(y - 8.0)), size(px(16.), px(16.)));
                let thumb = fill(rect, white).corner_radii(px(8.0));
                window.paint_quad(if outlined {
                    thumb.border_widths(px(1.0)).border_color(border)
                } else {
                    thumb
                });
                return;
            }
            if let Ok(path) = build_circle_path(x, y, 8.0, None) {
                window.paint_path(path, white);
            }
            if outlined && let Ok(path) = build_circle_path(x, y, 7.5, Some(px(1.0))) {
                window.paint_path(path, border);
            }
        },
    )
    .absolute()
    .inset_0()
}

/// 角色侧边栏选中行专属特效：
/// 1. 1px 内缩、9px 圆角、2px 宽的 6 秒 4 色平滑呼吸发光边框；
/// 2. 12% 不透明度主色调微光底纹（还原 `.character-edge-gpu`，减少动态效果时隐藏）；
/// 3. 点击触发的 620ms 扩散消隐圆环波纹（还原 `.character-wave`，减少动态效果时隐藏）。
pub fn character_selection_overlay(
    palette: [u32; 4],
    color_phase: f32,
    wave: Option<CharacterWave>,
    reduced_motion: bool,
) -> impl IntoElement + use<> {
    let border_color =
        theme::sample_character_color(palette, if reduced_motion { 0.0 } else { color_phase }, 1.0);
    let glow_tint = if reduced_motion {
        gpui_kit::transparent_black()
    } else {
        theme::rgb_with_alpha(palette[0], 0.12)
    };
    let wave_hex = palette[0];
    let effective_wave = if reduced_motion { None } else { wave };

    div()
        .absolute()
        .inset(px(1.0))
        .rounded(px(9.0))
        .border_2()
        .border_color(border_color)
        .bg(glow_tint)
        .overflow_hidden()
        .when_some(effective_wave, |el, w| {
            el.child(
                canvas(
                    |_, _, _| (),
                    move |bounds: Bounds<Pixels>, _, window, _| {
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
                        if let Ok(path) = build_circle_path(cx, cy, radius, None) {
                            window.paint_path(path, fill_color);
                        }
                        if let Ok(path) = build_circle_path(cx, cy, radius, Some(px(1.5))) {
                            window.paint_path(path, ring_color);
                        }
                    },
                )
                .absolute()
                .inset_0(),
            )
        })
}

fn build_circle_path(
    cx: f32,
    cy: f32,
    radius: f32,
    stroke: Option<Pixels>,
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
    let mut pb = stroke.map_or_else(PathBuilder::fill, PathBuilder::stroke);
    pb.add_polygon(&pts, true);
    pb.build()
}

/// 顶栏底缘悬浮朱红操作进度条（对齐 `.operation-progress`：240ms 入场／160ms 退场、不定进度旋转图标＋1.4s 扫光）。
pub fn operation_progress_bar(
    message: String,
    percent: Option<u8>,
    smooth_percent: Option<f32>,
    sweep_phase: f32,
    presence_progress: f32,
    reduced_motion: bool,
) -> impl IntoElement + use<> {
    let vermilion = theme::vermilion();
    let cream = theme::cream();
    let ink = theme::ink();
    let track_bg = theme::rgb_with_alpha(0xfffcf6, 0.26);
    let opacity = clamp_opacity(presence_progress);
    let offset_y = if reduced_motion {
        0.0
    } else {
        (1.0 - presence_progress) * 8.0
    };
    let is_indeterminate = percent.is_none();

    div()
        .relative()
        .top(px(offset_y))
        .opacity(opacity)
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
        .when(is_indeterminate, |bar| {
            bar.child(spinning_loader_icon(15.0, cream, !reduced_motion))
        })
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
                            let (bar_x, bar_w) = if let Some(p) = smooth_percent {
                                (ox, w * (p.clamp(0.0, 100.0) / 100.0))
                            } else if let Some(p) = percent {
                                (ox, w * (p.min(100) as f32 / 100.0))
                            } else if reduced_motion {
                                (ox, w * 0.28)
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

/// 右下角原版 Toast 浮动通知卡片（`.toast-surface`：`360ms` 进出过渡＋图标 `280ms --motion-settle` 弹入缩放）。
pub fn toast_card_view(
    success: bool,
    message: String,
    icon_path: &'static str,
    accent: Hsla,
    presence_progress: f32,
    icon_progress: f32,
    reduced_motion: bool,
) -> impl IntoElement + use<> {
    let border = if success {
        theme::ink()
    } else {
        theme::vermilion()
    };
    let opacity = clamp_opacity(presence_progress);
    let offset_y = if reduced_motion {
        0.0
    } else {
        (1.0 - presence_progress) * 24.0
    };
    let icon_scale = if reduced_motion {
        1.0
    } else {
        (0.85 + 0.15 * icon_progress).clamp(0.82, 1.06)
    };
    let icon_alpha = if reduced_motion {
        1.0
    } else {
        clamp_opacity(icon_progress)
    };
    div()
        .relative()
        .top(px(offset_y))
        .opacity(opacity)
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
        .child(svg_icon_transformed(
            icon_path,
            20.0,
            accent,
            Transformation::scale(size(icon_scale, icon_scale)).with_alpha(icon_alpha),
        ))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(13.0))
                .font_medium()
                .child(message),
        )
}

/// 标题栏 6 键专用带进退场动画的悬浮提示气泡（1:1 对齐原版 `[role='tooltip']`：`140ms --motion-out` 弹入、`100ms ease-in` 退场）。
pub fn titlebar_tooltip_bubble(
    text: &'static str,
    right_offset_px: f32,
    progress: f32,
    exiting: bool,
    reduced_motion: bool,
) -> impl IntoElement + use<> {
    let alpha = clamp_opacity(progress);
    let shift_y = if reduced_motion {
        0.0
    } else if exiting {
        (1.0 - alpha) * -3.0
    } else {
        (1.0 - alpha) * -4.0
    };
    let pad_scale = if reduced_motion {
        0.0
    } else {
        (1.0 - alpha) * 2.0
    };

    div()
        .absolute()
        .top(px(39.0 + shift_y))
        .right(px(right_offset_px.max(6.0)))
        .opacity(alpha)
        .px(px((10.0 - pad_scale).max(6.0)))
        .py(px((5.0 - pad_scale * 0.4).max(3.0)))
        .rounded(px(6.0))
        .bg(theme::cream())
        .text_color(theme::ink())
        .border_1()
        .border_color(theme::border_control())
        .text_size(px(12.0))
        .whitespace_nowrap()
        .child(text)
}

/// 原版 `.menu-surface` 暖白黑框硬投影弹出菜单外壳（`200ms --motion-out` 缩放淡入 / `120ms ease-in` 退场）。
pub fn popup_menu_surface(
    min_width_px: f32,
    progress: f32,
    exiting: bool,
    reduced_motion: bool,
    content: impl IntoElement,
) -> impl IntoElement {
    let alpha = clamp_opacity(progress);
    let inset_scale = if reduced_motion {
        0.0
    } else if exiting {
        (1.0 - alpha) * 2.5
    } else {
        (1.0 - alpha) * 4.5
    };
    let shift_y = if reduced_motion {
        0.0
    } else if exiting {
        (1.0 - alpha) * -2.0
    } else {
        (1.0 - alpha) * -4.0
    };
    let shadow_color = theme::rgb_with_alpha(0x20201e, 0.135 * alpha);

    div()
        .occlude()
        .relative()
        .top(px(shift_y))
        .opacity(alpha)
        .min_w(px((min_width_px - inset_scale * 2.0).max(120.0)))
        .child(
            // 硬投影 `4px 5px 0 #20201e22`
            div()
                .absolute()
                .left(px(4.0))
                .top(px(5.0))
                .right(px(-4.0))
                .bottom(px(-5.0))
                .rounded(px(12.0))
                .bg(shadow_color),
        )
        .child(
            div()
                .relative()
                .w_full()
                .py(px(4.0))
                .rounded(px(12.0))
                .bg(theme::cream())
                .text_color(theme::ink())
                .border_1()
                .border_color(theme::ink())
                .flex()
                .flex_col()
                .child(content),
        )
}

/// 弹出菜单水平分割线（对齐 `.menu-separator`）。
pub fn popup_menu_separator() -> impl IntoElement + use<> {
    div()
        .my(px(4.0))
        .h(px(1.0))
        .w_full()
        .bg(theme::border_control())
}

/// 模组分组 `.mod-group-surface` 随滚动视口边缘动态收口裁剪的 8px 圆角棕色描边叠层
/// （1:1 复刻原版 `motion.css:55-80` + `index.css:1231-1243` 的视口贴边圆角边框效果）。
pub fn mod_group_viewport_border_overlay(
    viewport_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
) -> impl IntoElement + use<> {
    let border_color = theme::card_border();
    canvas(
        |_, _, _| (),
        move |bounds: Bounds<Pixels>, _, window, _| {
            let bx = f32::from(bounds.origin.x);
            let by = f32::from(bounds.origin.y);
            let bw = f32::from(bounds.size.width);
            let bh = f32::from(bounds.size.height);
            if bw <= 4.0 || bh <= 4.0 {
                return;
            }
            let (vis_top, vis_bottom) = if let Some(vp) = *viewport_bounds.borrow() {
                let vp_top = f32::from(vp.origin.y);
                let vp_bottom = vp_top + f32::from(vp.size.height);
                (by.max(vp_top), (by + bh).min(vp_bottom))
            } else {
                (by, by + bh)
            };
            let vis_h = vis_bottom - vis_top;
            if vis_h < 6.0 {
                return;
            }
            // 以 2px 描边居于 `[bx + 1, vis_top + 1, bw - 2, vis_h - 2]`，圆角半径 7px（对应外径 8px）
            let x0 = bx + 1.0;
            let y0 = vis_top + 1.0;
            let w = (bw - 2.0).max(2.0);
            let h = (vis_h - 2.0).max(2.0);
            let r = 7.0_f32.min(w * 0.5).min(h * 0.5);
            if let Ok(path) = build_rounded_rect_stroke_path(x0, y0, w, h, r, 2.0) {
                window.paint_path(path, border_color);
            }
        },
    )
    .absolute()
    .inset_0()
}

fn build_rounded_rect_stroke_path(
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    stroke_width: f32,
) -> anyhow::Result<gpui_kit::Path> {
    const ARC_STEPS: usize = 6;
    let mut pts = Vec::with_capacity((ARC_STEPS + 1) * 4);
    let corners = [
        (x + w - r, y + r, -std::f32::consts::FRAC_PI_2, 0.0_f32),
        (x + w - r, y + h - r, 0.0_f32, std::f32::consts::FRAC_PI_2),
        (
            x + r,
            y + h - r,
            std::f32::consts::FRAC_PI_2,
            std::f32::consts::PI,
        ),
        (
            x + r,
            y + r,
            std::f32::consts::PI,
            std::f32::consts::PI * 1.5,
        ),
    ];
    for (cx, cy, start, end) in corners {
        for i in 0..=ARC_STEPS {
            let t = i as f32 / ARC_STEPS as f32;
            let a = start + (end - start) * t;
            pts.push(point(px(cx + r * a.cos()), px(cy + r * a.sin())));
        }
    }
    let mut pb = PathBuilder::stroke(px(stroke_width));
    pb.add_polygon(&pts, true);
    pb.build()
}
