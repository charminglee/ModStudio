use nyui::gpui;

use super::*;

fn simulate_pointer_input(cx: &mut VisualTestContext) {
    let p = point(px(32.), px(90.));
    let mods = Modifiers::default();
    cx.simulate_event(ScrollEvent {
        position: p,
        delta: ScrollDelta::Lines(point(0., -1.)),
        ..Default::default()
    });
    cx.simulate_mouse_down(p, MouseButton::Right, mods);
    cx.simulate_mouse_up(p, MouseButton::Right, mods);
    cx.simulate_click(p, mods);
}

#[gpui::test]
fn rename_traps_input_and_restores_focus(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    simulate_pointer_input(cx);
    assert_eq!(window.take_hits(cx), 5);
    window.edit(cx, |a, w, c| {
        w.focus(&a.pages.library.read(c).search_input.focus_handle(c), c)
    });
    window.edit(cx, |a, w, c| {
        a.open_modal_with_text(
            ActiveModal::RenameMod {
                mod_name: "abc".into(),
            },
            "abc",
            w,
            c,
        )
    });
    cx.update(|w, c| assert!(window.app.read(c).modal.text_input.focus_handle(c).is_focused(w)));
    for key in ["tab", "shift-tab", "f9"] {
        cx.simulate_keystrokes(key);
        cx.update(|w, c| {
            assert!(
                window.app.read(c).overlay_focus.contains_focused(w, c)
                    && !window.app.read(c).chrome_hidden
            )
        });
    }
    let panel = cx.debug_bounds("modal-rename-mod").unwrap();
    cx.simulate_click(panel.origin + point(px(12.), px(12.)), Modifiers::default());
    cx.update(|_, c| assert!(window.app.read(c).modal.is_open()));
    simulate_pointer_input(cx);
    assert_eq!(window.take_hits(cx), 0);
    cx.update(|_, c| assert!(!window.app.read(c).modal.is_open()));
    window.settle(cx);
    cx.update(|w, c| {
        assert!(
            window
                .app
                .read(c)
                .pages
                .library
                .read(c)
                .search_input
                .focus_handle(c)
                .is_focused(w)
        )
    });
}

#[gpui::test]
fn enter_respects_a_focused_cancel_button(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    window.edit(cx, |app, w, c| {
        app.open_modal_with_text(
            ActiveModal::RenameMod {
                mod_name: "原名".into(),
            },
            "",
            w,
            c,
        );
    });
    cx.simulate_keystrokes("tab enter");
    cx.simulate_event(gpui::KeyUpEvent {
        keystroke: gpui::Keystroke::parse("enter").unwrap(),
    });
    cx.update(|_, c| assert!(!window.app.read(c).modal.is_open()));
}

