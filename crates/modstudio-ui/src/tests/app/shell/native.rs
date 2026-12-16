use super::*;

#[gpui::test]
fn file_picker_checks_before_opening_and_releases_on_cancel(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    window.edit(cx, |a, w, c| {
        Session::run_file_dialog(w, c, || async { None::<()> }, |_, _, _, _| panic!());
        a.pages.library.update(c, |_, c| {
            Session::run_file_dialog(
                w,
                c,
                || -> std::future::Ready<Option<()>> { panic!("第二个对话框不应创建") },
                |_, _, _, _| panic!(),
            );
        });
    });
    window.edit(cx, |_, w, c| {
        Session::run_file_dialog(
            w,
            c,
            || async { Some(AppPage::Logs) },
            |app, page, _, _| app.active_page = page,
        );
    });
    cx.update(|_, c| assert_eq!(window.app.read(c).active_page, AppPage::Logs));
}

#[gpui::test]
fn entering_a_page_retries_only_its_own_webview(cx: &mut gpui::TestAppContext) {
    use crate::app::navigation::AppIntent;
    use crate::integrations::webview::WebViewSlot;
    let (window, cx) = TestWindow::open(cx);
    window.edit(cx, |a, w, c| {
        a.webview_building = true;
        let workbench = a.workbench_page(w, c);
        workbench.update(c, |p, _| {
            p.model_webview = WebViewSlot::Failed("模型启动失败".into())
        });
        a.ayakamods_webview = WebViewSlot::Failed("社区启动失败".into());
        a.dispatch(AppIntent::Navigate(AppPage::AyakaMods), w, c);
        assert!(matches!(a.ayakamods_webview, WebViewSlot::Empty));
        assert!(matches!(
            workbench.read(c).model_webview,
            WebViewSlot::Failed(_)
        ));
        a.ayakamods_webview = WebViewSlot::Failed("再次失败".into());
        a.dispatch(AppIntent::Navigate(AppPage::Workbench), w, c);
        assert!(matches!(a.ayakamods_webview, WebViewSlot::Failed(_)));
        assert!(matches!(
            workbench.read(c).model_webview,
            WebViewSlot::Empty
        ));
    });
}
