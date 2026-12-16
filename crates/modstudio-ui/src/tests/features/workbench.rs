use super::*;
use std::time::Duration;

#[gpui::test]
fn inactive_tabs_and_hidden_pages_do_not_drive_motion(cx: &mut gpui::TestAppContext) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    cx.update(|cx| {
        gpui::init(cx);
        Session::start(runtime.handle().clone(), cx);
    });
    let (page, cx) =
        cx.add_window_view(|window, cx| WorkbenchPage::new(WorkbenchSubTab::Projects, window, cx));
    cx.update(|_, cx| {
        page.update(cx, |page, cx| {
            assert!(page.spine.renderer.is_none());
            page.show(cx);
            let now = cx.background_executor().now() + Duration::from_secs(5);
            assert!(!page.advance_motion(now));
            page.assets.trigger_preview_enter(now, cx);
            assert!(!page.advance_motion(now));
            page.tab = WorkbenchSubTab::Assets;
            assert!(page.advance_motion(now));
            page.hide();
            assert!(!page.advance_motion(now));
            page.show(cx);
            assert!(!page.advance_motion(now + Duration::from_secs(1)));
            assert!(page.spine.renderer.is_none());
        })
    });
}
