use std::time::Duration;

use super::*;
use crate::theme::fixture;
use gpui::{
    Modifiers, MouseButton, Render, ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext,
};

struct Fixture {
    single:      usize,
    multiple:    Vec<usize>,
    custom:      usize,
    custom_focus: FocusHandle,
    outside_hits: usize,
}

impl Fixture {
    fn new(cx: &mut Context<Self>) -> Self {
        Self {
            single:       0,
            multiple:     Vec::new(),
            custom:       0,
            custom_focus: cx.focus_handle().tab_stop(true),
            outside_hits: 0,
        }
    }
}

impl Render for Fixture {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let single = DropdownMenu::single(
            "single",
            self.single,
            cx.listener(|this, &next, _, cx| {
                this.single = next;
                cx.notify();
            }),
        )
        .min_width(px(140.))
        .option("first", "第一项", 0)
        .option("second", "第二项", 1);
        let multiple = DropdownMenu::multiple(
            "multiple",
            self.multiple.clone(),
            cx.listener(|this, next: &[usize], _, cx| {
                this.multiple = next.to_vec();
                cx.notify();
            }),
        )
        .clearable()
        .option("alpha", "第一项", 0)
        .option_with_icon("beta", "第二项", 1, IconName::Check.path());
        let custom = DropdownMenu::single(
            "custom",
            self.custom,
            cx.listener(|this, &next, _, cx| {
                this.custom = next;
                cx.notify();
            }),
        )
        .min_width(px(140.))
        .option("custom-0", "选项零", 0)
        .option("custom-1", "选项一", 1);
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(24.))
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(24.))
                    .child(
                        div().flex().w(px(220.)).justify_end().child(
                            Dropdown::new(
                                Button::new("one").label(if self.single == 0 { "较长的选项名称" } else { "短" }),
                                "单选",
                            )
                            .menu(single),
                        ),
                    )
                    .child(Dropdown::new(Button::new("many").label("请选择"), "多选").menu(multiple))
                    .child(
                        Dropdown::new(Button::new("custom-trigger"), "自定义")
                            .anchor(Anchor::TopRight)
                            .focus_handle(self.custom_focus.clone())
                            .trigger_with(|button, _, _, cx| {
                                let theme = ThemeManager::current(cx);
                                button
                                    .with_content("自定义", theme, theme.colors.text)
                                    .w(px(100.))
                                    .cursor_pointer()
                            })
                            .menu(custom),
                    )
                    .children(["disabled", "loading"].map(|id| {
                        Dropdown::new(
                            Button::new(id)
                                .label("请选择")
                                .disabled(id == "disabled")
                                .loading(id == "loading"),
                            id,
                        )
                        .menu(DropdownMenu::single(id, 0, |_, _, _| {}).option("blocked", "不可用", 0))
                    })),
            )
            .child(
                div()
                    .id("outside-target")
                    .debug_selector(|| "outside-target".into())
                    .ml(px(360.))
                    .mt(px(180.))
                    .w(px(120.))
                    .h(px(40.))
                    .on_click(cx.listener(|this, _, _, _| this.outside_hits += 1))
                    .on_aux_click(cx.listener(|this, _, _, _| this.outside_hits += 1))
                    .on_scroll(cx.listener(|this, _, _, _| this.outside_hits += 1)),
            )
    }
}

fn click(cx: &mut VisualTestContext, id: &'static str) {
    let bounds = cx
        .debug_bounds(id)
        .unwrap_or_else(|| panic!("缺少控件：{id}"));
    cx.simulate_click(bounds.center(), Default::default());
    cx.run_until_parked();
}

fn settle(cx: &mut VisualTestContext, view: &gpui::Entity<Fixture>) {
    cx.update(|_, cx| cx.background_executor().clone())
        .advance_clock(Duration::from_secs(1));
    cx.update(|_, cx| view.update(cx, |_, cx| cx.notify()));
    cx.run_until_parked();
}

