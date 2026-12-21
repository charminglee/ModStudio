use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::time::Instant;

#[cfg(test)]
#[path = "tests/category.rs"]
mod tests;

use gpui::{
    App,
    Bounds,
    IntoElement,
    Path,
    PathBuilder,
    Pixels,
    Point,
    RenderOnce,
    Styled as _,
    Window,
    canvas,
    fill,
    linear_color_stop,
    linear_gradient,
    point,
    px,
    transparent_black,
};

use crate::theme::ThemeManager;
use crate::tokens::CategoryPaint;

const CORNER_SEGMENTS: usize = 12;
const QUARTER_CIRCLE_KAPPA: f32 = 0.552_284_8;
const RIPPLE_STROKE_WIDTH: f32 = 1.5;

#[derive(Clone, Copy, Debug)]
pub struct Ripple {
    pub origin: Point<Pixels>,
    pub start:  Instant,
}

/// 作为选中按钮的底层子元素绘制，文字、图标、选中状态和点击事件均由按钮持有。
#[derive(IntoElement)]
pub struct CategoryEffect {
    paint:  CategoryPaint,
    ripple: Option<Ripple>,
}

impl CategoryEffect {
    pub fn new(paint: CategoryPaint) -> Self {
        Self {
            paint:  paint,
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
                if !bounds.intersects(&window.content_mask().bounds) || !window.visibility().is_visible() {
                    return;
                }
                let now = cx.background_executor().now();
                let t = ThemeManager::current(cx);
                let radius = t.dimensions.panel_radius + t.dimensions.border;
                let width = t.dimensions.border * 2.0;
                let first = self.paint.stops(0.0)[0];
                let [a, b] = self.paint.stops(ThemeManager::cycle_phase(now, t.motion.cycle, cx));

                window.paint_quad(fill(bounds, first.opacity(0.12)).corner_radii(radius));

                let mut animate = self.paint.is_animated();
                if let Some(ripple) = self.ripple {
                    let progress = t.motion.ripple.progress(ripple.start, now);
                    let alpha = 1.0 - progress;
                    if alpha > 0.01 {
                        animate = true;
                        let center = bounds.origin + ripple.origin - point(t.dimensions.border, t.dimensions.border);
                        let extent = f32::from(bounds.size.width).hypot(f32::from(bounds.size.height));
                        let ripple_radius = px(1.2 + progress * extent * 1.25);
                        let stroke_width = px(RIPPLE_STROKE_WIDTH);
                        let fill_inset = width * 0.5;
                        let stroke_inset = fill_inset.max(stroke_width * 0.5);

                        if let Some(fill_clip) =
                            RoundedRect::new(bounds.inset(fill_inset), (radius - fill_inset).max(px(0.0)))
                            && let Some(path) = build_clipped_ripple(&fill_clip, center, ripple_radius, None)
                        {
                            let color = if ripple_radius <= stroke_width {
                                first.opacity(0.9 * alpha)
                            } else {
                                first.opacity(0.22 * alpha)
                            };
                            window.paint_path(path, color);
                        }

                        let stroke_radius = ripple_radius - stroke_width * 0.5;
                        if ripple_radius > stroke_width
                            && let Some(stroke_clip) =
                                RoundedRect::new(bounds.inset(stroke_inset), (radius - stroke_inset).max(px(0.0)))
                            && let Some(path) =
                                build_clipped_ripple(&stroke_clip, center, stroke_radius, Some(stroke_width))
                        {
                            window.paint_path(path, first.opacity(0.9 * alpha));
                        }
                    }
                }

                if a == b {
                    window.paint_quad(
                        fill(bounds, transparent_black())
                            .corner_radii(radius)
                            .border_widths(width)
                            .border_color(a),
                    );
                } else if let Some(path) = build_rounded_border_path(bounds, radius, width) {
                    window.paint_path(
                        path,
                        linear_gradient(90.0, linear_color_stop(a, 0.0), linear_color_stop(b, 1.0)),
                    );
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

#[derive(Clone, Copy, Debug)]
struct RoundedRect {
    left:   f32,
    top:    f32,
    right:  f32,
    bottom: f32,
    radius: f32,
}

impl RoundedRect {
    fn new(bounds: Bounds<Pixels>, radius: Pixels) -> Option<Self> {
        let left = f32::from(bounds.left());
        let top = f32::from(bounds.top());
        let right = f32::from(bounds.right());
        let bottom = f32::from(bounds.bottom());
        let width = right - left;
        let height = bottom - top;
        if width <= 0.0 || height <= 0.0 {
            return None;
        }
        let max_radius = (width * 0.5).min(height * 0.5);
        Some(Self {
            left:   left,
            top:    top,
            right:  right,
            bottom: bottom,
            radius: f32::from(radius).clamp(0.0, max_radius),
        })
    }

    fn contains(&self, x: f32, y: f32) -> bool {
        let half_w = (self.right - self.left) * 0.5;
        let half_h = (self.bottom - self.top) * 0.5;
        let cx = self.left + half_w;
        let cy = self.top + half_h;
        let qx = (x - cx).abs() - (half_w - self.radius);
        let qy = (y - cy).abs() - (half_h - self.radius);
        qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) <= self.radius
    }

    fn polygon(&self) -> Vec<(f32, f32)> {
        if self.radius <= 1e-3 {
            return vec![
                (self.left, self.top),
                (self.right, self.top),
                (self.right, self.bottom),
                (self.left, self.bottom),
            ];
        }
        let r = self.radius;
        let corners = [
            (self.right - r, self.top + r, -FRAC_PI_2),
            (self.right - r, self.bottom - r, 0.0),
            (self.left + r, self.bottom - r, FRAC_PI_2),
            (self.left + r, self.top + r, PI),
        ];
        let mut verts: Vec<(f32, f32)> = Vec::with_capacity(4 * (CORNER_SEGMENTS + 1));
        for (cx, cy, start) in corners {
            for step in 0..=CORNER_SEGMENTS {
                let angle = start + FRAC_PI_2 * (step as f32 / CORNER_SEGMENTS as f32);
                let pt = (cx + r * angle.cos(), cy + r * angle.sin());
                if verts.last().is_none_or(|&(lx, ly)| (pt.0 - lx).hypot(pt.1 - ly) > 1e-4) {
                    verts.push(pt);
                }
            }
        }
        if verts.len() > 1
            && let (Some(&(fx, fy)), Some(&(lx, ly))) = (verts.first(), verts.last())
            && (fx - lx).hypot(fy - ly) <= 1e-4
        {
            verts.pop();
        }
        verts
    }
}

#[derive(Clone, Copy, Debug)]
struct ClippedEdge {
    edge_idx: usize,
    start:    (f32, f32),
    end:      (f32, f32),
    t0:       f32,
    t1:       f32,
}

fn clip_polygon_to_circle(verts: &[(f32, f32)], cx: f32, cy: f32, radius: f32) -> Vec<ClippedEdge> {
    let n = verts.len();
    let r_sq = radius * radius;
    let mut edges = Vec::new();
    for edge_idx in 0..n {
        let (ax, ay) = verts[edge_idx];
        let (bx, by) = verts[(edge_idx + 1) % n];
        let dx = bx - ax;
        let dy = by - ay;
        let a = dx * dx + dy * dy;
        if a <= 1e-8 {
            continue;
        }
        let fx = ax - cx;
        let fy = ay - cy;
        let half_b = fx * dx + fy * dy;
        let c = fx * fx + fy * fy - r_sq;
        let disc = half_b * half_b - a * c;
        if disc <= 0.0 {
            continue;
        }
        let sqrt_disc = disc.sqrt();
        let t0 = ((-half_b - sqrt_disc) / a).max(0.0);
        let t1 = ((-half_b + sqrt_disc) / a).min(1.0);
        if t1 <= t0 {
            continue;
        }
        edges.push(ClippedEdge {
            edge_idx: edge_idx,
            start:    (ax + t0 * dx, ay + t0 * dy),
            end:      (ax + t1 * dx, ay + t1 * dy),
            t0:       t0,
            t1:       t1,
        });
    }
    edges
}

fn arc_sweep(rrect: &RoundedRect, cx: f32, cy: f32, radius: f32, start: f32, end: f32) -> f32 {
    let sweep = (end - start).rem_euclid(TAU);
    if sweep < 1e-4 || TAU - sweep < 1e-4 {
        let opposite = start + PI;
        if rrect.contains(cx + radius * opposite.cos(), cy + radius * opposite.sin()) {
            TAU
        } else {
            0.0
        }
    } else {
        sweep
    }
}

fn append_arc(
    path: &mut PathBuilder,
    cx: f32,
    cy: f32,
    radius: f32,
    start_pt: (f32, f32),
    start_angle: f32,
    sweep: f32,
    end_pt: (f32, f32),
) {
    let segments = (sweep / FRAC_PI_2).ceil().clamp(1.0, 4.0) as usize;
    let step = sweep / segments as f32;
    let kappa = (4.0 / 3.0) * (step * 0.25).tan();
    let mut a0 = start_angle;
    let mut p0 = start_pt;
    for i in 0..segments {
        let a1 = a0 + step;
        let p3 = if i + 1 == segments {
            end_pt
        } else {
            (cx + radius * a1.cos(), cy + radius * a1.sin())
        };
        let c1 = (p0.0 - kappa * radius * a0.sin(), p0.1 + kappa * radius * a0.cos());
        let c2 = (p3.0 + kappa * radius * a1.sin(), p3.1 - kappa * radius * a1.cos());
        path.cubic_bezier_to(
            point(px(p3.0), px(p3.1)),
            point(px(c1.0), px(c1.1)),
            point(px(c2.0), px(c2.1)),
        );
        a0 = a1;
        p0 = p3;
    }
}

fn build_clipped_ripple(
    rrect: &RoundedRect,
    center: Point<Pixels>,
    radius: Pixels,
    stroke_width: Option<Pixels>,
) -> Option<Path> {
    let r = f32::from(radius);
    if r <= 0.0 {
        return None;
    }
    let cx = f32::from(center.x);
    let cy = f32::from(center.y);
    let verts = rrect.polygon();
    let n = verts.len();
    let edges = clip_polygon_to_circle(&verts, cx, cy, r);

    if edges.is_empty() {
        if !rrect.contains(cx, cy) {
            return None;
        }
        let mut path = match stroke_width {
            Some(width) => PathBuilder::stroke(width),
            None => PathBuilder::fill(),
        };
        let start = (cx + r, cy);
        path.move_to(point(px(start.0), px(start.1)));
        append_arc(&mut path, cx, cy, r, start, 0.0, TAU, start);
        path.close();
        return path.build().ok();
    }

    match stroke_width {
        None => {
            let mut path = PathBuilder::fill();
            path.move_to(point(px(edges[0].start.0), px(edges[0].start.1)));
            for i in 0..edges.len() {
                let curr = edges[i];
                let next = edges[(i + 1) % edges.len()];
                path.line_to(point(px(curr.end.0), px(curr.end.1)));

                let shares_vertex =
                    (curr.edge_idx + 1) % n == next.edge_idx && (1.0 - curr.t1) <= 1e-5 && next.t0 <= 1e-5;
                if !shares_vertex {
                    let start_angle = (curr.end.1 - cy).atan2(curr.end.0 - cx);
                    let end_angle = (next.start.1 - cy).atan2(next.start.0 - cx);
                    let sweep = arc_sweep(rrect, cx, cy, r, start_angle, end_angle);
                    if sweep > 1e-4 {
                        append_arc(&mut path, cx, cy, r, curr.end, start_angle, sweep, next.start);
                    } else {
                        path.line_to(point(px(next.start.0), px(next.start.1)));
                    }
                }
            }
            path.close();
            path.build().ok()
        },
        Some(width) => {
            let mut path = PathBuilder::stroke(width);
            let mut has_arc = false;
            for i in 0..edges.len() {
                let curr = edges[i];
                let next = edges[(i + 1) % edges.len()];
                let shares_vertex =
                    (curr.edge_idx + 1) % n == next.edge_idx && (1.0 - curr.t1) <= 1e-5 && next.t0 <= 1e-5;
                if !shares_vertex {
                    let start_angle = (curr.end.1 - cy).atan2(curr.end.0 - cx);
                    let end_angle = (next.start.1 - cy).atan2(next.start.0 - cx);
                    let sweep = arc_sweep(rrect, cx, cy, r, start_angle, end_angle);
                    if sweep > 1e-4 {
                        path.move_to(point(px(curr.end.0), px(curr.end.1)));
                        append_arc(&mut path, cx, cy, r, curr.end, start_angle, sweep, next.start);
                        has_arc = true;
                    }
                }
            }
            has_arc.then(|| path.build().ok()).flatten()
        },
    }
}

fn build_rounded_border_path(bounds: Bounds<Pixels>, radius: Pixels, width: Pixels) -> Option<Path> {
    let edge = bounds.inset(width * 0.5);
    if edge.size.width <= px(0.0) || edge.size.height <= px(0.0) {
        return None;
    }
    let r = (radius - width * 0.5)
        .max(px(0.0))
        .min(edge.size.width * 0.5)
        .min(edge.size.height * 0.5);
    let c = r * QUARTER_CIRCLE_KAPPA;
    let (l, u, rgt, d) = (edge.left(), edge.top(), edge.right(), edge.bottom());
    let mut path = PathBuilder::stroke(width);
    path.move_to(point(l + r, u));
    path.line_to(point(rgt - r, u));
    path.cubic_bezier_to(point(rgt, u + r), point(rgt - r + c, u), point(rgt, u + r - c));
    path.line_to(point(rgt, d - r));
    path.cubic_bezier_to(point(rgt - r, d), point(rgt, d - r + c), point(rgt - r + c, d));
    path.line_to(point(l + r, d));
    path.cubic_bezier_to(point(l, d - r), point(l + r - c, d), point(l, d - r + c));
    path.line_to(point(l, u + r));
    path.cubic_bezier_to(point(l + r, u), point(l, u + r - c), point(l + r - c, u));
    path.close();
    path.build().ok()
}
