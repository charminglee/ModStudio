use super::*;

#[gpui::test]
fn running_game_retry_cancels_after_library_change(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    populate_library(&window, cx);
    window.edit(cx, |app, _, cx| {
        let config = &mut cx.global_mut::<Session>().config;
        config.backups_directory = "D:/Test/Backups".into();
        let game = std::sync::Arc::make_mut(&mut config.game);
        game.processes = vec![
            std::env::current_exe()
                .unwrap()
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned(),
        ];
        game.process_fragments.clear();
        app.pages.library.update(cx, |page, _| page.mods[0].installed = true);
        app.start_uninstall_mod("角色-组000-A".into(), cx);
        assert!(app.toast.as_ref().unwrap().retry.is_some());
        cx.global_mut::<Session>().config.backups_directory = "D:/Test/Other".into();
    });
    window.settle(cx);
    let toast = cx.debug_bounds("toast-dismiss").unwrap();
    let retry = cx.debug_bounds("toast-stop-game-retry").unwrap();
    let inset = cx.update(|_, cx| {
        let d = modstudio_ui_kit::theme::ThemeManager::current(cx).dimensions;
        d.gap * 2.0 + d.border
    });
    assert_eq!(toast.right() - retry.right(), inset);
    assert!(retry.top() > toast.top() && retry.bottom() < toast.bottom());
    cx.simulate_click(retry.center(), Modifiers::default());
    window.settle(cx);
    window.edit(cx, |app, _, cx| {
        assert!(cx.global::<Session>().busy_activity.is_none());
        assert_eq!(
            app.toast.as_ref().unwrap().message,
            "游戏或模组已变更，请重新操作。"
        );
    });
    assert!(cx.debug_bounds("toast-stop-game-retry").is_none());
    let retry = cx.debug_bounds("toast-retry").unwrap();
    window.edit(cx, |_, _, cx| {
        cx.global_mut::<Session>().config.backups_directory = "D:/Test/Backups".into();
    });
    cx.simulate_click(retry.center(), Modifiers::default());
    window.settle(cx);
    assert!(cx.debug_bounds("toast-stop-game-retry").is_some());
    assert!(cx.debug_bounds("toast-retry").is_none());
}

#[gpui::test]
fn batch_check_does_not_trigger_row_or_open_details(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    populate_library(&window, cx);
    for expected in [true, false] {
        let check = cx.debug_bounds("mod-check-角色-组000-A").unwrap();
        assert_eq!(check.size, size(px(22.0), px(22.0)));
        let edge = point(check.left() + px(1.0), check.center().y);
        cx.simulate_click(edge, Modifiers::default());
        cx.update(|_, c| {
            let library = window.app.read(c).pages.library.read(c);
            assert_eq!(library.selected_batch.contains("角色-组000-A"), expected);
            assert_eq!(library.batch_mode, expected);
            assert!(library.selected_mod_name.is_none());
        });
    }
}

#[gpui::test]
fn batch_buttons_stay_in_bounds_and_cancel_without_opening_a_row(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    cx.simulate_resize(size(px(940.), px(660.)));
    populate_library(&window, cx);
    let click = |id: &'static str, cx: &mut VisualTestContext| {
        let bounds = cx
            .debug_bounds(id)
            .unwrap_or_else(|| panic!("缺少按钮：{id}"));
        assert!(
            bounds.left() >= px(205.) && bounds.right() <= px(940.),
            "{id} {bounds:?}"
        );
        cx.simulate_click(bounds.center(), Modifiers::default());
        cx.run_until_parked();
    };
    click("mod-check-角色-组000-A", cx);
    click("batch-select-all", cx);
    click("batch-inv-trigger", cx);
    cx.update(|_, c| {
        let app = window.app.read(c);
        assert_eq!(app.pages.library.read(c).selected_batch.len(), 100);
        assert!(app.top_overlay == Some(Overlay::BatchMenu));
    });
    cx.simulate_keystrokes("escape");
    window.settle(cx);
    click("batch-cancel", cx);
    cx.update(|_, c| {
        let app = window.app.read(c);
        assert!(app.top_overlay.is_none());
        assert!(app.pages.library.read(c).selected_batch.is_empty());
        assert!(!app.pages.library.read(c).is_detail_open());
    });
}

