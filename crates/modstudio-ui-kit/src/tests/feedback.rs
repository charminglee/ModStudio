use super::*;
use crate::button::Button;
use crate::theme::fixture;
use gpui::{Context, Render, TestAppContext, px};

fn advance_frame(cx: &mut gpui::VisualTestContext, millis: u64) {
    cx.update(|_, cx| cx.background_executor().clone())
        .advance_clock(Duration::from_millis(millis));
    cx.update(|window, cx| window.simulate_next_frame(cx));
    cx.run_until_parked();
}

#[derive(Default)]
struct Fixture {
    dismissed: usize,
    revision: u64,
    actions: Option<usize>,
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
            .when(self.dismissed == 0, |root| {
                let toast = Toast::new("notification", ToastKind::Error, "保存失败，请重试。")
                    .revision(self.revision)
                    .when(self.actions.is_some(), |toast| {
                        toast.action(
                            Button::new("retry").label("重试"),
                            cx.listener(|this, _, _, _| *this.actions.as_mut().unwrap() += 1),
                        )
                    })
                    .on_dismiss(cx.listener(|this, _, _, cx| {
                        this.dismissed += 1;
                        cx.notify();
                    }));
                root.child(div().absolute().top(px(12.)).left(px(12.)).w(px(280.)).child(toast))
            })
    }
}

#[gpui::test]

fn dialog_body_text_uses_theme_size_and_respects_list_overrides(cx: &mut TestAppContext) {

    struct Sample;

    impl Render for Sample {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {

            let ty = ThemeManager::current(cx).typography;

            let text = "第一行\n第二行";

            div()
                .text_size(ty.base)
                .child(Dialog::new("reference", "标题").body(div().text_size(ty.body).child(text)))
                .child(Dialog::new("description", "标题").description(text))
                .child(Dialog::new("content", "标题").body(text))
                .child(Dialog::new("notice", "标题").notice(text))
                .child(Dialog::new("list", "标题").body(div().text_size(ty.label).child(text)))
        }
    }

    cx.update(|cx| {

        gpui::init(cx);

        ThemeManager::install(fixture::registry(), fixture::BASE, cx).unwrap();
    });

    let (_, cx) = cx.add_window_view(|_, _| Sample);

    cx.simulate_resize(size(px(420.), px(1000.)));

    cx.run_until_parked();

    let reference = cx.debug_bounds("reference").unwrap().size.height;

    for id in ["description", "content", "notice"] {

        assert_eq!(cx.debug_bounds(id).unwrap().size.height, reference, "{id}");
    }

    assert!(cx.debug_bounds("list").unwrap().size.height < reference);
}

#[gpui::test]
fn long_dialog_keeps_actions_visible_and_toast_respects_host_dismissal(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui::init(cx);
        ThemeManager::install(fixture::registry(), fixture::BASE, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|_, _| Fixture::default());
    cx.update(|window, _| window.activate_window());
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
    let start = cx.debug_bounds("notification").unwrap();
    advance_frame(cx, 180);
    let middle = cx.debug_bounds("notification").unwrap();
    advance_frame(cx, 180);
    let toast = cx.debug_bounds("notification").unwrap();
    assert!(start.top() > middle.top() && middle.top() > toast.top());
    assert_eq!(toast.size.width, px(280.0));
    assert_eq!(cx.update(|window, cx| window.simulate_next_frame(cx)), 0);
    cx.simulate_click(toast.center(), Default::default());
    cx.run_until_parked();
    advance_frame(cx, 120);
    let exiting = cx.debug_bounds("notification").unwrap();
    assert!(toast.top() < exiting.top() && exiting.top() < start.top());
    cx.simulate_click(exiting.center(), Default::default());
    cx.update(|_, cx| assert_eq!(view.read(cx).dismissed, 0));
    advance_frame(cx, 120);
    cx.update(|_, cx| assert_eq!(view.read(cx).dismissed, 1));
}

#[gpui::test]
fn toast_action_runs_once_and_replacement_interrupts_exit(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui::init(cx);
        ThemeManager::install(fixture::registry(), fixture::BASE, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|_, _| Fixture {
        actions: Some(0),
        ..Default::default()
    });
    cx.update(|window, _| window.activate_window());
    cx.simulate_resize(size(px(420.), px(360.)));
    cx.run_until_parked();
    advance_frame(cx, 360);
    let retry = cx.debug_bounds("retry").unwrap();
    cx.simulate_click(retry.center(), Default::default());
    cx.run_until_parked();
    advance_frame(cx, 80);
    let disabled = cx.debug_bounds("retry").unwrap();
    cx.simulate_click(disabled.center(), Default::default());
    cx.update(|_, cx| {
        view.update(cx, |state, cx| {
            assert_eq!(state.actions, Some(1));
            assert_eq!(state.dismissed, 0);
            state.revision += 1;
            cx.notify();
        })
    });
    cx.run_until_parked();
    let start = cx.debug_bounds("notification").unwrap();
    advance_frame(cx, 360);
    assert!(cx.debug_bounds("notification").unwrap().top() < start.top());
    cx.update(|_, cx| assert_eq!(view.read(cx).dismissed, 0));
}

#[gpui::test]
fn toast_pauses_on_hover_and_restarts_full_timeout_on_leave(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui::init(cx);
        ThemeManager::install(fixture::registry(), fixture::BASE, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|_, _| Fixture::default());
    cx.update(|window, _| window.activate_window());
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
    advance_frame(cx, 239);
    assert!(cx.debug_bounds("notification").is_some());
    cx.update(|_, cx| assert_eq!(view.read(cx).dismissed, 0));
    advance_frame(cx, 1);
    cx.update(|_, cx| assert_eq!(view.read(cx).dismissed, 1));
}

#[gpui::test]
fn repeated_toast_replaces_old_timeout_but_redraw_preserves_it(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui::init(cx);
        ThemeManager::install(fixture::registry(), fixture::BASE, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|_, _| Fixture::default());
    cx.update(|window, _| window.activate_window());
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
    cx.update(|_, cx| assert_eq!(view.read(cx).dismissed, 0));
    advance_frame(cx, 240);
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
