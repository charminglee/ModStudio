use std::time::Duration;

use super::*;
use gpui::{TestAppContext, VisualTestContext};
use modstudio_ui_kit::theme::ThemeManager;

#[gpui::test]
fn dropdown_story_updates_both_previews(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui::init(cx);
        ThemeManager::install(crate::themes::registry(), crate::themes::DEFAULT_THEME, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|_, _| Gallery::default());
    cx.run_until_parked();
    let click = |id: &'static str, cx: &mut VisualTestContext| {
        let bounds = cx
            .debug_bounds(id)
            .unwrap_or_else(|| panic!("缺少控件：{id}"));
        cx.simulate_click(bounds.center(), Default::default());
        cx.run_until_parked();
    };
    let settle = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| cx.background_executor().clone())
            .advance_clock(Duration::from_secs(1));
        cx.update(|_, cx| view.update(cx, |_, cx| cx.notify()));
        cx.run_until_parked();
    };
    click("nav-7", cx);
    click("sort-trigger", cx);
    settle(cx);
    assert!(cx.debug_bounds("sort-0-icon").is_some());
    assert!(cx.debug_bounds("sort-0-dot").is_some());
    click("sort-1-icon", cx);
    settle(cx);
    assert!(cx.debug_bounds("sort-options").is_none());
    click("columns-trigger", cx);
    settle(cx);
    assert!(cx.debug_bounds("column-0-icon").is_none());
    click("column-0", cx);
    click("column-2", cx);
    assert!(cx.debug_bounds("column-0-check").is_some());
    assert!(cx.debug_bounds("column-2-check").is_some());
    cx.update(|_, cx| {
        let story = &view.read(cx).dropdown;
        assert_eq!(story.sort, 1);
        assert_eq!(story.fields, [0, 2]);
    });
}

#[gpui::test]
fn context_menu_scrolls_to_last_item_in_short_window(cx: &mut TestAppContext) {
    use gpui::{ScrollDelta, ScrollEvent, ScrollSource, TouchPhase, point, px, size};

    cx.update(|cx| {
        gpui::init(cx);
        ThemeManager::install(crate::themes::registry(), crate::themes::DEFAULT_THEME, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|_, _| Gallery::default());
    cx.run_until_parked();
    let nav = cx.debug_bounds("nav-7").unwrap().center();
    cx.simulate_click(nav, Default::default());
    cx.run_until_parked();
    cx.simulate_resize(size(px(1280.), px(540.)));
    cx.run_until_parked();
    let target = cx.debug_bounds("preview-target").unwrap().center();
    cx.simulate_mouse_down(target, MouseButton::Right, Default::default());
    cx.simulate_mouse_up(target, MouseButton::Right, Default::default());
    cx.run_until_parked();
    let menu = cx.debug_bounds("preview-menu").unwrap();
    cx.update(|window, cx| {
        let shadow = ThemeManager::current(cx).elevation.menu_shadow;
        assert!(
            window
                .painted_quads()
                .iter()
                .any(|quad| quad.background.as_solid() == Some(shadow))
        );
    });
    assert!(cx.debug_bounds("preview-item-24").unwrap().bottom() > menu.bottom());
    cx.simulate_event(ScrollEvent {
        position: menu.center(),
        delta: ScrollDelta::Pixels(point(px(0.), px(-1200.))),
        modifiers: Default::default(),
        touch_phase: TouchPhase::Moved,
        source: ScrollSource::Pointer,
    });
    cx.run_until_parked();
    let last = cx.debug_bounds("preview-item-24").unwrap();
    assert!(last.bottom() <= menu.bottom());
    cx.simulate_click(last.center(), Default::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("preview-menu").is_none());
    cx.update(|_, cx| assert_eq!(view.read(cx).dropdown.selected, Some(24)));
}
