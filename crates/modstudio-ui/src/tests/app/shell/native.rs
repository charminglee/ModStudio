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

#[gpui::test]
fn file_drop_filters_unsupported_formats_and_closes_overlay_on_submit_or_exit(
    cx: &mut gpui::TestAppContext,
) {
    use std::fs;
    use std::path::PathBuf;

    use gpui::{ExternalPaths, FileDropEvent};

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../.tmp")
        .join(format!("file-drop-{}", uuid::Uuid::new_v4()));
    let folder = root.join("测试模组目录");
    let archive_zip = root.join("测试模组.zip");
    let archive_rar = root.join("测试模组.rar");
    let archive_7z = root.join("测试模组.7Z");
    let invalid = root.join("说明.txt");
    fs::create_dir_all(&folder).unwrap();
    fs::write(&archive_zip, b"zip").unwrap();
    fs::write(&archive_rar, b"rar").unwrap();
    fs::write(&archive_7z, b"7z").unwrap();
    fs::write(&invalid, b"note").unwrap();

    let (window, cx) = TestWindow::open(cx);
    window.edit(cx, |_, _, c| {
        let config = &mut c.global_mut::<Session>().config;
        config.backups_directory = root.join("备份").display().to_string();
        assert!(config.library_ready());
    });
    let pos = point(px(320.), px(240.));

    // 非指定格式拖入与松开不显示浮窗，也不弹出导入弹窗或错误提示。
    cx.simulate_event(FileDropEvent::Entered {
        position: pos,
        paths:    ExternalPaths([invalid.clone()].into_iter().collect()),
    });
    cx.run_until_parked();
    cx.update(|_, c| {
        let app = window.app.read(c);
        assert!(!app.drag_overlay.is_open());
        assert!(!app.drag_overlay.is_mounted());
    });
    cx.simulate_event(FileDropEvent::Submit { position: pos });
    window.settle(cx);
    cx.update(|_, c| {
        let app = window.app.read(c);
        assert!(!app.drag_overlay.is_mounted());
        assert!(!app.modal.is_mounted());
        assert!(app.toast.is_none());
    });

    // 支持格式拖入显示浮窗；拖出窗口时即使浮窗遮挡底层也应关闭。
    for path in [&folder, &archive_zip, &archive_rar] {
        cx.simulate_event(FileDropEvent::Entered {
            position: pos,
            paths:    ExternalPaths([path.clone()].into_iter().collect()),
        });
        cx.run_until_parked();
        cx.update(|_, c| assert!(window.app.read(c).drag_overlay.is_open()));
        cx.simulate_event(FileDropEvent::Exited);
        cx.run_until_parked();
        cx.update(|_, c| assert!(!window.app.read(c).drag_overlay.is_open()));
        window.settle(cx);
        cx.update(|_, c| assert!(!window.app.read(c).drag_overlay.is_mounted()));
    }

    // 键盘输入后（keyboard 模态）混合拖入并松开，浮窗关闭且仅导入受支持文件。
    cx.simulate_keystrokes("down");
    cx.simulate_event(FileDropEvent::Entered {
        position: pos,
        paths:    ExternalPaths([invalid.clone(), archive_7z.clone()].into_iter().collect()),
    });
    cx.run_until_parked();
    cx.update(|_, c| assert!(window.app.read(c).drag_overlay.is_open()));
    cx.simulate_event(FileDropEvent::Pending { position: pos });
    cx.run_until_parked();
    cx.simulate_event(FileDropEvent::Submit { position: pos });
    cx.run_until_parked();
    window.edit(cx, |app, _, _| {
        assert!(!app.drag_overlay.is_open());
        assert!(matches!(
            app.modal.active_mut(),
            Some(ActiveModal::ImportItem {
                source,
                is_folder: false,
                remaining,
                ..
            }) if *source == archive_7z && remaining.is_empty()
        ));
    });
    window.settle(cx);
    cx.update(|_, c| assert!(!window.app.read(c).drag_overlay.is_mounted()));

    // 已有模态弹窗时拖入支持格式不应弹出拖放浮窗。
    cx.simulate_event(FileDropEvent::Entered {
        position: pos,
        paths:    ExternalPaths([folder.clone()].into_iter().collect()),
    });
    cx.run_until_parked();
    cx.update(|_, c| assert!(!window.app.read(c).drag_overlay.is_open()));
    cx.simulate_event(FileDropEvent::Exited);
    cx.run_until_parked();

    fs::remove_dir_all(root).unwrap();
}
