use nyui::gpui;
use nyui::gpui::NavigationDirection::{Back, Forward};

use super::*;

#[gpui::test]
fn side_buttons_follow_settings_and_workbench_sidebars(cx: &mut gpui::TestAppContext) {
    use crate::features::workbench::WorkbenchSubTab;

    let (window, cx) = TestWindow::open(cx);
    cx.simulate_resize(size(px(1280.), px(800.)));
    window.edit(cx, |app, w, c| app.switch_page(AppPage::Settings, w, c));
    window.settle(cx);
    let click = |cx: &mut VisualTestContext, id: &'static str| {
        let position = cx.debug_bounds(id).unwrap().center();
        cx.simulate_click(position, Modifiers::default());
        window.settle(cx);
    };
    let navigate = |cx: &mut VisualTestContext, direction| {
        let button = MouseButton::Navigate(direction);
        let position = cx.debug_bounds("sidebar").unwrap().center();
        cx.simulate_mouse_down(position, button, Modifiers::default());
        cx.simulate_mouse_up(position, button, Modifiers::default());
        window.settle(cx);
    };
    let settings = |cx: &mut VisualTestContext, expected| {
        cx.update(|_, c| {
            let app = window.app.read(c);
            assert_eq!(app.active_page, AppPage::Settings);
            assert_eq!(app.pages.settings.as_ref().unwrap().read(c).section, expected);
        });
    };
    let workbench = |cx: &mut VisualTestContext, expected| {
        cx.update(|_, c| {
            let app = window.app.read(c);
            assert_eq!(app.active_page, AppPage::Workbench);
            assert_eq!(app.pages.workbench.as_ref().unwrap().read(c).tab, expected);
        });
    };
    for id in ["set-nav-preferences", "set-nav-community", "set-nav-advanced"] {
        click(cx, id);
    }
    settings(cx, SettingsSection::Advanced);
    click(cx, "nav-wb");
    click(cx, "wb-nav-spine");
    click(cx, "wb-nav-projects");
    click(cx, "wb-nav-projects");
    workbench(cx, WorkbenchSubTab::Projects);
    for tab in [WorkbenchSubTab::Spine, WorkbenchSubTab::Assets] {
        navigate(cx, Back);
        workbench(cx, tab);
    }
    navigate(cx, Back);
    settings(cx, SettingsSection::Advanced);
    for tab in [WorkbenchSubTab::Assets, WorkbenchSubTab::Spine, WorkbenchSubTab::Projects] {
        navigate(cx, Forward);
        workbench(cx, tab);
    }
    navigate(cx, Back);
    navigate(cx, Back);
    for section in [
        SettingsSection::Advanced,
        SettingsSection::Community,
        SettingsSection::Preferences,
        SettingsSection::General,
    ] {
        navigate(cx, Back);
        settings(cx, section);
    }
    navigate(cx, Forward);
    settings(cx, SettingsSection::Preferences);
    click(cx, "set-nav-preferences");
    navigate(cx, Forward);
    settings(cx, SettingsSection::Community);
    click(cx, "set-nav-general");
    navigate(cx, Forward);
    settings(cx, SettingsSection::General);
    navigate(cx, Back);
    settings(cx, SettingsSection::Community);
}

