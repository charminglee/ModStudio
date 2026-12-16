use super::*;
use crate::theme::{NTE, ThemeRegistry};
use gpui::{Context, ParentElement as _, Render, TestAppContext, div, rgb};

struct Preview {
    paint: CategoryPaint,
    top: f32,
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
        ThemeManager::install(ThemeRegistry::builtins(), NTE, cx).unwrap();
    });
    let a = rgb(0x435678).into();
    let b = rgb(0xed8756).into();
    let (view, cx) = cx.add_window_view(|_, _| Preview {
        paint: CategoryPaint::Static(a),
        top: 0.0,
        ripple: None,
    });
    cx.update(|w, _| w.activate_window());
    cx.run_until_parked();
    let clock = cx.update(|_, cx| cx.background_executor().clone());
    let mut demand = |paint, top, ripple| {
        cx.update(|w, cx| {
            w.simulate_next_frame(cx);
            view.update(cx, |preview, cx| {
                *preview = Preview { paint, top, ripple };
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
        start: clock.now(),
    };
    assert!(demand(solid, 0.0, Some(ripple)) > 0);
    clock.advance_clock(std::time::Duration::from_millis(620));
    assert_eq!(demand(solid, 0.0, Some(ripple)), 0);
}
