use super::{AppPage, ModStudioApp, Overlay};
use crate::app::Session;
use crate::app::modals::ActiveModal;
use crate::features::settings::SettingsSection;
use gpui::{
    AppContext as _, Entity, Modifiers, MouseButton, Render, ScrollDelta, ScrollEvent,
    VisualTestContext, point, px, size,
};
use gpui::{
    Context, Focusable as _, InteractiveElement as _, IntoElement, ParentElement as _, Styled as _,
    Window, div,
};
use modstudio_core::window_state::SavedWindowState;
use std::time::Duration;

struct Fixture {
    app: Entity<ModStudioApp>,
    hits: usize,
    _runtime: tokio::runtime::Runtime,
}

impl Render for Fixture {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .on_any_mouse_down(cx.listener(|this, _, _, _| this.hits += 1))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.hits += 1),
            )
            .on_mouse_up(
                MouseButton::Right,
                cx.listener(|this, _, _, _| this.hits += 1),
            )
            .on_scroll(cx.listener(|this, _, _, _| this.hits += 1))
            .child(self.app.clone())
    }
}

struct TestWindow {
    app: Entity<ModStudioApp>,
    fixture: Entity<Fixture>,
}

impl TestWindow {
    fn open(cx: &mut gpui::TestAppContext) -> (Self, &mut VisualTestContext) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        cx.update(|cx| {
            gpui::init(cx);
            Session::start(rt.handle().clone(), cx);
            let session = cx.global_mut::<Session>();
            let config = &mut session.config;
            config.game_directory = "D:/Test/NTE".into();
            config.mods_directory = "D:/Test/NTE/Mods".into();
            config.paks_directory = "D:/Test/NTE/Paks".into();
            config.game_launcher = "D:/Test/NTE/NTELauncher.exe".into();
            session.games[1].rules = std::sync::Arc::new(
                modstudio_core::config::GameRules::parse(
                    "demo",
                    "[Game]\r\nversion=1\r\nname=白银之城\r\ntheme=SP\r\n",
                )
                .unwrap(),
            );
        });
        let mut handles = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let app = cx.new(|cx| ModStudioApp::new(window, cx, SavedWindowState::default()));
            let fixture = cx.new(|_| Fixture {
                app: app.clone(),
                hits: 0,
                _runtime: rt,
            });
            handles = Some((app, fixture.clone()));
            gpui::base::Root::new(fixture, window, cx)
        });
        let (app, fixture) = handles.unwrap();
        (Self { app, fixture }, cx)
    }

    fn edit(
        &self,
        cx: &mut VisualTestContext,
        f: impl FnOnce(&mut ModStudioApp, &mut Window, &mut Context<ModStudioApp>),
    ) {
        cx.update(|w, c| {
            self.app.update(c, |a, c| {
                f(a, w, c);
                c.notify();
            })
        });
        cx.run_until_parked();
    }

    fn settle(&self, cx: &mut VisualTestContext) {
        cx.update(|_, c| c.background_executor().clone())
            .advance_clock(Duration::from_secs(1));
        self.edit(cx, |_, _, _| {});
    }

    fn take_hits(&self, cx: &mut VisualTestContext) -> usize {
        cx.update(|_, c| self.fixture.update(c, |a, _| std::mem::take(&mut a.hits)))
    }
}