#[gpui::test]
fn download_dialog_preserves_typography_and_keeps_actions_visible_in_both_themes(cx: &mut gpui::TestAppContext) {
    use modstudio_community::GameBananaFile;
    use nyui::theme::ThemeManager;

    use crate::features::community::DownloadFile;
    use crate::features::library::BusyActivity;

    let (window, cx) = TestWindow::open(cx);
    cx.simulate_resize(size(px(640.), px(340.)));
    window.edit(cx, |app, w, c| {
        c.set_reduce_motion(true);
        let file = GameBananaFile {
            name: format!("{}.zip", "角色服装与配件高清材质包".repeat(6)),
            size_bytes: 25_060_966,
            ..Default::default()
        };
        app.open_modal_with_text(
            ActiveModal::CommunityDownload {
                file:         DownloadFile::gamebanana(&Default::default(), &file),
                auto_install: false,
            },
            "示例角色-新装",
            w,
            c,
        );
        c.global_mut::<Session>().busy_activity = Some(BusyActivity {
            message: "正在安装模组".into(),
            percent: None,
        });
    });
    window.settle(cx);
    for theme in ["NTE", "SP"] {
        window.edit(cx, |_, _, c| ThemeManager::switch_to(&theme.into(), c).unwrap());
        let title = cx.debug_bounds("modal-download-title").unwrap();
        let subtitle = cx.debug_bounds("modal-download-subtitle").unwrap();
        let notice = cx.debug_bounds("modal-download-notice").unwrap();
        let content = cx.debug_bounds("modal-download-content").unwrap();
        let confirm = cx.debug_bounds("modal-community-dl-confirm").unwrap();
        let panel = cx.debug_bounds("modal-download").unwrap();
        assert_eq!(title.size.height, px(39.));
        assert_eq!(subtitle.size.height, px(23.) * 3.);
        assert_eq!(notice.size.height, px(20.));
        assert!(title.bottom() < subtitle.top());
        assert!(content.bottom() < confirm.top() && confirm.bottom() < panel.bottom());
        cx.simulate_event(ScrollEvent {
            position: content.center(),
            delta: ScrollDelta::Pixels(point(px(0.), px(-400.))),
            ..Default::default()
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("modal-download-notice").unwrap().bottom() <= content.bottom());
        assert_eq!(cx.debug_bounds("modal-community-dl-confirm").unwrap(), confirm);
    }
}

#[gpui::test]
fn import_switch_inverts_keep_archive_and_preserves_the_name(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    window.edit(cx, |a, w, c| {
        a.open_modal_with_text(
            ActiveModal::ImportItem {
                source: "sample.zip".into(),
                is_folder: false,
                keep_archive: true,
                remaining: Default::default(),
            },
            "测试名称",
            w,
            c,
        );
    });
    let input = cx.update(|_, c| window.app.read(c).modal.text_input.entity_id());
    let field = cx
        .debug_bounds(format!("text-input-{input}").leak())
        .unwrap();
    assert_eq!(field.size.height, px(38.0));
    assert!(field.size.width > px(300.0));
    for expected in [false, true] {
        let bounds = cx.debug_bounds("modal-toggle-keep").unwrap();
        assert_eq!(bounds.size, size(px(36.0), px(20.0)));
        cx.simulate_click(bounds.center(), Modifiers::default());
        window.edit(cx, |a, _, c| {
            let modal = &mut a.modal;
            let Some(ActiveModal::ImportItem { keep_archive, .. }) = modal.active_mut() else {
                panic!("导入弹窗已关闭");
            };
            assert_eq!(*keep_archive, expected);
            assert_eq!(modal.text_input.read(c).value().as_ref(), "测试名称");
        });
    }
}

#[gpui::test]
fn cache_check_and_label_each_toggle_once_until_locked(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    window.edit(cx, |a, _, c| {
        a.modal.open(
            ActiveModal::ClearCache {
                selection: vec![],
                clearing: false,
            },
            c.background_executor().now(),
        );
    });
    let check = cx.debug_bounds("modal-cache-check-0").unwrap().center();
    let row = cx.debug_bounds("modal-cache-item-0").unwrap().center();
    for (at, expected) in [(check, 1), (row, 0), (check, 0), (row, 0)] {
        cx.simulate_click(at, Modifiers::default());
        window.edit(cx, |a, _, _| {
            let Some(ActiveModal::ClearCache {
                selection,
                clearing,
            }) = a.modal.active_mut()
            else {
                panic!("清缓存弹窗已关闭");
            };
            assert_eq!(selection.len(), expected);
            if expected == 0 {
                *clearing = true;
            }
        });
    }
}

fn press_back(cx: &mut VisualTestContext) {
    let button = MouseButton::Navigate(gpui::NavigationDirection::Back);
    let position = point(px(640.), px(400.));
    cx.simulate_mouse_down(position, button, Modifiers::default());
    cx.simulate_mouse_up(position, button, Modifiers::default());
    cx.run_until_parked();
}

#[gpui::test]
fn back_dismisses_dialog_then_drawer_before_navigating(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    populate_library(&window, cx);
    window.edit(cx, |app, w, c| {
        app.switch_page(AppPage::Logs, w, c);
        app.switch_page(AppPage::Mods, w, c);
        app.pages.library.update(c, |page, c| {
            page.open_detail("角色-组000-A".into(), c.background_executor().now(), c);
        });
    });
    window.settle(cx);
    let rename = cx.debug_bounds("drawer-rename-mod").unwrap();
    cx.simulate_click(rename.center(), Modifiers::default());
    window.settle(cx);
    cx.update(|_, c| assert!(window.app.read(c).modal.is_open()));
    press_back(cx);
    press_back(cx);
    window.settle(cx);
    cx.update(|_, c| {
        let app = window.app.read(c);
        assert!(!app.modal.is_mounted());
        assert!(app.pages.library.read(c).is_detail_open());
    });
    press_back(cx);
    press_back(cx);
    window.settle(cx);
    cx.update(|_, c| {
        let app = window.app.read(c);
        assert!(app.top_overlay.is_none());
        assert_eq!(app.active_page, AppPage::Mods);
    });
    press_back(cx);
    cx.update(|_, c| assert_eq!(window.app.read(c).active_page, AppPage::Logs));
}

#[gpui::test]
fn back_closes_download_drawer_without_leaving_community(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    window.edit(cx, |app, w, c| {
        app.webview_building = true;
        app.switch_page(AppPage::AyakaMods, w, c);
        app.community_page(w, c).update(c, |page, c| page.open_drawer(c.background_executor().now()));
    });
    window.settle(cx);
    cx.update(|_, c| assert!(window.app.read(c).top_overlay == Some(Overlay::Downloads)));
    press_back(cx);
    window.settle(cx);
    cx.update(|_, c| {
        let app = window.app.read(c);
        assert!(app.top_overlay.is_none());
        assert_eq!(app.active_page, AppPage::AyakaMods);
    });
}

#[gpui::test]
fn locked_and_exiting_dialogs_block_input(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    window.edit(cx, |a, _, c| {
        a.modal.open(
            ActiveModal::ClearCache {
                selection: vec![],
                clearing: true,
            },
            c.background_executor().now(),
        )
    });
    press_back(cx);
    cx.simulate_keystrokes("enter escape");
    simulate_pointer_input(cx);
    assert_eq!(window.take_hits(cx), 0);
    cx.update(|_, c| assert!(window.app.read(c).modal.is_open()));
    window.edit(cx, |a, _, c| a.modal.close(c.background_executor().now()));
    simulate_pointer_input(cx);
    assert_eq!(window.take_hits(cx), 0);
}
