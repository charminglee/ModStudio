use super::*;
use gpui::{ListOffset, Modifiers, TestAppContext, VisualTestContext, size};
use modstudio_ui_kit::theme::ThemeManager;

#[gpui::test]
fn newest_first_follow_and_pause_preserve_the_reading_anchor(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui::init(cx);
        ThemeManager::install(crate::themes::registry(), crate::themes::DEFAULT_THEME, cx).unwrap();
    });
    let history = cx.new(LogHistory::new);
    let (page, cx) = cx.add_window_view(|w, cx| {
        let mut page = LogsPage::new(history.clone(), w, cx);
        page.show(cx);
        page
    });
    cx.simulate_resize(size(px(1120.), px(580.)));
    cx.update(|w, cx| {
        page.read(cx)
            .search_input
            .clone()
            .update(cx, |input, cx| input.set_value("重复ABC", w, cx))
    });
    let append = |cx: &mut VisualTestContext, count| {
        cx.update(|_, cx| {
            history.update(cx, |h, cx| {
                for _ in 0..count {
                    h.push(
                        LogEntry {
                            timestamp: "12:00:00".into(),
                            level: LogLevel::Info,
                            message: "日志重复abc".into(),
                        },
                        cx,
                    );
                }
            })
        });
        cx.run_until_parked();
    };
    append(cx, 550);
    let list = cx.update(|_, cx| {
        let page = page.read(cx);
        assert_eq!(page.cached_visible.len(), 500);
        page.list_state.clone()
    });
    let clicked = |cx: &mut VisualTestContext| {
        let toggle = cx.debug_bounds("log-follow-toggle").unwrap();
        cx.simulate_click(toggle.center(), Modifiers::default());
        cx.run_until_parked();
    };
    let start = ListOffset {
        item_ix: 37,
        offset_in_item: px(3.0),
    };
    list.scroll_to(start);
    append(cx, 1);
    assert_eq!(list.logical_scroll_top(), ListOffset::default());
    clicked(cx);
    list.scroll_to(start);
    let previous = cx.update(|_, cx| page.read(cx).cached_visible[start.item_ix].clone());
    append(cx, 2);
    let offset = list.logical_scroll_top();
    assert_eq!(offset.item_ix, 39);
    assert_eq!(offset.offset_in_item, px(3.));
    cx.update(|_, cx| {
        assert!(Rc::ptr_eq(
            &previous,
            &page.read(cx).cached_visible[offset.item_ix]
        ))
    });
    clicked(cx);
    assert_eq!(list.logical_scroll_top(), ListOffset::default());
}