#[gpui::test]
fn background_mask_tracks_theme_and_chrome_visibility(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    for (hidden, expected) in [(false, 0.5), (true, 0.0), (false, 0.5)] {
        window.edit(cx, |a, _, c| {
            a.set_chrome_hidden(hidden, c);
            let mask = modstudio_ui_kit::theme::ThemeManager::current(c)
                .colors
                .background_mask;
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
        config.category_order.clone_from(&config.categories);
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
            .update(c, |page, _| page.section = SettingsSection::Workbench);
    });
    window.settle(cx);
    assert_eq!(sidebar(cx).size.width, px(350.));
    let reset = cx.debug_bounds("reset-workbench-layout").unwrap();
    cx.simulate_click(reset.center(), mods);
    cx.run_until_parked();
    let saved = std::fs::read_to_string(&path).unwrap();
    assert!(saved.contains("assets_tree_width=320"));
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
            .update(c, |page, _| page.section = SettingsSection::Workbench);
    });
    assert!(cx.debug_bounds("reset-workbench-layout").is_some());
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
    use crate::features::logs::LogFilter;
    use modstudio_core::logger::{LogEntry, LogLevel};
    use std::{cell::Cell, rc::Rc};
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
    for id in ["log-follow-toggle", "log-level-cycle"] {
        let item = cx.debug_bounds(id).unwrap();
        cx.simulate_click(item.center(), Modifiers::default());
        cx.run_until_parked();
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

fn activate_game_button(cx: &mut VisualTestContext, key: &str) {
    let keystroke =
        cx.update(|_, c| gpui::Keystroke::parse_with_os(key, c.platform_info().os).unwrap());
    cx.simulate_keystrokes(key);
    cx.simulate_event(gpui::KeyUpEvent { keystroke });
}

#[gpui::test]
fn game_logo_switches_context_and_blocks_unconfigured_routes(cx: &mut gpui::TestAppContext) {
    use modstudio_ui_kit::theme::{ThemeId, ThemeManager};
    let (window, cx) = TestWindow::open(cx);
    let click = |id: &'static str, cx: &mut VisualTestContext| {
        let bounds = cx
            .debug_bounds(id)
            .unwrap_or_else(|| panic!("缺少控件：{id}"));
        cx.simulate_click(bounds.center(), Modifiers::default());
        cx.run_until_parked();
    };
    cx.simulate_resize(size(px(1280.), px(800.)));
    window.settle(cx);
    let first = cx.update(|_, cx| {
        assert!(
            cx.global::<Session>()
                .games
                .iter()
                .all(|game| game.logo.is_some())
        );
        window.app.read(cx).pages.library.entity_id()
    });
    click("hdr-switch-game", cx);
    window.settle(cx);
    let popup = cx.debug_bounds("game-options").unwrap();
    let trigger = cx.debug_bounds("hdr-switch-game").unwrap();
    let title = cx.debug_bounds("game-menu-title").unwrap();
    assert!(title.top() >= trigger.bottom() && title.bottom() <= popup.top());
    assert!(popup.right() <= trigger.right() + px(1.));
    click("game-menu-title", cx);
    window.settle(cx);
    assert!(cx.debug_bounds("game-options").is_some());
    click("game-demo", cx);
    window.settle(cx);
    cx.update(|_, c| {
        let app = window.app.read(c);
        assert_ne!(app.pages.library.entity_id(), first);
        assert_eq!(Session::config(c).game.id, "demo");
        assert!(!Session::config(c).library_ready());
        assert!(Session::config(c).game_launcher.is_empty());
        assert_eq!(ThemeManager::target(c), ThemeId("SP"));
        assert!(!app.game_picker.is_mounted());
    });
    cx.update(|w, c| assert!(window.app.read(c).game_focus.is_focused(w)));
    click("nav-gb", cx);
    click("nav-wb", cx);
    click("hdr-launch-game", cx);
    cx.update(|_, c| assert_eq!(window.app.read(c).active_page, AppPage::Mods));
    cx.simulate_resize(size(px(940.), px(620.)));
    window.settle(cx);
    window.edit(cx, |a, w, c| w.focus(&a.game_focus, c));
    activate_game_button(cx, "space");
    window.settle(cx);
    cx.simulate_keystrokes("up enter");
    window.settle(cx);
    cx.update(|_, c| {
        assert_eq!(ThemeManager::target(c), ThemeId("NTE"));
        assert_eq!(Session::config(c).game.id, "nte");
        assert!(Session::config(c).game.supports_library());
        let defaults = modstudio_core::config::AppConfigData::default();
        assert_eq!(Session::config(c).game_directory, defaults.game_directory);
        assert_eq!(Session::config(c).library_ready(), defaults.library_ready());
    });
}

