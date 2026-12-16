//! 纯 GPUI `canvas` 与 `PathBuilder` 高保真矢量纹理与动画组件。
//!
//! 精确复刻原版所有非矩形几何图形与动态视觉效果：
//! - 品牌条朱红斜杠（`skew(-28deg)`）与黑白条形码（`80×20`）
//! - 启动游戏按钮 40 秒循环横向滚动城市天际线剪影与斜拉大桥
//! - 模组分组斜切墨黑梯形标签

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Bounds, InteractiveElement as _, IntoElement, ParentElement as _, PathBuilder, Pixels,
    Styled as _, TimedTransformation, Transformation, canvas, div, fill, point, px, size, svg,
};

use crate::assets::spinning_loader_icon;
use modstudio_ui_kit::motion::{content_in_offset_y, fade, slide};
use modstudio_ui_kit::progress::ProgressBar;
use modstudio_ui_kit::theme::{ResolvedTheme, ThemeManager};
use modstudio_ui_kit::tokens::Colors;

/// 品牌条朱红斜杠：`6×21px`，严格等价于原版 `transform: skew(-28deg)`。
pub fn brand_slash(color: gpui::Hsla) -> impl IntoElement + use<> {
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
pub fn brand_barcode(color: gpui::Hsla) -> impl IntoElement + use<> {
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
pub fn trapezoid_group_heading(label: String, theme: &ResolvedTheme) -> impl IntoElement + use<> {
    let colors = &theme.colors;
    let ty = theme.typography;
    let d = theme.dimensions;
    let ink = colors.text;
    let paper = colors.canvas;

    div()
        .flex()
        .items_end()
        .w_full()
        .border_b(d.border)
        .border_color(ink)
        .mb(px(8.0))
        .child(
            div()
                .relative()
                .min_w(px(60.0))
                .px(d.control_gap)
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
                        .text_size(ty.section_heading)
                        .font_weight(ty.extrabold)
                        .text_color(paper)
                        .line_height(ty.section_line)
                        .child(label),
                ),
        )
}

/// 场景时钟由 GPUI 连续推进。恢复时扣除暂停时间，失焦与隐藏重叠也只计一次。
pub(crate) struct CityScroll {
    started: Instant,
    paused_since: Option<Instant>,
    paused: Duration,
}

impl CityScroll {
    pub(crate) fn new(now: Instant, active: bool) -> Self {
        Self {
            started: now,
            paused_since: (!active).then_some(now),
            paused: Duration::ZERO,
        }
    }

    pub(crate) fn set_running(&mut self, running: bool, now: Instant) {
        if running {
            if let Some(since) = self.paused_since.take() {
                self.paused += now.saturating_duration_since(since);
            }
        } else {
            self.paused_since.get_or_insert(now);
        }
    }

    fn offset(&self, period: Duration) -> f32 {
        if period.is_zero() {
            return 0.;
        }
        let phase =
            |elapsed: Duration| (elapsed.as_secs_f64() / period.as_secs_f64()).fract() as f32;
        if let Some(stop) = self.paused_since {
            -phase(
                stop.saturating_duration_since(self.started)
                    .saturating_sub(self.paused),
            )
        } else {
            phase(self.paused) - 1.
        }
    }

    pub(crate) fn render(
        &self,
        color: gpui::Hsla,
        period: Duration,
        scale: f32,
    ) -> impl IntoElement + use<> {
        // 三个相同周期让起点可在前两个周期之间移动，暂停后接续时左右都不留空隙。
        const TRAVEL: f32 = 273.6;
        let icon = svg()
            .path("custom/launch-city.svg")
            .w(px(3. * TRAVEL))
            .h(px(38.))
            .flex_shrink_0()
            .text_color(color);
        let offset = self.offset(period) * TRAVEL;
        let translate = |x| Transformation::translate(point(px(x), px(0.)));
        let skyline = if self.paused_since.is_some() || period.is_zero() {
            icon.with_transformation(translate(offset))
        } else {
            // 只有场景装饰在动时，按每四分之一个物理像素提交一次。交互仍跟随窗口刷新。
            let max_fps = TRAVEL * scale * 4. / period.as_secs_f32();
            icon.with_timed_transformation(
                TimedTransformation::new(period)
                    .from(translate(offset))
                    .to(translate(offset - TRAVEL))
                    .with_max_fps(max_fps),
            )
        };
        div()
            .absolute()
            .inset_0()
            .overflow_hidden()
            .flex()
            .items_end()
            .child(skyline)
    }
}

// 布局和矩形绘制都会对齐到整像素，滑动中的高亮用路径保留小数位置。
pub(crate) fn paint_nav_highlight(
    window: &mut gpui_kit::Window,
    bounds: Bounds<Pixels>,
    (x, y, w, h): (f32, f32, f32, f32),
    accent: gpui_kit::Hsla,
) {
    let left = bounds.left() + px(x);
    let top = bounds.top() + px(y);
    let right = left + px(w);
    let bottom = top + px(h);
    let r = px(6.0_f32.min(w * 0.5).min(h * 0.5));
    let rect = Bounds::from_corners(point(left, top), point(right, bottom));
    if rect == window.pixel_snap_bounds(rect) {
        window.paint_quad(fill(rect, accent).corner_radii(r));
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
        window.paint_path(path, accent);
    }
}

/// 顶栏底缘悬浮朱红操作进度条（对齐 `.operation-progress`：240ms 入场／160ms 退场、不定进度旋转图标＋1.4s 扫光）。
pub fn operation_progress_bar(
    message: String,
    percent: Option<u8>,
    presence_progress: f32,
    cx: &gpui::App,
) -> impl IntoElement + use<> {
    let theme = ThemeManager::current(cx);
    let ty = theme.typography;
    let d = theme.dimensions;
    let colors = theme.colors;
    let vermilion = colors.accent;
    let cream = colors.on_accent;
    let ink = colors.text;
    let progress = ProgressBar::new("operation-progress", message.clone())
        .on_accent()
        .when_some(percent, |bar, p| bar.value(f32::from(p) / 100.));
    let opacity = fade(presence_progress);
    let offset_y = content_in_offset_y(presence_progress);
    let is_indeterminate = percent.is_none();

    div()
        .relative()
        .top(px(offset_y))
        .opacity(opacity)
        .w_full()
        .px(px(20.0))
        .py(d.gap)
        .bg(vermilion)
        .text_color(cream)
        .border_b(d.border * 2.)
        .border_color(ink)
        .flex()
        .items_center()
        .justify_between()
        .gap(d.control_gap)
        .when(is_indeterminate, |bar| {
            bar.child(spinning_loader_icon(15.0, cream, cx))
        })
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(ty.caption)
                .child(message),
        )
        .child(
            div()
                .text_size(ty.caption)
                .child(percent.map(|p| format!("{p}％")).unwrap_or_default()),
        )
        .child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom_0()
                .child(progress),
        )
}