#[gpui::test]
fn side_buttons_restore_character_selection_across_pages(cx: &mut gpui::TestAppContext) {
    use modstudio_core::config::{AppConfigData, AppConfigPatch, GameRules, update_config};
    use modstudio_mods::logic::{ALL_CATEGORY, OTHER_CATEGORY};

    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../.tmp")
        .join(format!("category-navigation-{}", std::process::id()));
    let games = GameRules::discover(&root).unwrap();
    let config = AppConfigData::load(&root.join("config.ini"), &games).unwrap();
    let config = update_config(
        &config,
        AppConfigPatch {
            categories: Some(vec!["角色甲".into(), "角色乙".into()]),
            ..Default::default()
        },
    )
    .unwrap();
    let (window, cx) = TestWindow::open(cx);
    cx.simulate_resize(size(px(1280.), px(800.)));
    window.edit(cx, |app, _, c| {
        c.global_mut::<Session>().config = config;
        app.pages.library.update(c, |page, _| page.selected_category = ALL_CATEGORY.into());
    });
    window.settle(cx);
    let click = |cx: &mut VisualTestContext, id: &'static str| {
        let center = cx.debug_bounds(id).unwrap().center();
        cx.simulate_click(center, Modifiers::default());
        window.settle(cx);
    };
    let navigate = |cx: &mut VisualTestContext, direction, expected| {
        let button = MouseButton::Navigate(direction);
        let position = point(px(80.), px(220.));
        cx.simulate_mouse_down(position, button, Modifiers::default());
        cx.simulate_mouse_up(position, button, Modifiers::default());
        window.settle(cx);
        cx.update(|_, c| {
            let app = window.app.read(c);
            assert_eq!(app.active_page, AppPage::Mods);
            assert_eq!(app.pages.library.read(c).selected_category, expected);
            assert_eq!(Session::config(c).last_category, expected);
        });
    };
    click(cx, "cat-item-角色甲");
    click(cx, "cat-item-角色乙");
    click(cx, "cat-item-角色乙");
    window.edit(cx, |app, w, c| app.switch_page(AppPage::Logs, w, c));
    navigate(cx, Back, "角色乙");
    navigate(cx, Back, "角色甲");
    navigate(cx, Back, ALL_CATEGORY);
    navigate(cx, Forward, "角色甲");
    click(cx, "cat-footer-other");
    navigate(cx, Forward, OTHER_CATEGORY);
    navigate(cx, Back, "角色甲");
    navigate(cx, Forward, OTHER_CATEGORY);
    window.edit(cx, |_, _, c| {
        c.global_mut::<Session>()
            .config
            .categories
            .retain(|name| name != "角色甲");
    });
    navigate(cx, Back, ALL_CATEGORY);
    navigate(cx, Forward, OTHER_CATEGORY);
}

#[gpui::test]
fn side_buttons_follow_page_history_and_discard_forward_branch(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    cx.simulate_resize(size(px(1280.), px(800.)));
    window.settle(cx);
    let navigate = |cx: &mut VisualTestContext, direction, position, expected| {
        let button = MouseButton::Navigate(direction);
        cx.simulate_mouse_down(position, button, Modifiers::default());
        cx.simulate_mouse_up(position, button, Modifiers::default());
        cx.run_until_parked();
        cx.update(|_, c| assert_eq!(window.app.read(c).active_page, expected));
    };
    let body = point(px(700.), px(420.));
    let header = cx.debug_bounds("hdr-switch-game").unwrap().center();
    navigate(cx, Back, body, AppPage::Mods);
    window.edit(cx, |app, w, c| {
        app.switch_page(AppPage::Logs, w, c);
        app.switch_page(AppPage::Settings, w, c);
    });
    cx.simulate_click(header, Modifiers::default());
    window.settle(cx);
    assert!(cx.debug_bounds("game-options").is_some());
    navigate(cx, Forward, body, AppPage::Settings);
    window.settle(cx);
    assert!(cx.debug_bounds("game-options").is_some());
    navigate(cx, Back, body, AppPage::Settings);
    window.settle(cx);
    assert!(cx.debug_bounds("game-options").is_none());
    window.take_hits(cx);
    navigate(cx, Back, header, AppPage::Logs);
    navigate(cx, Back, body, AppPage::Mods);
    navigate(cx, Forward, body, AppPage::Logs);
    window.edit(cx, |app, w, c| app.switch_page(AppPage::Logs, w, c));
    navigate(cx, Forward, header, AppPage::Settings);
    navigate(cx, Back, body, AppPage::Logs);
    window.edit(cx, |app, w, c| app.switch_page(AppPage::Mods, w, c));
    navigate(cx, Forward, body, AppPage::Mods);
    assert_eq!(window.take_hits(cx), 0);
}