#[gpui::test]
fn switch_waits_for_writes_then_leaves_unavailable_page(cx: &mut gpui::TestAppContext) {
    use modstudio_community::{CommunityDownloadTask, DownloadSource, DownloadTaskStatus::*};
    let (window, cx) = TestWindow::open(cx);
    window.edit(cx, |app, w, c| {
        app.switch_page(AppPage::GameBanana, w, c);
        c.global_mut::<Session>().file_dialog_open = true;
    });
    window.settle(cx);
    let community = cx.update(|_, c| window.app.read(c).pages.community.clone().unwrap());
    for (dialog, status, blocked) in [
        (true, Downloading, true),
        (false, Importing, true),
        (false, Installing, true),
        (false, Downloading, false),
    ] {
        window.edit(cx, |app, w, c| {
            c.global_mut::<Session>().file_dialog_open = dialog;
            community.update(c, |page, _| {
                page.download_tasks = vec![CommunityDownloadTask {
                    id: "1".into(),
                    source: DownloadSource::GameBanana,
                    mod_name: "示例".into(),
                    file_name: "demo.zip".into(),
                    downloaded_bytes: 1,
                    total_bytes: Some(2),
                    status,
                    message: String::new(),
                }];
            });
            w.focus(&app.game_focus, c);
        });
        activate_game_button(cx, "enter");
        window.settle(cx);
        assert!(cx.debug_bounds("game-options").is_some());
        cx.simulate_keystrokes("end enter");
        window.settle(cx);
        cx.update(|_, c| {
            let app = window.app.read(c);
            if blocked {
                assert_eq!(app.active_page, AppPage::GameBanana);
                assert_eq!(Session::config(c).game.id, "nte");
            } else {
                assert_eq!(app.active_page, AppPage::Mods);
                assert_eq!(Session::config(c).game.id, "demo");
                assert!(app.pages.community.is_none());
            }
        });
    }
    activate_game_button(cx, "enter");
    window.settle(cx);
    assert!(cx.debug_bounds("game-options").is_some());
    cx.simulate_keystrokes("home enter");
    window.settle(cx);
    cx.update(|_, c| {
        assert_eq!(Session::config(c).game.id, "nte");
        assert_eq!(
            window.app.read(c).pages.community.as_ref(),
            Some(&community)
        );
    });
}

#[gpui::test]
fn game_menu_dismisses_without_activating_underlying_controls(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    window.settle(cx);
    for escape in [true, false] {
        let button = cx.debug_bounds("hdr-switch-game").unwrap();
        cx.simulate_click(button.center(), Modifiers::default());
        window.settle(cx);
        assert!(cx.debug_bounds("game-options").is_some());
        if escape {
            cx.simulate_keystrokes("down escape");
        } else {
            let outside = cx.debug_bounds("nav-set").unwrap().center();
            cx.simulate_click(outside, Modifiers::default());
        }
        window.settle(cx);
        cx.update(|_, c| {
            let app = window.app.read(c);
            assert_eq!(app.active_page, AppPage::Mods);
            assert_eq!(Session::config(c).game.id, "nte");
            assert!(!app.game_picker.is_mounted());
        });
    }
}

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

