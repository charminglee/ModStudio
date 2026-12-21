use gpui::{Context, ParentElement as _, Render, TestAppContext, div, rgb, size};

use super::*;
use crate::theme::fixture;

struct Preview {
    paint:  CategoryPaint,
    top:    f32,
    ripple: Option<Ripple>,
}

impl Render for Preview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size(px(100.0)).overflow_hidden().child(
            div()
                .relative()
                .top(px(self.top))
                .w(px(80.0))
                .h(px(44.0))
                .child(CategoryEffect::new(self.paint).ripple(self.ripple)),
        )
    }
}

#[gpui::test]
fn only_visible_animation_requests_frames(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui::init(cx);
        ThemeManager::install(fixture::registry(), fixture::BASE, cx).unwrap();
    });
    let a = rgb(0x435678).into();
    let b = rgb(0xED8756).into();
    let (view, cx) = cx.add_window_view(|_, _| Preview {
        paint:  CategoryPaint::Static(a),
        top:    0.0,
        ripple: None,
    });
    cx.update(|w, _| w.activate_window());
    cx.run_until_parked();
    let clock = cx.update(|_, cx| cx.background_executor().clone());
    let mut demand = |paint, top, ripple| {
        cx.update(|w, cx| {
            w.simulate_next_frame(cx);
            view.update(cx, |preview, cx| {
                *preview = Preview {
                    paint:  paint,
                    top:    top,
                    ripple: ripple,
                };
                cx.notify();
            });
        });
        cx.run_until_parked();
        cx.update(|w, cx| w.simulate_next_frame(cx))
    };
    let cycle = CategoryPaint::Cycle([a, b, b, a]);
    let solid = CategoryPaint::Static(a);
    assert_eq!(demand(solid, 0.0, None), 0);
    assert_eq!(demand(CategoryPaint::Gradient(a, b), 0.0, None), 0);
    assert_eq!(demand(cycle, 120.0, None), 0);
    assert!(demand(cycle, 80.0, None) > 0);
    let ripple = Ripple {
        origin: point(px(8.0), px(8.0)),
        start:  clock.now(),
    };
    assert!(demand(solid, 0.0, Some(ripple)) > 0);
    clock.advance_clock(std::time::Duration::from_millis(620));
    assert_eq!(demand(solid, 0.0, Some(ripple)), 0);
}

#[test]
fn rounded_rect_excludes_square_corners() {
    let bounds = Bounds::new(point(px(10.0), px(20.0)), size(px(180.0), px(44.0)));
    let rrect = RoundedRect::new(bounds, px(8.0)).unwrap();
    // 四个外角直角点必须在圆角矩形之外，圆角弧中点在内侧。
    assert!(!rrect.contains(10.5, 20.5));
    assert!(!rrect.contains(189.5, 20.5));
    assert!(!rrect.contains(189.5, 63.5));
    assert!(!rrect.contains(10.5, 63.5));
    assert!(rrect.contains(18.0, 28.0));
    assert!(rrect.contains(182.0, 56.0));
    // 多边形顶点全部贴合圆角边界且不超出矩形范围。
    let verts = rrect.polygon();
    assert!(verts.len() > 40);
    for (x, y) in verts {
        assert!(x >= rrect.left - 1e-4 && x <= rrect.right + 1e-4);
        assert!(y >= rrect.top - 1e-4 && y <= rrect.bottom + 1e-4);
        let corner_dist_ok = rrect.contains(x, y)
            || ((x - (rrect.left + rrect.right) * 0.5).abs() <= (rrect.right - rrect.left) * 0.5 + 1e-3
                && (y - (rrect.top + rrect.bottom) * 0.5).abs() <= (rrect.bottom - rrect.top) * 0.5 + 1e-3);
        assert!(corner_dist_ok);
    }
}

#[test]
fn clipped_ripple_handles_inside_partial_and_full_coverage() {
    let bounds = Bounds::new(point(px(0.0), px(0.0)), size(px(200.0), px(44.0)));
    let rrect = RoundedRect::new(bounds, px(8.0)).unwrap();

    // 圆完全在内部：填充和描边都存在。
    assert!(build_clipped_ripple(&rrect, point(px(100.0), px(22.0)), px(10.0), None).is_some());
    assert!(build_clipped_ripple(&rrect, point(px(100.0), px(22.0)), px(9.25), Some(px(1.5))).is_some());

    // 圆心在右侧且覆盖右侧两个圆角（对应列表项点击扩散瞬间）：填充和描边都存在，且交点均在圆角边界上。
    let center = point(px(170.0), px(22.0));
    let verts = rrect.polygon();
    let edges = clip_polygon_to_circle(&verts, 170.0, 22.0, 90.0);
    assert!(!edges.is_empty());
    for edge in &edges {
        assert!(edge.start.0 >= 0.0 && edge.start.0 <= 200.0);
        assert!(edge.end.0 >= 0.0 && edge.end.0 <= 200.0);
        assert!(edge.start.1 >= 0.0 && edge.start.1 <= 44.0);
        assert!(edge.end.1 >= 0.0 && edge.end.1 <= 44.0);
    }
    assert!(build_clipped_ripple(&rrect, center, px(90.0), None).is_some());
    assert!(build_clipped_ripple(&rrect, center, px(89.25), Some(px(1.5))).is_some());

    // 圆完全覆盖整个圆角矩形：填充保留圆角矩形，波前描边不再绘制。
    assert!(build_clipped_ripple(&rrect, point(px(100.0), px(22.0)), px(300.0), None).is_some());
    assert!(build_clipped_ripple(&rrect, point(px(100.0), px(22.0)), px(299.25), Some(px(1.5))).is_none());

    // 圆完全在圆角矩形之外：填充与描边均为空。
    assert!(build_clipped_ripple(&rrect, point(px(-50.0), px(22.0)), px(10.0), None).is_none());
    assert!(build_clipped_ripple(&rrect, point(px(-50.0), px(22.0)), px(9.25), Some(px(1.5))).is_none());

    // 圆仅在直角外侧角附近，未触及圆角弧：不应产生绘制。
    assert!(build_clipped_ripple(&rrect, point(px(0.5), px(0.5)), px(1.0), None).is_none());
    assert!(build_clipped_ripple(&rrect, point(px(0.5), px(0.5)), px(0.5), Some(px(1.5))).is_none());
}

#[test]
fn clipped_ripple_handles_tangent_and_small_bounds() {
    let bounds = Bounds::new(point(px(0.0), px(0.0)), size(px(100.0), px(40.0)));
    let rrect = RoundedRect::new(bounds, px(8.0)).unwrap();

    // 圆刚好内切上下两边（半径等于半高）。
    assert!(build_clipped_ripple(&rrect, point(px(50.0), px(20.0)), px(20.0), None).is_some());
    assert!(build_clipped_ripple(&rrect, point(px(50.0), px(20.0)), px(20.0), Some(px(1.5))).is_some());

    // 圆刚好外切右边中点。
    assert!(build_clipped_ripple(&rrect, point(px(110.0), px(20.0)), px(10.0), None).is_none());

    // 空矩形安全返回 None。
    let empty = Bounds::new(point(px(0.0), px(0.0)), size(px(0.0), px(20.0)));
    assert!(RoundedRect::new(empty, px(8.0)).is_none());
}