#[gpui::test]
fn library_keeps_query_selection_and_scroll_when_revisited(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    populate_library(&window, cx);
    let library = cx.update(|_, c| window.app.read(c).pages.library.clone());
    window.edit(cx, |_, w, c| {
        library
            .read(c)
            .search_input
            .clone()
            .update(c, |input, c| input.set_value("组0", w, c));
    });
    let check = cx.debug_bounds("mod-check-角色-组000-A").unwrap();
    cx.simulate_click(check.center(), Modifiers::default());
    let row = cx.debug_bounds("mod-row-角色-组000-A").unwrap();
    cx.simulate_event(ScrollEvent {
        position: row.center(),
        delta: ScrollDelta::Lines(point(0., -30.)),
        ..Default::default()
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("mod-row-角色-组000-A").is_none());
    for page in [AppPage::Logs, AppPage::Mods, AppPage::Logs, AppPage::Mods] {
        window.edit(cx, |a, w, c| {
            a.dispatch(crate::app::navigation::AppIntent::Navigate(page), w, c)
        });
        cx.update(|_, c| {
            let app = window.app.read(c);
            assert_eq!(library, app.pages.library);
            let lib = library.read(c);
            assert_eq!(lib.search_input.read(c).value().as_str(), "组0");
            assert!(lib.selected_batch.contains("角色-组000-A"));
        });
        assert!(cx.debug_bounds("mod-row-角色-组000-A").is_none());
    }
}

#[gpui::test]
fn virtual_list_scrolls_and_filters(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    populate_library(&window, cx);
    cx.simulate_resize(size(px(1152.), px(800.)));
    cx.run_until_parked();
    let row = cx.debug_bounds("mod-row-角色-组000-A").unwrap();
    assert!(row.right() >= px(1152. - 22.), "{row:?}");
    assert!(cx.debug_bounds("mod-row-角色-组099-A").is_none());
    cx.simulate_event(ScrollEvent {
        position: row.center(),
        delta: ScrollDelta::Lines(point(0., -30.)),
        ..Default::default()
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("mod-row-角色-组000-A").is_none());
    window.edit(cx, |a, w, c| {
        a.pages
            .library
            .read(c)
            .search_input
            .clone()
            .update(c, |input, c| input.set_value("099", w, c))
    });
    assert!(cx.debug_bounds("mod-row-角色-组099-A").is_some());
}

#[gpui::test]
fn long_wheel_scroll_uses_estimated_heights_after_layout_and_resize(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    cx.simulate_resize(size(px(1152.), px(800.)));
    populate_library(&window, cx);
    window.settle(cx);
    for (start, expected) in [
        ("mod-row-角色-组000-A", "mod-row-角色-组013-A"),
        ("mod-row-角色-组013-A", "mod-row-角色-组025-A"),
    ] {
        let row = cx.debug_bounds(start).unwrap();
        cx.simulate_event(ScrollEvent {
            position: row.center(),
            delta: ScrollDelta::Pixels(point(px(0.), px(-1440.))),
            ..Default::default()
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds(expected).is_some());
        assert!(cx.debug_bounds("mod-row-角色-组099-A").is_none());
        cx.simulate_resize(size(px(1000.), px(800.)));
        window.settle(cx);
    }
}

#[gpui::test]
fn large_single_group_virtualizes_rows_and_preserves_rescan_anchor(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    cx.simulate_resize(size(px(1152.), px(800.)));
    populate_library(&window, cx);
    window.edit(cx, |app, _, c| {
        app.pages.library.update(c, |page, _| {
            let sample = page.mods[0].clone();
            page.mods = (0..5000)
                .map(|i| modstudio_mods::ModInfo {
                    name: format!("角色-同组-{i:04}"),
                    ..sample.clone()
                })
                .collect();
            page.mark_filter_changed();
        });
    });
    window.settle(cx);
    let first = cx.debug_bounds("mod-row-角色-同组-0000").unwrap();
    for id in ["mod-row-角色-同组-0100", "mod-row-角色-同组-4999"] {
        assert!(cx.debug_bounds(id).is_none());
    }
    cx.simulate_event(ScrollEvent {
        position: first.center(),
        delta: ScrollDelta::Pixels(point(px(0.), px(-620.))),
        ..Default::default()
    });
    cx.run_until_parked();
    let id = "mod-row-角色-同组-0011";
    let before = cx.debug_bounds(id).unwrap();
    assert!(cx.debug_bounds("mod-row-角色-同组-0000").is_none());
    window.edit(cx, |app, _, c| {
        app.pages.library.update(c, |page, _| {
            let mut inserted = page.mods[0].clone();
            inserted.name = "角色-同组-新增".into();
            page.mods.insert(0, inserted);
            page.mark_filter_changed();
        });
    });
    window.settle(cx);
    assert_eq!(cx.debug_bounds(id).unwrap().top(), before.top());
}

#[gpui::test]
fn context_menu_blocks_input_and_escape_closes_one_layer(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    populate_library(&window, cx);
    let row = cx.debug_bounds("mod-row-角色-组000-A").unwrap();
    cx.simulate_mouse_down(row.center(), MouseButton::Right, Modifiers::default());
    cx.simulate_mouse_up(row.center(), MouseButton::Right, Modifiers::default());
    cx.update(|_, c| {
        assert!(
            window
                .app
                .read(c)
                .pages
                .library
                .read(c)
                .is_context_menu_open()
        )
    });
    window.settle(cx);
    assert!(cx.debug_bounds("ctx-detail").is_some());
    assert!(cx.debug_bounds("ctx-source").is_none());
    window.take_hits(cx);
    let outside = point(px(32.), px(540.));
    cx.simulate_event(ScrollEvent {
        position: outside,
        delta: ScrollDelta::Lines(point(0., -1.)),
        ..Default::default()
    });
    cx.simulate_mouse_down(outside, MouseButton::Right, Modifiers::default());
    cx.simulate_mouse_up(outside, MouseButton::Right, Modifiers::default());
    cx.update(|_, c| {
        assert!(
            !window
                .app
                .read(c)
                .pages
                .library
                .read(c)
                .is_context_menu_open()
        )
    });
    assert_eq!(window.take_hits(cx), 0);
    window.edit(cx, |a, _, c| {
        a.pages.library.update(c, |page, c| {
            page.mods[0].source_url = Some("https://gamebanana.com/mods/123".into());
            page.open_context_menu(
                "角色-组000-A".into(),
                200.,
                160.,
                c.background_executor().now(),
            )
        })
    });
    window.settle(cx);
    let detail = cx.debug_bounds("ctx-detail").unwrap();
    let original = cx.debug_bounds("ctx-source").unwrap();
    assert!(detail.bottom() <= original.top());
    assert!(original.bottom() <= cx.debug_bounds("ctx-select").unwrap().top());
    cx.simulate_click(detail.center(), Modifiers::default());
    cx.update(|_, c| {
        assert_eq!(
            window
                .app
                .read(c)
                .pages
                .library
                .read(c)
                .selected_mod_name
                .as_deref(),
            Some("角色-组000-A")
        )
    });
    window.settle(cx);
    let rename = cx.debug_bounds("drawer-rename-mod").unwrap();
    let link = cx.debug_bounds("drawer-mod-source").unwrap();
    assert_eq!(link.size, rename.size);
    assert_eq!(link.top(), rename.top());
    assert!(link.left() >= rename.right());
    let more = cx.debug_bounds("d-act-more").unwrap();
    let source = cx.debug_bounds("d-act-open-ins").unwrap();
    let primary = cx.debug_bounds("d-act-primary").unwrap();
    assert_eq!(more.size, source.size);
    assert!(more.left() > source.right());
    assert_eq!(source.left(), primary.left());
    assert_eq!(more.right(), primary.right());
    cx.simulate_click(more.center(), Modifiers::default());
    window.settle(cx);
    let original = cx.debug_bounds("d-more-source").unwrap();
    assert!(original.bottom() < cx.debug_bounds("d-more-replace").unwrap().top());
    cx.update(|_, c| {
        assert!(
            window
                .app
                .read(c)
                .pages
                .library
                .read(c)
                .is_detail_more_open()
        )
    });
    cx.simulate_keystrokes("escape");
    cx.update(|_, c| {
        assert!(
            window.app.read(c).pages.library.read(c).is_detail_open()
                && !window
                    .app
                    .read(c)
                    .pages
                    .library
                    .read(c)
                    .is_detail_more_open()
        )
    });
}

#[gpui::test]
fn cancelling_second_install_choice_preserves_selection(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    window.edit(cx, |a, _, c| {
        use modstudio_mods::operations::{BatchInstall, InstallConflict, InstallScope};
        let names: Vec<_> = (0..5).map(|i| format!("角色-组{}-{i}", i / 2)).collect();
        a.pages.library.update(c, |page, _| {
            page.selected_batch = names.iter().cloned().collect()
        });
        a.install_batch(
            BatchInstall {
                conflicts: names
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .enumerate()
                    .map(|(idx, items)| InstallConflict {
                        category: "角色".into(),
                        group: format!("组{idx}"),
                        selected: None,
                        candidates: items.iter().map(|name| (name.clone(), false)).collect(),
                    })
                    .collect(),
                scope: InstallScope::Selected(names),
            },
            c,
        );
    });
    for selector in ["install-choice-1", "install-choice-next"] {
        let bounds = cx.debug_bounds(selector).unwrap();
        cx.simulate_click(bounds.center(), Modifiers::default());
        cx.run_until_parked();
    }
    window.edit(cx, |a, _, _| {
        let Some(ActiveModal::InstallChoice { request, selection }) = a.modal.active_mut() else {
            panic!()
        };
        assert_eq!(request.pending().unwrap().0, 1);
        assert_eq!(request.conflicts[0].selected.as_deref(), Some("角色-组0-1"));
        assert!(selection.is_none());
    });
    cx.simulate_keystrokes("escape");
    window.edit(cx, |a, _, c| {
        assert!(!a.modal.is_open() && c.global::<Session>().busy_activity.is_none());
        assert_eq!(a.pages.library.read(c).selected_batch.len(), 5);
    });
}