#[gpui::test]
fn asset_export_updates_only_the_current_game_and_refreshes_settings(
    cx: &mut gpui::TestAppContext,
) {
    use crate::features::workbench::WorkbenchEvent;
    use modstudio_core::config::{AppConfigData, GameRules};
    use std::{fs, path::PathBuf};

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../.tmp")
        .join(format!("export-dialog-{}", std::process::id()));
    let games = GameRules::discover(&root).unwrap();
    let global = root.join("config.ini");
    let config = AppConfigData::load(&global, &games).unwrap();
    let original = fs::read_to_string(&global).unwrap();
    let other = root.join("games/sp/game.ini");
    let unchanged = fs::read_to_string(&other).unwrap();
    let (window, cx) = TestWindow::open(cx);
    window.edit(cx, |app, w, c| {
        c.global_mut::<Session>().config = config;
        app.settings_page(w, c);
        app.workbench_page(w, c).update(c, |_, cx| {
            cx.emit(WorkbenchEvent::AssetsExported(PathBuf::from(
                r"F:\Exports\新目录",
            )));
        });
    });
    window.edit(cx, |app, w, c| {
        assert_eq!(
            Session::config(c).last_asset_export_directory,
            "F:/Exports/新目录"
        );
        assert!(
            app.settings_page(w, c)
                .update(c, |page, cx| page.flush(w, cx))
                .is_none()
        );
    });
    let loaded = AppConfigData::load(&global, &games).unwrap();
    assert_eq!(loaded.last_asset_export_directory, "F:/Exports/新目录");
    assert_eq!(loaded.workbench_exports, "E:/NteMod/Exports");
    assert_eq!(fs::read_to_string(global).unwrap(), original);
    assert_eq!(fs::read_to_string(other).unwrap(), unchanged);
    fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn settings_are_created_on_demand_and_restore_the_same_section(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    cx.simulate_resize(size(px(1280.), px(800.)));
    cx.update(|_, c| assert!(window.app.read(c).pages.settings.is_none()));
    let click = |id: &'static str, cx: &mut VisualTestContext| {
        let center = cx.debug_bounds(id).unwrap().center();
        cx.simulate_click(center, Modifiers::default());
        cx.run_until_parked();
    };
    click("nav-set", cx);
    window.settle(cx);
    let mut previous_bottom = px(0.);
    for id in [
        "set-browse-game",
        "set-browse-launcher",
        "set-browse-mods",
        "set-browse-paks",
        "set-browse-backups",
        "set-browse-mapping",
        "set-browse-exports",
        "set-browse-last-asset-export",
        "set-browse-bg-exe",
    ] {
        let bounds = cx
            .debug_bounds(id)
            .unwrap_or_else(|| panic!("缺少控件：{id}"));
        assert!(
            bounds.top() >= previous_bottom && bounds.right() <= px(1280.),
            "{id}"
        );
        previous_bottom = bounds.bottom();
    }
    let settings = cx.update(|_, c| window.app.read(c).pages.settings.as_ref().unwrap().clone());
    click("set-nav-workbench", cx);
    assert!(cx.debug_bounds("set-browse-mapping").is_none());
    let count = cx.update(|_, c| window.app.read(c)._subscriptions.len());
    for _ in 0..3 {
        click("nav-logs", cx);
        click("nav-set", cx);
        cx.update(|_, c| {
            let app = window.app.read(c);
            assert_eq!(
                app.pages.settings.as_ref().unwrap().entity_id(),
                settings.entity_id()
            );
            assert_eq!(settings.read(c).section, SettingsSection::Workbench);
            assert_eq!(app._subscriptions.len(), count);
        });
    }
}

#[gpui::test]
fn settings_picker_consumes_outside_clicks_and_scroll(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    let outside = point(px(32.), px(540.));
    window.edit(cx, |a, w, c| {
        a.pages
            .library
            .update(c, |page, _| page.backups_unavailable = false);
        c.global_mut::<Session>()
            .config
            .exclusive_install_exempt_groups
            .clear();
        a.active_page = AppPage::Settings;
        a.settings_page(w, c)
            .update(c, |page, _| page.section = SettingsSection::Preferences);
    });
    window.edit(cx, |a, w, c| {
        a.settings_page(w, c).update(c, |page, cx| {
            page.group_picker
                .open(Default::default(), cx.background_executor().now());
            cx.notify();
        });
    });
    cx.update(|_, c| assert!(window.app.read(c).top_overlay == Some(Overlay::GroupPicker)));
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
                .settings
                .as_ref()
                .unwrap()
                .read(c)
                .group_picker
                .is_open()
        )
    });
    window.edit(cx, |a, w, c| {
        a.settings_page(w, c).update(c, |page, cx| {
            page.group_picker
                .open(Default::default(), cx.background_executor().now());
            cx.notify();
        });
    });
    cx.simulate_click(outside, Modifiers::default());
    cx.update(|_, c| {
        assert!(
            !window
                .app
                .read(c)
                .pages
                .settings
                .as_ref()
                .unwrap()
                .read(c)
                .group_picker
                .is_open()
        )
    });
    assert_eq!(window.take_hits(cx), 0);
}