#[gpui::test]
fn single_and_multiple_share_layout_and_report_controlled_values(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui::init(cx);
        ThemeManager::install(fixture::registry(), fixture::BASE, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|_, cx| Fixture::new(cx));
    cx.run_until_parked();
    for id in ["disabled", "loading"] {
        click(cx, id);
        assert!(cx.debug_bounds("blocked").is_none());
    }
    click(cx, "one");
    let entering = cx.debug_bounds("single-options").unwrap();
    settle(cx, &view);
    let settled = cx.debug_bounds("single-options").unwrap();
    assert!(entering.size.width < settled.size.width);
    assert!(cx.update(|_, cx| has_mounted_dropdown(cx)));
    assert!(cx.update(|_, cx| GlobalState::is_in_deferred_context(cx)));

    let row = cx.debug_bounds("first").unwrap();
    let label = cx.debug_bounds("first-label").unwrap();
    let dot = cx.debug_bounds("first-dot").unwrap();
    assert!(cx.debug_bounds("first-check").is_none());
    assert!(dot.left() > label.right());
    assert_eq!(dot.center().y, row.center().y);
    assert_eq!(
        label.left(),
        cx.debug_bounds("second-label").unwrap().left()
    );
    assert!(cx.debug_bounds("second-dot").is_none());

    click(cx, "second");
    // 关闭后进入退场动画，退场期间快照仍挂载且拦截再次点击。
    assert!(cx.debug_bounds("single-options").is_some());
    click(cx, "first");
    cx.update(|_, cx| assert_eq!(view.read(cx).single, 1));
    settle(cx, &view);
    assert!(cx.debug_bounds("single-options").is_none());
    assert!(!cx.update(|_, cx| has_mounted_dropdown(cx)));
    assert!(!cx.update(|_, cx| GlobalState::is_in_deferred_context(cx)));

    click(cx, "one");
    settle(cx, &view);
    assert!(cx.debug_bounds("first-dot").is_none());
    assert!(cx.debug_bounds("second-dot").is_some());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("single-options").is_some());
    settle(cx, &view);
    assert!(cx.debug_bounds("single-options").is_none());

    click(cx, "many");
    settle(cx, &view);
    click(cx, "alpha");
    let multi = cx.debug_bounds("alpha").unwrap();
    let check = cx.debug_bounds("alpha-check").unwrap();
    assert_eq!(multi.size.height, row.size.height);
    assert_eq!(
        cx.debug_bounds("alpha-label").unwrap().left() - multi.left(),
        label.left() - row.left()
    );
    assert_eq!(multi.right() - check.right(), label.left() - row.left());
    assert_eq!(
        multi.right() - check.center().x,
        row.right() - dot.center().x
    );
    assert_eq!(check.center().y, multi.center().y);
    assert!(cx.debug_bounds("alpha-dot").is_none());
    let icon = cx.debug_bounds("beta-icon").unwrap();
    let beta = cx.debug_bounds("beta").unwrap();
    let gap = cx.update(|_, cx| ThemeManager::current(cx).dimensions.gap);
    assert_eq!(icon.size, gpui::size(px(15.), px(15.)));
    assert_eq!(icon.left() - beta.left(), gap);
    assert_eq!(
        cx.debug_bounds("beta-label").unwrap().left() - icon.right(),
        gap
    );
    assert_eq!(beta.size.height, multi.size.height);
    assert!(cx.debug_bounds("alpha-icon").is_none());
    assert!(cx.debug_bounds("multiple-clear-icon").is_none());
    click(cx, "beta-icon");
    cx.update(|_, cx| assert_eq!(view.read(cx).multiple, [0, 1]));
    assert!(cx.debug_bounds("alpha-check").is_some());
    assert!(cx.debug_bounds("beta-check").is_some());
    click(cx, "alpha");
    cx.update(|_, cx| assert_eq!(view.read(cx).multiple, [1]));
    assert!(cx.debug_bounds("alpha-check").is_none());
    click(cx, "multiple-clear");
    settle(cx, &view);
    assert!(cx.debug_bounds("multiple-options").is_none());
    cx.update(|_, cx| assert!(view.read(cx).multiple.is_empty()));
}

