use modstudio_core::config::{AppConfigData, DefaultPage, GameRules, MemoryRelease};
use modstudio_core::window_state::SavedWindowState;
use nyui::gpui::{self, Modifiers, TestAppContext, size};

use super::*;

#[path = "tray_launch.rs"]
mod launch;

#[test]
fn default_and_wake_pages_respect_game_availability() {
    let mut config = AppConfigData::default();
    assert_eq!(AppPage::for_open(&config, None), AppPage::Mods);
    config.default_page = DefaultPage::GameBanana;
    assert_eq!(AppPage::for_open(&config, None), AppPage::GameBanana);
    assert_eq!(AppPage::for_open(&config, Some(AppPage::Logs)), AppPage::Logs);
    config.reopen_default_page = true;
    assert_eq!(AppPage::for_open(&config, Some(AppPage::Logs)), AppPage::GameBanana);
    config.default_page = DefaultPage::Workbench;
    config.paks_directory.clear();
    assert_eq!(AppPage::for_open(&config, None), AppPage::Mods);
    config.reopen_default_page = false;
    assert_eq!(AppPage::for_open(&config, Some(AppPage::Workbench)), AppPage::Mods);
}

#[gpui::test]
fn tray_release_cancels_on_wake_and_rebuilds_after_busy_work(cx: &mut TestAppContext) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let executor = cx.update(|cx| {
        Session::start(runtime.handle().clone(), cx);
        cx.set_global(Tray::default());
        cx.set_quit_mode(QuitMode::Explicit);
        cx.background_executor().clone()
    });
    let open = |cx: &mut TestAppContext| {
        let mut view = None;
        let handle = cx.add_window(|window, cx| {
            let app = cx.new(|cx| ModStudioApp::new(window, cx, SavedWindowState::default()));
            view = Some(app.downgrade());
            gpui::base::Root::new(app, window, cx)
        });
        (handle, view.unwrap())
    };
    let (window, view) = open(cx);
    window
        .update(cx, |_, w, cx| {
            view.update(cx, |app, cx| {
                app.switch_page(AppPage::Logs, w, cx);
                app.schedule_release(w, cx);
            })
            .unwrap();
        })
        .unwrap();
    cx.run_until_parked();
    executor.advance_clock(Duration::from_secs(179));
    window
        .update(cx, |_, w, cx| {
            view.update(cx, |app, cx| {
                assert!(app.in_tray);
                app.restore_from_tray(w, cx);
                assert_eq!(app.active_page, AppPage::Logs);
            })
            .unwrap();
        })
        .unwrap();
    executor.advance_clock(Duration::from_secs(3));
    cx.run_until_parked();
    window
        .update(cx, |_, w, cx| {
            view.update(cx, |app, cx| {
                assert!(!app.in_tray && app.release_task.is_none());
                let config = &mut cx.global_mut::<Session>().config;
                config.tray_memory_release = MemoryRelease::Never;
                config.reopen_default_page = true;
                app.schedule_release(w, cx);
                assert!(app.release_task.is_none());
                app.restore_from_tray(w, cx);
                assert_eq!(app.active_page, AppPage::Mods);
                app.switch_page(AppPage::Settings, w, cx);
                let session = cx.global_mut::<Session>();
                session.config.reopen_default_page = false;
                session.config.tray_memory_release = MemoryRelease::Immediately;
                session.file_dialog_open = true;
                app.schedule_release(w, cx);
            })
            .unwrap();
        })
        .unwrap();
    cx.run_until_parked();
    assert!(view.upgrade().is_some());
    cx.update(|cx| cx.global_mut::<Session>().file_dialog_open = false);
    executor.advance_clock(Duration::from_secs(3));
    cx.run_until_parked();
    assert!(view.upgrade().is_none());
    let (window, view) = open(cx);
    window
        .update(cx, |_, _, cx| {
            assert_eq!(view.upgrade().unwrap().read(cx).active_page, AppPage::Settings);
            assert!(cx.global::<Tray>().location.is_none());
        })
        .unwrap();
}