fn populate_library(window: &TestWindow, cx: &mut VisualTestContext) {
    window.edit(cx, |a, _, c| {
        a.pages.library.update(c, |page, c| {
            page.backups_unavailable = false;
            c.global_mut::<Session>().config.categories = vec!["角色".into()];
            page.selected_category = modstudio_mods::logic::ALL_CATEGORY.into();
            page.mods = (0..100)
                .map(|index| modstudio_mods::ModInfo {
                    name: format!("角色-组{index:03}-A"),
                    source_path: String::new(),
                    files: vec![],
                    size_bytes: 0,
                    imported_at: String::new(),
                    installed: false,
                    installation: None,
                    invalid: false,
                    sub_mods: None,
                })
                .collect();
            page.mark_filter_changed();
        });
    });
}

#[gpui::test]
fn settings_picker_aligns_and_scrolls(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    cx.simulate_resize(size(px(1280.), px(1080.)));
    populate_library(&window, cx);
    window.edit(cx, |a, w, c| {
        c.global_mut::<Session>()
            .config
            .exclusive_install_exempt_groups
            .clear();
        a.active_page = AppPage::Settings;
        a.settings_page(w, c)
            .update(c, |page, _| page.section = SettingsSection::Preferences);
    });
    window.settle(cx);
    let button = cx.debug_bounds("set-exempt-groups-trigger").unwrap();
    cx.simulate_click(button.center(), Modifiers::default());
    let entering = cx.debug_bounds("set-exempt-groups-options").unwrap();
    window.settle(cx);
    let list = cx.debug_bounds("set-exempt-groups-options").unwrap();
    assert!(entering.size.width < list.size.width);
    let clear = cx.debug_bounds("set-exempt-groups-clear").unwrap();
    let first = cx.debug_bounds("set-exempt-group::组000").unwrap();
    assert_eq!(button.size.height, px(36.));
    assert_eq!(list.left(), button.left().round() + px(1.));
    assert_eq!(list.size.width, px(126.));
    assert_eq!(list.top(), button.bottom() + px(9.));
    assert_eq!(clear.size.height, px(32.));
    assert_eq!(first.top(), clear.bottom() + px(9.));
    assert_eq!(first.size.height, px(32.));
    cx.simulate_event(ScrollEvent {
        position: list.center(),
        delta: ScrollDelta::Lines(point(0., -3.)),
        ..Default::default()
    });
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("set-exempt-groups-clear")
            .is_none_or(|row| row.top() < clear.top())
    );
    cx.simulate_resize(size(px(1280.), px(620.)));
    cx.run_until_parked();
    let list = cx.debug_bounds("set-exempt-groups-options").unwrap();
    let button = cx.debug_bounds("set-exempt-groups-trigger").unwrap();
    assert_eq!(list.bottom(), button.top() - px(9.));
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
            page.open_context_menu(
                "角色-组000-A".into(),
                200.,
                160.,
                c.background_executor().now(),
            )
        })
    });
    cx.simulate_click(point(px(240.), px(178.)), Modifiers::default());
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
    let more = cx.debug_bounds("d-act-more").unwrap();
    let source = cx.debug_bounds("d-act-open-ins").unwrap();
    let primary = cx.debug_bounds("d-act-primary").unwrap();
    assert_eq!(more.size, source.size);
    assert!(more.left() > source.right());
    assert_eq!(source.left(), primary.left());
    assert_eq!(more.right(), primary.right());
    cx.simulate_click(more.center(), Modifiers::default());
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