/// 标题栏 6 键专用带进退场动画的悬浮提示气泡（1:1 对齐原版 `[role='tooltip']`：`140ms --motion-out` 弹入、`100ms ease-in` 退场）。
pub fn titlebar_tooltip_bubble(
    theme: &ResolvedTheme,
    text: &'static str,
    right_offset_px: f32,
    progress: f32,
    exiting: bool,
) -> impl IntoElement + use<> {
    let colors = &theme.colors;
    let ty = theme.typography;
    let d = theme.dimensions;
    let alpha = fade(progress);
    let shift_y = slide(if exiting { -3.0 } else { -4.0 }, alpha);
    let pad_scale = slide(2., alpha);

    div()
        .absolute()
        .top(px(39.0 + shift_y))
        .right(px(right_offset_px.max(6.0)))
        .opacity(alpha)
        .px(px((10.0 - pad_scale).max(6.0)))
        .py(px((5.0 - pad_scale * 0.4).max(3.0)))
        .rounded(d.control_radius)
        .bg(colors.surface)
        .text_color(colors.text)
        .border(d.border)
        .border_color(colors.border)
        .text_size(ty.caption)
        .whitespace_nowrap()
        .child(text)
}

/// 原版 `.menu-surface` 暖白黑框硬投影弹出菜单外壳（`200ms --motion-out` 缩放淡入 / `120ms ease-in` 退场）。
pub fn popup_menu_surface<T: IntoElement>(
    theme: &ResolvedTheme,
    min_width_px: f32,
    progress: f32,
    exiting: bool,
    content: T,
) -> impl IntoElement + use<T> {
    let colors = &theme.colors;
    let d = theme.dimensions;
    let alpha = fade(progress);
    let inset_scale = slide(if exiting { 2.5 } else { 4.5 }, alpha);
    let shift_y = slide(if exiting { -2.0 } else { -4.0 }, alpha);
    let shadow_color = theme.elevation.menu_shadow.opacity(alpha);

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
                .rounded(d.dialog_radius)
                .bg(shadow_color),
        )
        .child(
            div()
                .relative()
                .w_full()
                .py(d.compact_gap)
                .rounded(d.dialog_radius)
                .bg(colors.surface)
                .text_color(colors.text)
                .border(d.border)
                .border_color(colors.text)
                .flex()
                .flex_col()
                .child(content),
        )
}

