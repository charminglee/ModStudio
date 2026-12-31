use nyui::gpui;

use super::*;

#[test]
fn builtin_games_use_registered_themes_and_decodable_logos() {
    let themes = crate::themes::registry();
    for game in modstudio_core::config::GameRules::builtins() {
        assert!(
            themes.ids().any(|id| id.0 == game.theme),
            "游戏「{}」的主题未注册：{}",
            game.id,
            game.theme
        );
        if game.builtin_logo().is_some() {
            assert!(
                crate::assets::game_logo(&game).is_some(),
                "游戏「{}」的标志无效",
                game.id
            );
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
fn running_game_can_be_cancelled_without_a_launcher(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    let exe = std::env::current_exe().unwrap();
    let name = exe.file_name().unwrap().to_string_lossy();
    window.edit(cx, |app, _, c| {
        let config = &mut c.global_mut::<Session>().config;
        config.game_launcher.clear();
        let game = std::sync::Arc::make_mut(&mut config.game);
        game.processes = vec![name.to_string()];
        game.process_fragments.clear();
        app.game_running = true;
        c.notify();
    });
    window.settle(cx);
    let button = cx.debug_bounds("hdr-launch-game").unwrap();
    cx.simulate_click(button.center(), Modifiers::default());
    window.settle(cx);
    window.edit(cx, |app, _, _| {
        let Some(ActiveModal::ConfirmEndGame { description, .. }) = app.modal.active_mut() else {
            panic!("缺少结束游戏确认框");
        };
        assert!(description.contains(name.as_ref()));
    });
    let cancel = cx.debug_bounds("modal-cancel").unwrap();
    cx.simulate_click(cancel.center(), Modifiers::default());
    window.settle(cx);
    window.edit(cx, |app, w, c| {
        assert!(!app.modal.is_open());
        assert!(app.game_running);
        assert!(c.global::<Session>().busy_activity.is_none());
        std::sync::Arc::make_mut(&mut c.global_mut::<Session>().config.game).processes.clear();
        app.handle_game_button(true, w, c);
        assert!(!app.game_running);
        assert!(!app.modal.is_open());
        assert!(app.toast.is_none());
    });
}

#[gpui::test]
fn pending_launch_blocks_repeated_clicks(cx: &mut gpui::TestAppContext) {
    use crate::features::library::BusyActivity;

    let (window, cx) = TestWindow::open(cx);
    window.edit(cx, |app, _, c| {
        app.set_busy_activity(
            Some(BusyActivity {
                message: "正在启动异环".into(),
                percent: None,
            }),
            c,
        );
    });
    window.settle(cx);
    let button = cx.debug_bounds("hdr-launch-game").unwrap();
    cx.simulate_click(button.center(), Modifiers::default());
    window.edit(cx, |app, w, c| {
        app.launch_game(w, c);
        assert!(app.toast.is_none());
        assert_eq!(c.global::<Session>().busy_activity.as_ref().unwrap().message, "正在启动异环");
    });
}

#[gpui::test]
fn game_logo_switches_context_and_blocks_unconfigured_routes(cx: &mut gpui::TestAppContext) {
    use nyui::theme::{ThemeId, ThemeManager};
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
                .all(|game| game.logo.is_some() && game.icon.is_some())
        );
        window.app.read(cx).pages.library.entity_id()
    });
    click("hdr-switch-game", cx);
    window.settle(cx);
    let popup = cx.debug_bounds("game-options").unwrap();
    let trigger = cx.debug_bounds("hdr-switch-game").unwrap();
    let arrow = cx.debug_bounds("hdr-switch-game-arrow").unwrap();
    assert_eq!(trigger.size.width, px(104.));
    let logo = cx.debug_bounds("hdr-game-logo").unwrap();
    assert_eq!(logo.size, size(px(77.), px(36.)));
    assert_eq!(arrow.left() - logo.right(), px(2.));
    assert_eq!(trigger.right() - arrow.right(), px(5.));
    let name = cx.debug_bounds("game-nte-label").unwrap();
    let icon = cx.debug_bounds("game-nte-icon").unwrap();
    assert_eq!(icon.size, size(px(15.), px(15.)));
    assert_eq!(name.left() - icon.right(), px(8.));
    let dot = cx.debug_bounds("game-nte-dot").unwrap();
    assert_eq!(
        name.left(),
        cx.debug_bounds("game-demo-label").unwrap().left()
    );
    assert!(name.right() < dot.left());
    assert!(cx.debug_bounds("game-demo-dot").is_none());
    assert!(cx.debug_bounds("game-menu-title").is_none());
    assert_eq!(popup.top(), trigger.bottom() + px(9.));
    assert!(popup.right() <= trigger.right() + px(1.));
    click("game-demo-icon", cx);
    window.settle(cx);
    cx.update(|_, c| {
        let app = window.app.read(c);
        assert_ne!(app.pages.library.entity_id(), first);
        assert_eq!(Session::config(c).game.id, "demo");
        assert!(!Session::config(c).library_ready());
        assert!(Session::config(c).game_launcher.is_empty());
        assert_eq!(ThemeManager::target(c), ThemeId::from("SP"));
        assert!(!gpui::base::GlobalState::is_in_deferred_context(c));
    });
    assert!(cx.debug_bounds("game-options").is_none());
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
        assert_eq!(ThemeManager::target(c), ThemeId::from("NTE"));
        assert_eq!(Session::config(c).game.id, "nte");
        assert!(Session::config(c).game.supports_library());
        let defaults = modstudio_core::config::AppConfigData::default();
        assert_eq!(Session::config(c).game_directory, defaults.game_directory);
        assert_eq!(Session::config(c).library_ready(), defaults.library_ready());
    });
}

#[gpui::test]
fn switch_waits_for_writes_then_leaves_unavailable_page(cx: &mut gpui::TestAppContext) {
    use modstudio_community::DownloadTaskStatus::*;
    use modstudio_community::{CommunityDownloadTask, DownloadSource};
    let (window, cx) = TestWindow::open(cx);
    window.edit(cx, |app, w, c| {
        app.switch_page(AppPage::Logs, w, c);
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
    for direction in [gpui::NavigationDirection::Back, gpui::NavigationDirection::Forward] {
        let button = MouseButton::Navigate(direction);
        let position = cx.debug_bounds("nav-set").unwrap().center();
        cx.simulate_mouse_down(position, button, Modifiers::default());
        cx.simulate_mouse_up(position, button, Modifiers::default());
        window.settle(cx);
        cx.update(|_, c| assert_eq!(window.app.read(c).active_page, AppPage::Mods));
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
            assert!(!gpui::base::GlobalState::is_in_deferred_context(c));
        });
        assert!(cx.debug_bounds("game-options").is_none());
    }
}