#[gpui::test]
fn toast_restarts_full_timeout_after_hover(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    let clock = cx.update(|_, cx| cx.background_executor().clone());
    window.edit(cx, |app, _, cx| app.show_toast(true, "操作成功。", cx));
    clock.advance_clock(Duration::from_secs(4));
    window.edit(cx, |_, _, _| {});
    let center = cx.debug_bounds("toast-dismiss").unwrap().center();
    cx.simulate_mouse_move(center, None, Modifiers::default());
    cx.run_until_parked();
    clock.advance_clock(Duration::from_secs(8));
    window.edit(cx, |app, _, cx| {
        assert!(app.toast.is_some());
        app.show_toast(false, "操作失败。", cx);
    });
    clock.advance_clock(Duration::from_secs(8));
    window.edit(cx, |app, _, _| assert!(app.toast.is_some()));
    cx.simulate_mouse_move(point(px(10.), px(10.)), None, Modifiers::default());
    cx.run_until_parked();
    clock.advance_clock(Duration::from_millis(4100));
    window.edit(cx, |app, _, _| assert!(app.toast.is_some()));
    clock.advance_clock(Duration::from_millis(200));
    cx.run_until_parked();
    window.settle(cx);
    window.edit(cx, |app, _, _| assert!(app.toast.is_none()));
}

#[gpui::test]
fn background_mask_tracks_theme_and_chrome_visibility(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    for (hidden, expected) in [(false, 0.5), (true, 0.0), (false, 0.5)] {
        window.edit(cx, |a, _, c| {
            a.set_chrome_hidden(hidden, c);
            let mask = crate::themes::current(c).colors.background_mask;
            assert_eq!(
                mask.opacity(
                    a.mask_visibility
                        .value(c.background_executor().now() + Duration::from_secs(1))
                )
                .a,
                expected
            );
        });
    }
}

#[gpui::test]
fn startup_defers_workbench(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    cx.update(|_, c| assert!(window.app.read(c).pages.workbench.is_none()));
}

#[gpui::test]
fn sidebar_width_is_shared_and_saved_only_on_release(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    let full = size(px(1440.), px(800.));
    cx.simulate_resize(full);
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../.tmp")
        .join(format!("sidebar-{}.ini", std::process::id()));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let original = "[SplitPane]\r\nversion=1\r\nassets_tree_width=320\r\n";
    std::fs::write(&path, original).unwrap();
    window.edit(cx, |a, _, c| {
        a.active_page = AppPage::Mods;
        let config = &mut c.global_mut::<Session>().config;
        config.config_path = path.clone();
        *config = config.reload().unwrap();
        config.categories = (0..24).map(|n| format!("分类{n:02}")).collect();
    });
    window.settle(cx);
    let sidebar = |cx: &mut VisualTestContext| cx.debug_bounds("sidebar").unwrap();
    let button = MouseButton::Left;
    let mods = Modifiers::default();
    assert_eq!(sidebar(cx).size.width, px(205.));
    let footer = cx.debug_bounds("cat-footer-all").unwrap();
    let category = "cat-item-分类04";
    let row = cx.debug_bounds(category).unwrap();
    cx.simulate_event(ScrollEvent {
        position: row.center(),
        delta: ScrollDelta::Lines(point(0., -2.)),
        ..Default::default()
    });
    cx.run_until_parked();
    let scrolled = cx.debug_bounds(category).unwrap().top();
    assert!(scrolled < row.top());
    let start = point(sidebar(cx).right() - px(2.), footer.center().y);
    let end = point(px(350.), start.y);
    cx.simulate_mouse_down(start, button, mods);
    cx.simulate_mouse_move(end, button, mods);
    cx.run_until_parked();
    assert_eq!(sidebar(cx).size.width, px(350.));
    assert_eq!(
        cx.debug_bounds("cat-footer-all").unwrap().bottom(),
        footer.bottom()
    );
    assert_eq!(cx.debug_bounds(category).unwrap().top(), scrolled);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
    cx.simulate_mouse_up(end, button, mods);
    cx.run_until_parked();
    let saved = std::fs::read_to_string(&path).unwrap();
    assert!(saved.contains("sidebar_width=350"));
    window.edit(cx, |a, _, _| a.active_page = AppPage::Workbench);
    assert_eq!(sidebar(cx).size.width, px(350.));
    let tree = cx.debug_bounds("asset-tree-pane").unwrap();
    assert_eq!(tree.size.width, px(320.));
    let inner = point(tree.right() + px(8.), tree.center().y);
    let target = inner + point(px(45.), px(0.));
    cx.simulate_mouse_down(inner, button, mods);
    cx.simulate_mouse_move(target, button, mods);
    cx.simulate_mouse_up(target, button, mods);
    cx.run_until_parked();
    assert_eq!(sidebar(cx).size.width, px(350.));
    assert_eq!(
        cx.debug_bounds("asset-tree-pane").unwrap().size.width,
        px(365.)
    );
    window.edit(cx, |a, w, c| {
        a.active_page = AppPage::Settings;
        a.settings_page(w, c)
            .update(c, |page, _| page.section = SettingsSection::Preferences);
    });
    window.settle(cx);
    assert_eq!(sidebar(cx).size.width, px(350.));
    assert!(cx.debug_bounds("reset-workbench-layout").is_none());
    let saved = std::fs::read_to_string(&path).unwrap();
    assert!(saved.contains("assets_tree_width=365"));
    assert!(saved.contains("sidebar_width=350"));
    cx.simulate_resize(size(px(940.), px(660.)));
    cx.run_until_parked();
    assert_eq!(sidebar(cx).size.width, px(205.));
    cx.simulate_resize(full);
    cx.run_until_parked();
    assert_eq!(sidebar(cx).size.width, px(350.));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), saved);
    let position = point(sidebar(cx).right(), sidebar(cx).center().y);
    cx.simulate_click(position, mods);
    cx.simulate_event(gpui::MouseDownEvent {
        position,
        button,
        modifiers: mods,
        click_count: 2,
        first_mouse: false,
    });
    cx.simulate_event(gpui::MouseUpEvent {
        position,
        button,
        modifiers: mods,
        click_count: 2,
    });
    cx.run_until_parked();
    assert_eq!(sidebar(cx).size.width, px(205.));
    window.edit(cx, |a, _, _| a.active_page = AppPage::Mods);
    assert_eq!(sidebar(cx).size.width, px(205.));
    assert!(
        std::fs::read_to_string(&path)
            .unwrap()
            .contains("sidebar_width=205")
    );
    std::fs::remove_file(path).unwrap();
}

