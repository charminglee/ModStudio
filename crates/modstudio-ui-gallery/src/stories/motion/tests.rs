use super::*;
use crate::app::Story;
use gpui::{Modifiers, TestAppContext, size};
use modstudio_ui_kit::theme::{NTE, ThemeRegistry};
use std::time::Duration;

#[gpui::test]
fn motion_controls_reverse_mid_flight_and_settle(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui::init(cx);
        ThemeManager::install(ThemeRegistry::builtins(), NTE, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|_, _| Gallery::default());
    cx.simulate_resize(size(px(840.), px(540.)));
    cx.run_until_parked();
    let nav = cx.debug_bounds("nav-6").unwrap();
    assert!(nav.bottom() <= px(540.));
    cx.simulate_click(nav.center(), Modifiers::default());
    cx.update(|_, cx| assert_eq!(view.read(cx).story, Story::Motion));
    let play = cx.debug_bounds("motion-play").unwrap();
    let back = cx.debug_bounds("motion-reverse").unwrap();
    assert!(back.bottom() <= px(540.));
    cx.simulate_click(play.center(), Modifiers::default());
    cx.update(|window, cx| {
        let clock = cx.background_executor().clone();
        clock.advance_clock(Duration::from_millis(60));
        window.simulate_next_frame(cx);
        let state = &view.read(cx).motion;
        assert!((0.1..1.).contains(&state.value.value(clock.now())));
    });
    cx.simulate_click(back.center(), Modifiers::default());
    cx.update(|window, cx| {
        let clock = cx.background_executor().clone();
        let state = &view.read(cx).motion;
        assert_eq!(state.value.target(), 0.);
        assert!((0.1..1.).contains(&state.value.value(clock.now())));
        clock.advance_clock(Duration::from_millis(300));
        window.simulate_next_frame(cx);
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        let now = cx.background_executor().now();
        let state = &view.read(cx).motion;
        assert_eq!(state.value.value(now), 0.);
        assert!(!state.value.is_active(now));
        assert_eq!(window.simulate_next_frame(cx), 0);
    });
}
