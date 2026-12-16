use std::time::Instant;

#[cfg(test)]
#[path = "tests/category.rs"]
mod tests;

use gpui::{
    App, Bounds, IntoElement, PathBuilder, Pixels, Point, RenderOnce, Styled as _, Window, canvas,
    fill, linear_color_stop, linear_gradient, point, px, size,
};

use crate::theme::ThemeManager;
use crate::tokens::CategoryPaint;

#[derive(Clone, Copy, Debug)]
pub struct Ripple {
    pub origin: Point<Pixels>,
    pub start: Instant,
}

/// 作为选中按钮的底层子元素绘制，文字、图标、选中状态和点击事件均由按钮持有。
#[derive(IntoElement)]
pub struct CategoryEffect {
    paint: CategoryPaint,
    ripple: Option<Ripple>,
}

impl CategoryEffect {
    pub fn new(paint: CategoryPaint) -> Self {
        Self {
            paint,
            ripple: None,
        }
    }

    pub fn ripple(mut self, ripple: Option<Ripple>) -> Self {
        self.ripple = ripple;
        self
    }
}

impl RenderOnce for CategoryEffect {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        canvas(
            |_, _, _| (),
            move |bounds, _, window, cx| {
                if !bounds.intersects(&window.content_mask().bounds)
                    || !window.visibility().is_visible()
                {
                    return;
                }
                let now = cx.background_executor().now();
                let t = ThemeManager::current(cx);
                let radius = t.dimensions.panel_radius + t.dimensions.border;
                let width = t.dimensions.border * 2.0;
                let first = self.paint.stops(0.0)[0];
                let [a, b] = self
                    .paint
                    .stops(ThemeManager::cycle_phase(now, t.motion.cycle, cx));
                let glow = fill(bounds, first.opacity(0.12)).corner_radii(radius);
                if a == b {
                    window.paint_quad(glow.border_widths(width).border_color(a));
                } else {
                    window.paint_quad(glow);
                    let edge = bounds.inset(width * 0.5);
                    let r = (radius - width * 0.5)
                        .min(edge.size.width * 0.5)
                        .min(edge.size.height * 0.5);
                    let mut path = PathBuilder::stroke(width);
                    let (l, u, rgt, d) = (edge.left(), edge.top(), edge.right(), edge.bottom());
                    path.move_to(point(l + r, u));
                    path.line_to(point(rgt - r, u));
                    path.curve_to(point(rgt, u + r), point(rgt, u));
                    path.line_to(point(rgt, d - r));
                    path.curve_to(point(rgt - r, d), point(rgt, d));
                    path.line_to(point(l + r, d));
                    path.curve_to(point(l, d - r), point(l, d));
                    path.line_to(point(l, u + r));
                    path.curve_to(point(l + r, u), point(l, u));
                    path.close();
                    if let Ok(path) = path.build() {
                        window.paint_path(
                            path,
                            linear_gradient(
                                90.0,
                                linear_color_stop(a, 0.0),
                                linear_color_stop(b, 1.0),
                            ),
                        );
                    }
                }

                let mut animate = self.paint.is_animated();
                if let Some(ripple) = self.ripple {
                    let progress = t.motion.ripple.progress(ripple.start, now);
                    let alpha = 1.0 - progress;
                    if alpha > 0.01 {
                        animate = true;
                        let center = bounds.origin + ripple.origin
                            - point(t.dimensions.border, t.dimensions.border);
                        let extent =
                            f32::from(bounds.size.width).hypot(f32::from(bounds.size.height));
                        let r = px(1.2 + progress * extent * 1.25);
                        let rect = Bounds::new(center - point(r, r), size(r * 2.0, r * 2.0));
                        window.paint_quad(
                            fill(rect, first.opacity(0.22 * alpha))
                                .corner_radii(r)
                                .border_widths(px(1.5))
                                .border_color(first.opacity(0.9 * alpha)),
                        );
                    }
                }
                if animate && window.is_window_active() {
                    window.request_animation_frame();
                }
            },
        )
        .absolute()
        .inset(ThemeManager::current(cx).dimensions.border)
    }
}