#[gpui::test]
fn workbench_split_restores_preferred_width_after_resize_and_navigation(
    cx: &mut gpui::TestAppContext,
) {
    let (window, cx) = TestWindow::open(cx);
    cx.simulate_resize(size(px(1440.), px(800.)));
    window.edit(cx, |a, _, c| {
        a.active_page = AppPage::Workbench;
        c.global_mut::<Session>()
            .config
            .split_layout
            .assets_tree_width = 540;
    });
    let tree = |cx: &mut VisualTestContext| cx.debug_bounds("asset-tree-pane").unwrap();
    assert_eq!(tree(cx).size.width, px(540.));
    assert!(tree(cx).size.height > px(120.));
    cx.simulate_resize(size(px(940.), px(700.)));
    cx.run_until_parked();
    let bounds = cx.debug_bounds("workbench-assets").unwrap();
    assert!(tree(cx).right() + px(315.) <= bounds.right());
    window.edit(cx, |a, w, c| {
        a.active_page = AppPage::Settings;
        a.settings_page(w, c)
            .update(c, |page, _| page.section = SettingsSection::Preferences);
    });
    assert!(cx.debug_bounds("set-browse-exports").is_some());
    cx.simulate_resize(size(px(1440.), px(800.)));
    window.edit(cx, |a, _, _| a.active_page = AppPage::Workbench);
    assert_eq!(tree(cx).size.width, px(540.));
    window.edit(cx, |_, _, c| {
        c.global_mut::<Session>().config.split_layout = Default::default()
    });
    assert_eq!(tree(cx).size.width, px(320.));
}

