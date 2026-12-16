use super::*;
use crate::app::Story;
use gpui::{Modifiers, MouseButton, TestAppContext, point, size};
use modstudio_ui_kit::theme::{NTE, ThemeManager, ThemeRegistry};

#[gpui::test]
fn last_menu_entry_and_layout_reset_at_minimum_size(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui::init(cx);
        ThemeManager::install(ThemeRegistry::builtins(), NTE, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|_, _| Gallery::default());
    cx.simulate_resize(size(px(840.0), px(540.0)));
    cx.run_until_parked();
    let last = cx.debug_bounds("nav-5").unwrap();
    assert_eq!(last.size.height, px(44.0));
    let mods = Modifiers::default();
    cx.simulate_click(last.center(), mods);
    cx.run_until_parked();
    cx.update(|_, cx| assert_eq!(view.read(cx).story, Story::Split));
    let reset = cx.debug_bounds("reset-split").unwrap();
    let area = cx.debug_bounds("workspace").unwrap();
    let divider =
        cx.update(|_, cx| view.read(cx).split.left + ThemeManager::current(cx).dimensions.gap);
    let origin = point(area.left() + divider, area.center().y);
    let end = origin + point(px(44.0), px(0.0));
    cx.simulate_mouse_down(origin, MouseButton::Left, mods);
    cx.simulate_mouse_move(end, MouseButton::Left, mods);
    cx.simulate_mouse_up(end, MouseButton::Left, mods);
    cx.run_until_parked();
    cx.update(|_, cx| assert_eq!(view.read(cx).split.left, px(224.0)));
    cx.simulate_click(reset.center(), mods);
    cx.update(|_, cx| assert_eq!(view.read(cx).split.left, SplitStory::default().left));
}
