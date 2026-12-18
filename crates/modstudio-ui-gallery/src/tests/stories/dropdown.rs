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
    click("nav-7", cx);
    click("sort-trigger", cx);
    assert!(cx.debug_bounds("sort-0-icon").is_some());
    assert!(cx.debug_bounds("sort-0-dot").is_some());
    click("sort-1-icon", cx);
    assert!(cx.debug_bounds("sort-options").is_none());
    click("columns-trigger", cx);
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
