use super::*;
use crate::button::Button;
use crate::theme::{NTE, ThemeRegistry};
use gpui::{Context, Render, TestAppContext, px};

#[derive(Default)]
struct Fixture {
    dismissed: usize,
    confirmed: bool,
    outside_hits: usize,
}

impl Render for Fixture {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("outside")
            .size_full()
            .on_click(cx.listener(|this, _, _, _| this.outside_hits += 1))
            .child(
                Dialog::new("dialog", "保存设置")
                    .description("确认设置后点击保存。".repeat(200))
                    .body("内容")
                    .notice("正在验证。")
                    .action(Button::new("confirm").label("保存").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.confirmed = true;
                            cx.notify();
                        },
                    ))),
            )
            .child(div().absolute().top_0().left_0().w(px(280.0)).child(
                Toast::new("notification", ToastKind::Error, "保存失败，请重试。").when(
                    self.dismissed == 0,
                    |toast| {
                        toast.on_dismiss(cx.listener(|this, _, _, cx| {
                            this.dismissed += 1;
                            cx.notify();
                        }))
                    },
                ),
            ))
    }
}

#[gpui::test]
fn long_dialog_keeps_actions_visible_and_toast_respects_host_dismissal(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui::init(cx);
        ThemeManager::install(ThemeRegistry::builtins(), NTE, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|_, _| Fixture::default());
    cx.simulate_resize(size(px(420.0), px(360.0)));
    cx.run_until_parked();
    let panel = cx.debug_bounds("dialog").unwrap();
    let confirm = cx.debug_bounds("confirm").unwrap();
    assert!(panel.size.height <= px(320.0));
    assert!(confirm.top() > panel.top() && confirm.bottom() < panel.bottom());
    cx.simulate_click(panel.center(), Default::default());
    cx.simulate_click(confirm.center(), Default::default());
    cx.update(|_, cx| {
        assert!(view.read(cx).confirmed);
        assert_eq!(view.read(cx).outside_hits, 0);
    });
    let toast = cx.debug_bounds("notification").unwrap();
    assert_eq!(toast.size.width, px(280.0));
    cx.simulate_click(toast.center(), Default::default());
    cx.run_until_parked();
    cx.simulate_click(toast.center(), Default::default());
    cx.update(|_, cx| assert_eq!(view.read(cx).dismissed, 1));
}
