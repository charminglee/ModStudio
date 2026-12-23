use super::*;
use crate::app::Story;
use gpui::{TestAppContext, VisualTestContext};
use modstudio_ui_kit::theme::ThemeManager;

fn click(cx: &mut VisualTestContext, id: &'static str) {
    let bounds = cx
        .debug_bounds(id)
        .unwrap_or_else(|| panic!("缺少控件：{id}"));
    cx.simulate_click(bounds.center(), Default::default());
    cx.run_until_parked();
}

#[gpui::test]
fn inspector_updates_preview_and_preserves_state_across_stories(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui::init(cx);
        ThemeManager::install(crate::themes::registry(), crate::themes::DEFAULT_THEME, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|_, _| Gallery::default());
    cx.run_until_parked();
    click(cx, "nav-1");
    assert!(cx.debug_bounds("regular-0").is_some());
    assert!(cx.debug_bounds("toggle-off").is_some());
    assert!(cx.debug_bounds("toggle-on").is_some());
    let inset = |cx: &mut VisualTestContext| {
        let button = cx.debug_bounds("toggle-matrix").unwrap();
        let arrow = cx.debug_bounds("toggle-matrix-arrow").unwrap();
        button.right() - arrow.right()
    };
    let expanded = inset(cx);
    click(cx, "toggle-matrix");
    assert!(cx.debug_bounds("regular-0").is_none());
    assert!(cx.debug_bounds("toggle-on").is_none());
    assert_eq!(inset(cx), expanded);
    click(cx, "toggle-matrix");
    assert!(cx.debug_bounds("regular-0").is_some());
    assert!(cx.debug_bounds("toggle-on").is_some());
    click(cx, "variant-3");
    click(cx, "apply");
    cx.update(|_, cx| assert_eq!(view.read(cx).button.variant, ButtonVariant::Inverse));
    click(cx, "variant-2");
    click(cx, "size-0");
    click(cx, "apply");
    click(cx, "state-3");
    click(cx, "apply");
    click(cx, "state-1");
    click(cx, "apply");
    click(cx, "state-2");
    click(cx, "apply");
    click(cx, "nav-2");
    click(cx, "paint-2");
    cx.update(|_, cx| {
        assert_eq!(view.read(cx).story, Story::Category);
        assert_eq!(
            ThemeManager::current(cx).colors.accent,
            gpui::rgb(0xce3e35).into()
        );
    });
    click(cx, "nav-1");
    cx.update(|_, cx| {
        let inspector = &view.read(cx).button;
        assert_eq!(inspector.variant, ButtonVariant::Danger);
        assert_eq!(inspector.size, ButtonSize::Small);
        assert_eq!(inspector.state, State::Loading);
        assert_eq!(inspector.clicks, 3);
    });
}
