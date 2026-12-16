use super::*;
use crate::theme::{NTE, ThemeRegistry};
use gpui::{Context, KeyUpEvent, Keystroke, Render, TestAppContext, point, px};

#[derive(Default)]
struct Fixture {
    clicks: Vec<Point<Pixels>>,
    disabled: bool,
}

impl Render for Fixture {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let paint = CategoryPaint::Static(ThemeManager::current(cx).colors.warning);
        let selected = !self.clicks.is_empty();
        let item = NavigationItem::new("nav", "测试分类")
            .selected(selected)
            .category(paint, None)
            .disabled(self.disabled)
            .count(128)
            .on_select(cx.listener(|this, &local, _, cx| {
                this.clicks.push(local);
                cx.notify();
            }));
        assert_eq!(item.standard_selection(), None);
        let standard = NavigationItem::new("plain", "普通导航").selected(!selected);
        assert_eq!(
            standard.standard_selection(),
            (!selected).then_some("plain")
        );
        div().p(px(30.0)).w(px(260.0)).child(item).child(standard)
    }
}

#[gpui::test]
fn keyboard_and_pointer_use_local_coordinates_and_respect_disabled(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui::init(cx);
        ThemeManager::install(ThemeRegistry::builtins(), NTE, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|_, _| Fixture::default());
    cx.run_until_parked();
    let bounds = cx.debug_bounds("nav").unwrap();
    cx.update(|window, cx| window.focus_next(cx));
    cx.simulate_keystrokes("enter");
    cx.simulate_event(KeyUpEvent {
        keystroke: Keystroke::parse("enter").unwrap(),
    });
    let origin = point(px(21.0), px(13.0));
    cx.simulate_click(bounds.origin + origin, Default::default());
    cx.update(|_, cx| {
        assert_eq!(
            view.read(cx).clicks,
            [bounds.center() - bounds.origin, origin]
        );
        view.update(cx, |view, cx| {
            view.disabled = true;
            cx.notify();
        });
    });
    cx.run_until_parked();
    cx.simulate_click(bounds.center(), Default::default());
    cx.update(|_, cx| assert_eq!(view.read(cx).clicks.len(), 2));
}