#[gpui::test]
fn navigation_returns_focus_and_uses_shared_window_actions(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    cx.simulate_resize(size(px(1440.), px(840.)));
    window.edit(cx, |a, w, c| {
        a.webview_building = true;
        a.settings_page(w, c)
            .update(c, |page, _| page.section = SettingsSection::Preferences);
        w.focus(&a.pages.library.read(c).search_input.focus_handle(c), c);
    });
    for page in [
        AppPage::Logs,
        AppPage::Workbench,
        AppPage::Settings,
        AppPage::GameBanana,
        AppPage::AyakaMods,
        AppPage::Mods,
    ] {
        let item = cx.debug_bounds(page.nav_key()).unwrap();
        cx.simulate_click(item.center(), Modifiers::default());
        cx.run_until_parked();
        cx.update(|w, c| {
            let app = window.app.read(c);
            assert_eq!(app.active_page, page);
            assert!(app.focus_handle.is_focused(w));
        });
    }
    cx.simulate_keystrokes("f12 f9");
    cx.update(|_, c| {
        let app = window.app.read(c);
        assert!(app.chrome_hidden && app.debug_overlay_enabled);
    });
    let toggle = cx.debug_bounds("win-toggle-chrome").unwrap();
    cx.simulate_click(toggle.center(), Modifiers::default());
    cx.update(|_, c| assert!(!window.app.read(c).chrome_hidden));
}

#[gpui::test]
fn logs_are_cached_and_observed_only_while_visible(cx: &mut gpui::TestAppContext) {
    use std::cell::Cell;
    use std::rc::Rc;

    use modstudio_core::logger::{LogEntry, LogLevel};

    use crate::features::logs::LogFilter;
    let (window, cx) = TestWindow::open(cx);
    cx.simulate_resize(size(px(1440.), px(850.)));
    let history = cx.update(|_, cx| {
        let shell = window.app.read(cx);
        assert!(shell.pages.logs.is_none());
        shell.pages.history.clone()
    });
    let record = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            history.update(cx, |h, cx| {
                h.push(
                    LogEntry {
                        level: LogLevel::Debug,
                        message: "缓存验证".into(),
                        timestamp: "00:00:01".into(),
                    },
                    cx,
                )
            })
        });
        cx.run_until_parked();
    };
    record(cx);
    let navigate = |page: AppPage, cx: &mut VisualTestContext| {
        let item = cx.debug_bounds(page.nav_key()).unwrap();
        cx.simulate_click(item.center(), Modifiers::default());
        cx.run_until_parked();
    };
    navigate(AppPage::Logs, cx);
    let logs = cx.update(|_, cx| window.app.read(cx).pages.logs.clone().unwrap());
    let click = |id: &'static str, cx: &mut VisualTestContext| {
        let item = cx.debug_bounds(id).unwrap();
        cx.simulate_click(item.center(), Modifiers::default());
        cx.run_until_parked();
    };
    let trigger = cx.debug_bounds("log-level-trigger").unwrap();
    let arrow = cx.debug_bounds("log-level-trigger-arrow").unwrap();
    assert_eq!(trigger.right() - arrow.right(), px(15.));
    click("log-follow-toggle", cx);
    click("log-level-trigger", cx);
    let entering = cx.debug_bounds("log-level-options").unwrap();
    window.settle(cx);
    let settled = cx.debug_bounds("log-level-options").unwrap();
    assert!(entering.size.width < settled.size.width);
    assert!(cx.debug_bounds("log-level-全部级别-dot").is_some());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("log-level-ERROR").is_some());
    window.settle(cx);
    assert!(cx.debug_bounds("log-level-ERROR").is_none());
    for (id, expected) in [
        ("log-level-ERROR", LogFilter::Error),
        ("log-level-WARN", LogFilter::Warning),
        ("log-level-INFO", LogFilter::Info),
        ("log-level-全部级别", LogFilter::All),
        ("log-level-DEBUG", LogFilter::Debug),
    ] {
        click("log-level-trigger", cx);
        window.settle(cx);
        click(id, cx);
        window.settle(cx);
        assert!(cx.debug_bounds(id).is_none());
        cx.update(|_, cx| assert_eq!(logs.read(cx).filter, expected));
    }
    let input = cx.update(|_, cx| logs.read(cx).search_input.clone());
    cx.update(|window, cx| input.update(cx, |input, cx| input.set_value("缓存", window, cx)));
    cx.run_until_parked();
    let changes = Rc::new(Cell::new(0));
    let _watch = cx.update(|_, cx| {
        cx.observe(&logs, {
            let changes = Rc::clone(&changes);
            move |_, _| changes.set(changes.get() + 1)
        })
    });
    for _ in 0..3 {
        navigate(AppPage::Mods, cx);
        changes.set(0);
        record(cx);
        assert_eq!(changes.get(), 0);
        navigate(AppPage::Logs, cx);
        changes.set(0);
        record(cx);
        assert_eq!(changes.get(), 1);
        cx.update(|_, cx| {
            let cached = window.app.read(cx).pages.logs.as_ref().unwrap();
            assert_eq!(cached.entity_id(), logs.entity_id());
            let state = cached.read(cx);
            assert!(!state.follow);
            assert_eq!(state.filter, LogFilter::Debug);
            assert_eq!(state.search_input.entity_id(), input.entity_id());
            assert_eq!(state.search_input.read(cx).value().as_ref(), "缓存");
        });
    }
    cx.simulate_keystrokes("f9");
    cx.run_until_parked();
    changes.set(0);
    record(cx);
    assert_eq!(changes.get(), 0);
}