/// 弹出菜单水平分割线（对齐 `.menu-separator`）。
pub fn popup_menu_separator(colors: &Colors) -> impl IntoElement + use<> {
    div().my(px(4.0)).h(px(1.0)).w_full().bg(colors.border)
}

struct GroupBounds {
    index: usize,
    bounds: Bounds<Pixels>,
    opacity: f32,
}

/// 每帧只合并实际绘制的行，分组跨越视口时在可见边缘闭合。
#[derive(Clone, Default)]
pub(crate) struct GroupBorders(Rc<RefCell<Vec<GroupBounds>>>);

impl GroupBorders {
    pub(crate) fn segment(self, index: usize, opacity: f32) -> impl IntoElement {
        canvas(
            |_, _, _| (),
            move |bounds, _, _, _| {
                let mut groups = self.0.borrow_mut();
                if let Some(group) = groups.last_mut()
                    && group.index == index
                {
                    group.bounds = group.bounds.union(&bounds);
                } else {
                    groups.push(GroupBounds {
                        index,
                        bounds,
                        opacity,
                    });
                }
            },
        )
        .absolute()
        .inset_0()
    }

    pub(crate) fn overlay(
        self,
        border: gpui::Hsla,
        d: modstudio_ui_kit::tokens::Dimensions,
    ) -> impl IntoElement {
        canvas(
            |_, _, _| (),
            move |viewport, _, window, _| {
                for group in self.0.borrow_mut().drain(..) {
                    let bounds = group.bounds.intersect(&viewport);
                    if bounds.size.height >= px(6.) && bounds.size.width > px(4.) {
                        window.paint_quad(
                            gpui::outline(
                                bounds,
                                border.opacity(group.opacity),
                                Default::default(),
                            )
                            .border_widths(d.border * 2.)
                            .corner_radii(d.panel_radius),
                        );
                    }
                }
            },
        )
        .absolute()
        .inset_0()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skyline_freezes_once_across_blur_and_hide_then_resumes_at_the_same_phase() {
        let start = Instant::now();
        let at = |secs| start + Duration::from_secs(secs);
        let period = Duration::from_secs(40);
        let mut city = CityScroll::new(start, true);
        city.set_running(false, at(10));
        city.set_running(false, at(20));
        assert_eq!(city.offset(period), -0.25);
        city.set_running(true, at(60));
        city.set_running(true, at(65));
        assert_eq!((city.offset(period) - 1.5).rem_euclid(1.), 0.75);
        city.set_running(false, at(70));
        assert_eq!(city.offset(period), -0.5);
        assert_eq!(city.offset(Duration::ZERO), 0.);

        let mut inactive = CityScroll::new(start, false);
        inactive.set_running(false, at(5));
        assert_eq!(inactive.offset(period), 0.);
        inactive.set_running(true, at(90));
        inactive.set_running(true, at(95));
        assert_eq!(inactive.paused, Duration::from_secs(90));
        inactive.set_running(false, at(100));
        assert_eq!(inactive.offset(period), -0.25);
    }
}