#[gpui::test]
fn menu_follows_trigger_width_only_while_open(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui::init(cx);
        ThemeManager::install(fixture::registry(), fixture::BASE, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|_, cx| Fixture::new(cx));
    cx.run_until_parked();
    click(cx, "one");
    settle(cx, &view);
    let wide = cx.debug_bounds("single-options").unwrap().left();
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.single = 1;
            cx.notify();
        });
    });
    settle(cx, &view);
    let narrow = cx.debug_bounds("single-options").unwrap().left();
    assert!(narrow > wide);
    click(cx, "first");
    cx.update(|_, cx| cx.background_executor().clone())
        .advance_clock(Duration::from_millis(32));
    cx.update(|_, cx| view.update(cx, |_, cx| cx.notify()));
    cx.run_until_parked();
    assert!(cx.debug_bounds("one").unwrap().left() < narrow);
    assert_eq!(cx.debug_bounds("single-options").unwrap().left(), narrow);
    settle(cx, &view);
    assert!(cx.debug_bounds("single-options").is_none());
    click(cx, "one");
    settle(cx, &view);
    assert_eq!(cx.debug_bounds("single-options").unwrap().left(), wide);
}

#[gpui::test]
fn dropdown_supports_keyboard_navigation_focus_restore_and_outside_blocking(
    cx: &mut TestAppContext,
) {
    cx.update(|cx| {
        gpui::init(cx);
        ThemeManager::install(fixture::registry(), fixture::BASE, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|_, cx| Fixture::new(cx));
    cx.run_until_parked();

    // 键盘打开自定义触发器，方向键切换并回车选中，关闭后焦点回到触发器。
    cx.update(|window, cx| {
        let focus = view.read(cx).custom_focus.clone();
        window.focus(&focus, cx);
    });
    let keystroke =
        cx.update(|_, cx| gpui::Keystroke::parse_with_os("enter", cx.platform_info().os).unwrap());
    cx.simulate_keystrokes("enter");
    cx.simulate_event(gpui::KeyUpEvent { keystroke });
    settle(cx, &view);
    assert!(cx.debug_bounds("custom-options").is_some());
    cx.simulate_keystrokes("down enter");
    settle(cx, &view);
    assert!(cx.debug_bounds("custom-options").is_none());
    cx.update(|window, cx| {
        let fixture = view.read(cx);
        assert_eq!(fixture.custom, 1);
        assert!(fixture.custom_focus.is_focused(window));
    });

    // 打开期间外部滚动、右键与左键点击均不穿透底层控件。
    click(cx, "one");
    settle(cx, &view);
    let inside = cx.debug_bounds("first").unwrap().center();
    cx.simulate_mouse_down(inside, MouseButton::Right, Modifiers::default());
    cx.simulate_mouse_up(inside, MouseButton::Right, Modifiers::default());
    settle(cx, &view);
    assert!(cx.debug_bounds("single-options").is_some());

    let outside = cx.debug_bounds("outside-target").unwrap().center();
    cx.simulate_event(ScrollEvent {
        position: outside,
        delta: ScrollDelta::Lines(point(0., -1.)),
        ..Default::default()
    });
    cx.simulate_mouse_down(outside, MouseButton::Right, Modifiers::default());
    cx.simulate_mouse_up(outside, MouseButton::Right, Modifiers::default());
    settle(cx, &view);
    assert!(cx.debug_bounds("single-options").is_none());

    click(cx, "one");
    settle(cx, &view);
    cx.simulate_click(outside, Modifiers::default());
    settle(cx, &view);
    assert!(cx.debug_bounds("single-options").is_none());
    cx.update(|_, cx| assert_eq!(view.read(cx).outside_hits, 0));

    // dismiss_dropdown 可关闭当前打开的菜单，退场中再次调用返回 false。
    click(cx, "one");
    settle(cx, &view);
    assert!(cx.update(dismiss_dropdown));
    assert!(!cx.update(dismiss_dropdown));
    assert!(cx.update(|_, cx| has_mounted_dropdown(cx)));
    settle(cx, &view);
    assert!(cx.debug_bounds("single-options").is_none());
    assert!(!cx.update(|_, cx| has_mounted_dropdown(cx)));
}