#[gpui::test]
fn tray_menu_groups_registered_games_and_dispatches_each_command_at_popup_size(cx: &mut TestAppContext) {
    let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
    let row_height = px(32.);
    let (d, popup) = cx.update(|cx| {
        Session::start(runtime.handle().clone(), cx);
        let games = &mut cx.global_mut::<Session>().games;
        games.retain(|game| matches!(game.rules.id.as_str(), "nte" | "sp"));
        assert!(
            games
                .iter()
                .all(|game| matches!(game.menu_icon(), IconSource::Image(_)))
        );
        let theme = games[0].theme.clone();
        let choice = |id, name| GameChoice {
            rules: GameRules::parse(id, &format!("[Game]\r\nversion=1\r\nname={name}\r\ntheme=NTE\r\n"))
                .unwrap()
                .into(),
            logo:  None,
            icon:  None,
            theme: theme.clone(),
        };
        let original = TrayMenu::size(cx);
        let games = &mut cx.global_mut::<Session>().games;
        games.push(choice("unconfigured", "未配置游戏"));
        games.push(choice("demo", "一个名称很长的新增游戏"));
        assert!(matches!(games[3].menu_icon(), IconSource::Path(path) if path == "icons/gamepad-2.svg"));
        let d = crate::themes::current(cx).dimensions;
        let popup = TrayMenu::size(cx);
        assert_eq!(popup, size(original.width, original.height + row_height));
        (d, popup)
    });
    let mut previous = d.gap;
    for (id, expected, content) in [
        ("tray-show", TrayCommand::Show, None),
        (
            "tray-launch-nte",
            TrayCommand::Launch(0),
            Some(("tray-launch-nte-icon", "tray-launch-nte-label")),
        ),
        (
            "tray-launch-sp",
            TrayCommand::Launch(1),
            Some(("tray-launch-sp-icon", "tray-launch-sp-label")),
        ),
        (
            "tray-launch-demo",
            TrayCommand::Launch(3),
            Some(("tray-launch-demo-icon", "tray-launch-demo-label")),
        ),
        ("tray-exit", TrayCommand::Exit, None),
    ] {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let (_, cx) = cx.add_window_view(|window, cx| TrayMenu::new(tx, window, cx));
        cx.simulate_resize(popup);
        cx.run_until_parked();
        cx.update(|window, cx| {
            let theme = &crate::themes::current(cx);
            let quads = window.painted_quads();
            assert!(
                quads
                    .iter()
                    .any(|quad| quad.background.as_solid() == Some(theme.colors.surface))
            );
            assert!(
                quads
                    .iter()
                    .all(|quad| quad.background.as_solid() != Some(theme.elevation.menu_shadow))
            );
        });
        assert!(cx.debug_bounds("tray-launch-unconfigured").is_none());
        let bounds = cx.debug_bounds(id).unwrap();
        assert_eq!(bounds.size.height, row_height);
        assert!(bounds.left() >= d.gap && bounds.right() <= popup.width - d.gap);
        assert!(bounds.top() >= previous && bounds.bottom() <= popup.height - d.gap);
        if matches!(expected, TrayCommand::Launch(0) | TrayCommand::Exit) {
            assert!(bounds.top() > previous);
        }
        previous = bounds.bottom();
        let target = if let Some((icon, label)) = content {
            let icon = cx.debug_bounds(icon).unwrap();
            let label = cx.debug_bounds(label).unwrap();
            assert_eq!(icon.size, size(px(15.), px(15.)));
            assert_eq!(icon.left() - bounds.left(), d.gap);
            assert_eq!(label.left() - icon.right(), px(8.));
            assert!(label.right() <= bounds.right() - d.gap);
            icon.center()
        } else {
            bounds.center()
        };
        cx.simulate_mouse_move(target, None, Modifiers::default());
        cx.run_until_parked();
        cx.update(|window, cx| {
            let highlight = crate::themes::current(cx).colors.highlight;
            assert!(
                window
                    .painted_quads()
                    .iter()
                    .any(|quad| quad.background.as_solid() == Some(highlight))
            );
        });
        cx.simulate_click(target, Modifiers::default());
        cx.run_until_parked();
        assert_eq!(rx.try_recv().unwrap(), expected);
    }
}
