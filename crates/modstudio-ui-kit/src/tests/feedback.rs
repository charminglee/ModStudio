use super::*;
use crate::button::Button;
use crate::theme::fixture;
use gpui::{Context, Render, TestAppContext, px};

#[derive(Default)]
struct Fixture {
    dismissed: usize,
    revision: u64,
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
                        toast.revision(self.revision).on_dismiss(cx.listener(|this, _, _, cx| {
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
        ThemeManager::install(fixture::registry(), fixture::BASE, cx).unwrap();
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

#[gpui::test]
fn toast_pauses_on_hover_and_restarts_full_timeout_on_leave(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui::init(cx);
        ThemeManager::install(fixture::registry(), fixture::BASE, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|_, _| Fixture::default());
    cx.simulate_resize(size(px(420.), px(360.)));
    cx.simulate_mouse_move(gpui::point(px(400.), px(300.)), None, Default::default());
    cx.run_until_parked();
    let clock = cx.update(|_, cx| cx.background_executor().clone());
    let toast = cx.debug_bounds("notification").unwrap();
    clock.advance_clock(Duration::from_secs(4));
    cx.simulate_mouse_move(toast.center(), None, Default::default());
    cx.run_until_parked();
    clock.advance_clock(Duration::from_secs(10));
    cx.run_until_parked();
    cx.update(|_, cx| assert_eq!(view.read(cx).dismissed, 0));
    cx.simulate_mouse_move(gpui::point(px(400.), px(300.)), None, Default::default());
    cx.run_until_parked();
    clock.advance_clock(Duration::from_millis(4199));
    cx.run_until_parked();
    cx.update(|_, cx| assert_eq!(view.read(cx).dismissed, 0));
    clock.advance_clock(Duration::from_millis(1));
    cx.run_until_parked();
    cx.update(|_, cx| assert_eq!(view.read(cx).dismissed, 1));
}

#[gpui::test]
fn repeated_toast_replaces_old_timeout_but_redraw_preserves_it(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui::init(cx);
        ThemeManager::install(fixture::registry(), fixture::BASE, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|_, _| Fixture::default());
    cx.simulate_resize(size(px(420.), px(360.)));
    cx.simulate_mouse_move(gpui::point(px(400.), px(300.)), None, Default::default());
    cx.run_until_parked();
    let clock = cx.update(|_, cx| cx.background_executor().clone());
    clock.advance_clock(Duration::from_secs(4));
    cx.update(|_, cx| {
        view.update(cx, |state, cx| {
            state.revision += 1;
            cx.notify();
        })
    });
    cx.run_until_parked();
    clock.advance_clock(Duration::from_secs(4));
    cx.run_until_parked();
    cx.update(|_, cx| {
        view.update(cx, |state, cx| {
            assert_eq!(state.dismissed, 0);
            cx.notify();
        })
    });
    cx.run_until_parked();
    clock.advance_clock(Duration::from_millis(200));
    cx.run_until_parked();
    cx.update(|_, cx| assert_eq!(view.read(cx).dismissed, 1));
}

#[gpui::test]
fn inline_notice_stays_one_line_with_a_long_path(cx: &mut TestAppContext) {
    struct Notice;
    impl Render for Notice {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .w(px(240.))
                .flex()
                .flex_col()
                .child(InlineNotice::new("short", "操作完成。"))
                .child(InlineNotice::new(
                    "long",
                    "结果已保存到很长的目录。".repeat(100),
                ))
        }
    }
    cx.update(|cx| {
        gpui::init(cx);
        ThemeManager::install(fixture::registry(), fixture::BASE, cx).unwrap();
    });
    let (_, cx) = cx.add_window_view(|_, _| Notice);
    cx.run_until_parked();
    let short = cx.debug_bounds("short").unwrap();
    let long = cx.debug_bounds("long").unwrap();
    assert_eq!(short.size, long.size);
    assert_eq!(long.size.width, px(240.));
    assert!(long.size.height > px(18.));
}
