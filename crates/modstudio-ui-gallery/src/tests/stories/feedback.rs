use super::*;
use crate::app::Story;
use gpui::{TestAppContext, size};
use modstudio_ui_kit::theme::ThemeManager;

#[gpui::test]
fn actions_remain_visible_and_obey_busy_state_at_minimum_size(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui::init(cx);
        ThemeManager::install(crate::themes::registry(), crate::themes::DEFAULT_THEME, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|_, _| Gallery {
        story: Story::Feedback,
        ..Default::default()
    });
    cx.update(|window, _| window.activate_window());
    cx.simulate_resize(size(px(840.0), px(540.0)));
    cx.run_until_parked();
    for id in [
        "处理中",
        "feedback-save",
        "feedback-cancel",
        "长文本",
        "feedback-save",
        "feedback-toast",
        "feedback-reset",
    ] {
        assert!(cx.debug_bounds("feedback-inline").is_some());
        let bounds = cx
            .debug_bounds(id)
            .unwrap_or_else(|| panic!("缺少控件：{id}"));
        assert!(bounds.bottom() <= px(540.0), "控件超出窗口：{id}");
        cx.simulate_click(bounds.center(), Default::default());
        cx.run_until_parked();
        if id == "feedback-toast" {
            cx.update(|_, cx| cx.background_executor().clone())
                .advance_clock(std::time::Duration::from_millis(300));
            cx.update(|window, cx| window.simulate_next_frame(cx));
            cx.run_until_parked();
        }
        cx.update(|_, cx| {
            let state = &view.read(cx).feedback;
            if state.status == Status::Busy {
                assert!(!state.closed);
            }
            if id == "feedback-toast" {
                assert!(state.closed && state.dismissed);
            }
            if id == "feedback-reset" {
                assert!(!state.closed && !state.dismissed);
            }
        });
    }
}