#[gpui::test]
fn hidden_pages_and_inactive_workbench_tabs_do_not_schedule_frames(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    window.edit(cx, |a, _, c| {
        let now = c.background_executor().now() + Duration::from_secs(5);
        for page in [
            AppPage::Mods,
            AppPage::Workbench,
            AppPage::Settings,
            AppPage::Logs,
        ] {
            a.active_page = page;
            a.advance_fast_motion(now, c);
        }
        assert!(!a.advance_fast_motion(now, c));
        a.pages
            .library
            .update(c, |page, c| page.trigger_rescan_spin(now, c));
        assert!(!a.advance_fast_motion(now, c));
        a.active_page = AppPage::Mods;
        assert!(a.advance_fast_motion(now, c));
        a.chrome_hidden = true;
        assert!(!a.advance_fast_motion(now, c));
        a.chrome_hidden = false;
        a.window_visible = false;
        assert!(!a.advance_fast_motion(now, c));
        a.window_visible = true;
    });
}

#[gpui::test]
fn toolbar_fits_after_display_scale_and_width_changes(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    for (width, scale, expected_wrap) in [
        (1440., 1., Some(false)),
        (1152., 1.25, None),
        (940., 1.5, Some(true)),
        (1440., 1., Some(false)),
    ] {
        cx.simulate_scale_factor_change(scale);
        cx.simulate_resize(size(px(width), px(800.)));
        cx.run_until_parked();
        let settings =
            cx.update(|_, c| window.app.read(c).header_nav_bounds.borrow().items["nav-set"]);
        let import = cx.debug_bounds("hdr-import-mod").unwrap();
        let package = cx.debug_bounds("hdr-package-mod").unwrap();
        let divider = cx.debug_bounds("hdr-actions-divider").unwrap();
        let selector = cx.debug_bounds("hdr-switch-game").unwrap();
        let launch = cx.debug_bounds("hdr-launch-game").unwrap();
        for (left, right) in [
            (package.left() - import.right(), launch.left() - selector.right()),
            (divider.left() - package.right(), selector.left() - divider.right()),
        ] {
            assert!((left - right).abs() * scale <= px(1.01), "{width}，{left:?}，{right:?}");
        }
        for (button, content) in [
            ("hdr-import-mod", "hdr-import-content"),
            ("hdr-package-mod", "hdr-package-content"),
            ("hdr-launch-game", "hdr-launch-content"),
        ] {
            let bounds = cx.debug_bounds(button).unwrap();
            let row = cx.debug_bounds(content).unwrap();
            for side in [row.left() - bounds.left(), bounds.right() - row.right()] {
                assert!(
                    (side * scale - px(18. * scale)).abs() <= px(0.51),
                    "{button}：{width}，{side:?}"
                );
            }
        }
        for id in [
            "hdr-import-mod",
            "hdr-package-mod",
            "hdr-switch-game",
            "hdr-launch-game",
        ] {
            let bounds = cx.debug_bounds(id).unwrap();
            assert!(
                bounds.right() <= px(width - 15.),
                "{id} at {width}: {bounds:?}"
            );
            assert_eq!(bounds.top(), import.top());
        }
        let wrapped = import.top() >= settings.bottom();
        assert!(wrapped || import.left() >= settings.right());
        if let Some(expected_wrap) = expected_wrap {
            assert_eq!(wrapped, expected_wrap, "{width}: {settings:?}, {import:?}");
        }
    }
}