#[gpui::test]
fn community_grid_virtualizes_and_filters_names_and_authors(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    cx.simulate_resize(size(px(940.), px(660.)));
    window.edit(cx, |app, w, c| {
        app.active_page = AppPage::GameBanana;
        app.page_enter = modstudio_ui_kit::motion::OneShotTransition::settled();
        app.community_page(w, c).update(c, |page, c| {
            page.mods = (1..=2000)
                .map(|id| modstudio_community::GameBananaMod {
                    id,
                    name: format!("NTE 模组 {id:04}"),
                    authors: format!("作者 {id:04}"),
                    ..Default::default()
                })
                .collect();
            page.page = 2;
            page.search_input
                .update(c, |input, c| input.set_value("nte", w, c));
        });
    });
    let card = cx.debug_bounds("gb-card-1").unwrap();
    assert!(cx.debug_bounds("gb-card-4").is_some());
    assert!(cx.debug_bounds("gb-card-2000").is_none());
    cx.simulate_event(ScrollEvent {
        position: card.center(),
        delta: ScrollDelta::Lines(point(0., -60.)),
        ..Default::default()
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("gb-card-1").is_none());
    for (query, id) in [
        ("作者 2000", Some("gb-card-2000")),
        ("模组 0140", Some("gb-card-140")),
        ("未匹配", None),
    ] {
        window.edit(cx, |app, w, c| {
            app.community_page(w, c)
                .read(c)
                .search_input
                .clone()
                .update(c, |input, c| input.set_value(query, w, c));
        });
        if let Some(id) = id {
            let hit = cx.debug_bounds(id).unwrap();
            assert_eq!(hit.left(), card.left());
            assert_eq!(hit.top(), card.top());
        }
        assert!(cx.debug_bounds("gb-card-1").is_none());
        assert!(cx.debug_bounds("gb-prev-page").unwrap().bottom() <= px(660.));
    }
}

#[gpui::test]
fn both_communities_reuse_the_same_drawer_and_search_state(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    window.edit(cx, |a, w, c| {
        assert!(a.pages.community.is_none());
        a.webview_building = true;
        a.dispatch(
            crate::app::navigation::AppIntent::Navigate(AppPage::GameBanana),
            w,
            c,
        );
    });
    let original = cx.update(|_, c| window.app.read(c).pages.community.clone().unwrap());
    window.edit(cx, |_, w, c| {
        original
            .read(c)
            .search_input
            .clone()
            .update(c, |input, c| input.set_value("示例作者", w, c));
        original.update(c, |page, c| page.open_drawer(c.background_executor().now()));
    });
    for page in [AppPage::Logs, AppPage::AyakaMods, AppPage::GameBanana] {
        window.edit(cx, |a, w, c| {
            a.dispatch(crate::app::navigation::AppIntent::Navigate(page), w, c)
        });
        cx.update(|_, c| {
            let app = window.app.read(c);
            assert_eq!(app.pages.community.as_ref(), Some(&original));
            assert_eq!(
                app.top_overlay == Some(Overlay::Downloads),
                page != AppPage::Logs
            );
            assert_eq!(
                original.read(c).search_input.read(c).value().as_str(),
                "示例作者"
            );
            assert!(original.read(c).is_drawer_open());
        });
    }
    cx.simulate_keystrokes("escape");
    cx.update(|_, c| assert!(!original.read(c).is_drawer_open()));
}

#[gpui::test]
fn clearing_download_history_preserves_active_tasks(cx: &mut gpui::TestAppContext) {
    use modstudio_community::{CommunityDownloadTask, DownloadSource, DownloadTaskStatus::*};
    let (window, cx) = TestWindow::open(cx);
    window.edit(cx, |a, w, c| {
        a.active_page = AppPage::GameBanana;
        a.community_page(w, c).update(c, |page, c| {
            page.open_drawer(c.background_executor().now());
            page.download_tasks = [
                Queued,
                Downloading,
                Importing,
                Installing,
                Completed,
                Partial,
                Failed,
            ]
            .into_iter()
            .enumerate()
            .map(|(i, status)| CommunityDownloadTask {
                id: i.to_string(),
                source: DownloadSource::GameBanana,
                mod_name: format!("模组 {i}"),
                file_name: format!("{i}.zip"),
                downloaded_bytes: 50,
                total_bytes: Some(100),
                status,
                message: "任务状态".into(),
            })
            .collect();
        });
    });
    window.settle(cx);
    let clear = cx.debug_bounds("drawer-clear-done").unwrap();
    cx.simulate_click(clear.center(), Modifiers::default());
    cx.update(|_, c| {
        let page = window.app.read(c).pages.community.as_ref().unwrap().read(c);
        assert_eq!(
            page.download_tasks
                .iter()
                .map(|task| task.status)
                .collect::<Vec<_>>(),
            [Queued, Downloading, Importing, Installing]
        );
        assert!(page.is_drawer_open());
    });
}

#[gpui::test]
fn queued_downloads_prompt_in_order_with_focus(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    window.edit(cx, |a, w, c| {
        for name in ["A.zip", "B.7z"] {
            a.community_page(w, c)
                .read(c)
                .ayaka_download_tx
                .send(crate::integrations::webview::InterceptedDownload {
                    url: format!("https://example.invalid/{name}"),
                    suggested_file_name: name.into(),
                })
                .unwrap();
        }
    });
    for expected in ["A.zip", "B.7z"] {
        cx.update(|w, c| {
            window.app.update(c, |a, c| {
                let Some(ActiveModal::CommunityDownload { file, .. }) = a.modal.active_mut() else {
                    panic!()
                };
                assert_eq!(file.name, expected);
                assert!(a.modal.text_input.focus_handle(c).is_focused(w));
            })
        });
        cx.simulate_keystrokes("escape");
        window.settle(cx);
    }
    cx.update(|_, c| assert!(!window.app.read(c).modal.is_open()));
}

#[gpui::test]
fn gamebanana_detail_and_lightbox_stack_and_handle_keys(cx: &mut gpui::TestAppContext) {
    use crate::features::community::DetailRequest;
    use modstudio_community::{GameBananaAuthor, GameBananaMod, GameBananaScreenshot};

    let (window, cx) = TestWindow::open(cx);

    let sample = GameBananaMod {
        id: 654321,
        name: "Lacrimosa_Christmas".into(),
        authors: "也许".into(),
        author: GameBananaAuthor {
            name: "也许".into(),
            avatar_url: String::new(),
            profile_url: String::new(),
        },
        profile_url: String::new(),
        description: "<p>Sample description</p>".into(),
        screenshots: vec![
            GameBananaScreenshot {
                url: "https://images.gamebanana.com/img/ss/mods/a.jpg".into(),
                thumbnail_url: "https://images.gamebanana.com/img/ss/mods/a_220.jpg".into(),
                width: 1280,
                height: 720,
            },
            GameBananaScreenshot {
                url: "https://images.gamebanana.com/img/ss/mods/b.jpg".into(),
                thumbnail_url: "https://images.gamebanana.com/img/ss/mods/b_220.jpg".into(),
                width: 1280,
                height: 720,
            },
            GameBananaScreenshot {
                url: "https://images.gamebanana.com/img/ss/mods/c.jpg".into(),
                thumbnail_url: "https://images.gamebanana.com/img/ss/mods/c_220.jpg".into(),
                width: 1280,
                height: 720,
            },
        ],
        ..GameBananaMod::default()
    };

    window.edit(cx, |a, w, c| {
        a.active_page = AppPage::GameBanana;
        a.community_page(w, c).update(c, |page, _| {
            page.loaded_once = true;
            page.detail_profile = DetailRequest::Ready(sample.clone().into());
            page.detail_updates = DetailRequest::Ready(Vec::new().into());
            page.detail_comments_next_page = None;
            page.detail_dialog_presence.snap_present(sample);
        });
    });

    cx.update(|_, c| {
        assert!(window.app.read(c).top_overlay == Some(Overlay::GameBananaDetail));
    });
    window.take_hits(cx);

    // 打开灯箱：浮层应切到灯箱，左右方向键切换索引并重置原始尺寸标记。
    window.edit(cx, |a, _, c| {
        a.pages.community.as_ref().unwrap().update(c, |page, c| {
            page.open_gamebanana_lightbox(0, c);
            page.lightbox_original_size = true;
        });
    });
    cx.update(|_, c| {
        let app = window.app.read(c);
        assert!(app.top_overlay == Some(Overlay::GameBananaLightbox));
        assert_eq!(
            app.pages
                .community
                .as_ref()
                .unwrap()
                .read(c)
                .lightbox_presence
                .value()
                .copied(),
            Some(0)
        );
    });

    cx.simulate_keystrokes("right");
    cx.update(|_, c| {
        let app = window.app.read(c);
        assert_eq!(
            app.pages
                .community
                .as_ref()
                .unwrap()
                .read(c)
                .lightbox_presence
                .value()
                .copied(),
            Some(1)
        );
        assert!(
            !app.pages
                .community
                .as_ref()
                .unwrap()
                .read(c)
                .lightbox_original_size
        );
    });

    cx.simulate_keystrokes("left");
    cx.update(|_, c| {
        assert_eq!(
            window
                .app
                .read(c)
                .pages
                .community
                .as_ref()
                .unwrap()
                .read(c)
                .lightbox_presence
                .value()
                .copied(),
            Some(0)
        );
    });

    window.settle(cx);
    let index = |cx: &mut VisualTestContext| {
        cx.update(|_, c| {
            *window
                .app
                .read(c)
                .pages
                .community
                .as_ref()
                .unwrap()
                .read(c)
                .lightbox_presence
                .value()
                .unwrap()
        })
    };
    for expected in [2, 0] {
        cx.simulate_keystrokes("tab enter");
        cx.simulate_event(gpui::KeyUpEvent {
            keystroke: gpui::Keystroke::parse("enter").unwrap(),
        });
        assert_eq!(index(cx), expected);
    }
    window.edit(cx, |a, _, c| {
        a.pages.community.as_ref().unwrap().update(c, |page, c| {
            if let DetailRequest::Ready(detail) = &mut page.detail_profile {
                std::rc::Rc::make_mut(detail).screenshots.truncate(1);
            }
            page.lightbox_original_size = true;
            c.notify();
        });
    });
    for id in ["gb-lightbox-prev", "gb-lightbox-next"] {
        let bounds = cx.debug_bounds(id).unwrap();
        cx.simulate_click(bounds.center(), Default::default());
        assert_eq!(index(cx), 0);
        cx.update(|_, c| {
            assert!(
                window
                    .app
                    .read(c)
                    .pages
                    .community
                    .as_ref()
                    .unwrap()
                    .read(c)
                    .lightbox_original_size
            )
        });
    }

    // 第一次 Escape 仅关闭灯箱，保留底层详情弹窗。第二次 Escape 关闭详情弹窗。
    cx.simulate_keystrokes("escape");
    window.settle(cx);
    cx.update(|_, c| {
        let app = window.app.read(c);
        assert!(
            !app.pages
                .community
                .as_ref()
                .unwrap()
                .read(c)
                .is_lightbox_open()
        );
        assert!(
            app.pages
                .community
                .as_ref()
                .unwrap()
                .read(c)
                .is_detail_open()
        );
        assert!(app.top_overlay == Some(Overlay::GameBananaDetail));
    });

    cx.simulate_keystrokes("escape");
    window.settle(cx);
    cx.update(|_, c| {
        let app = window.app.read(c);
        assert!(
            !app.pages
                .community
                .as_ref()
                .unwrap()
                .read(c)
                .is_detail_open()
        );
        assert!(app.top_overlay.is_none());
    });
}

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
