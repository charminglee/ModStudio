use super::*;
use crate::theme::{NTE, ThemeRegistry};
use gpui::{Context, KeyUpEvent, Keystroke, ParentElement as _, Render, TestAppContext};

#[derive(Default)]
struct Fixture {
    clicks: usize,
    disabled: bool,
    loading: bool,
}

impl Render for Fixture {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().flex().child(
            Button::new("submit")
                .label("提交")
                .disabled(self.disabled)
                .loading(self.loading)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.clicks += 1;
                    cx.notify();
                })),
        )
    }
}

#[gpui::test]
fn pointer_keyboard_and_blocked_states(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui::init(cx);
        ThemeManager::install(ThemeRegistry::builtins(), NTE, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|_, _| Fixture::default());
    cx.run_until_parked();
    let center = cx.debug_bounds("submit").unwrap().center();
    cx.simulate_click(center, Default::default());
    cx.update(|w, cx| {
        assert_eq!(view.read(cx).clicks, 1);
        w.focus_next(cx);
    });
    cx.run_until_parked();
    for key in ["enter", "space"] {
        cx.simulate_keystrokes(key);
        cx.simulate_event(KeyUpEvent {
            keystroke: Keystroke::parse(key).unwrap(),
        });
    }
    cx.update(|_, cx| assert_eq!(view.read(cx).clicks, 3));
    for (disabled, loading) in [(true, false), (false, true), (true, true)] {
        cx.update(|_, cx| {
            view.update(cx, |view, cx| {
                view.disabled = disabled;
                view.loading = loading;
                cx.notify();
            })
        });
        cx.run_until_parked();
        let center = cx.debug_bounds("submit").unwrap().center();
        cx.simulate_click(center, Default::default());
        cx.simulate_keystrokes("enter");
        cx.simulate_event(KeyUpEvent {
            keystroke: Keystroke::parse("enter").unwrap(),
        });
        cx.update(|_, cx| assert_eq!(view.read(cx).clicks, 3));
    }
}
