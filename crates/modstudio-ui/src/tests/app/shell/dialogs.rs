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
    cx.update(|w, c| {
        assert!(
            window
                .app
                .read(c)
                .modal
                .text_input
                .focus_handle(c)
                .is_focused(w)
        )
    });
    for key in ["tab", "shift-tab", "f9"] {
        cx.simulate_keystrokes(key);
        cx.update(|w, c| {
            assert!(
                window.app.read(c).overlay_focus.contains_focused(w, c)
                    && !window.app.read(c).chrome_hidden
            )
        });
    }
    simulate_pointer_input(cx);
    assert_eq!(window.take_hits(cx), 0);
    cx.simulate_keystrokes("escape");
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
    cx.simulate_keystrokes("escape");
    simulate_pointer_input(cx);
    assert_eq!(window.take_hits(cx), 0);
    cx.update(|_, c| assert!(window.app.read(c).modal.is_open()));
    window.edit(cx, |a, _, c| a.modal.close(c.background_executor().now()));
    simulate_pointer_input(cx);
    assert_eq!(window.take_hits(cx), 0);
}
