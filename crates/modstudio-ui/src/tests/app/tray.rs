use modstudio_core::config::{AppConfigData, DefaultPage, MemoryRelease};
use modstudio_core::window_state::SavedWindowState;
use nyui::gpui::{self, Modifiers, TestAppContext, px, size};

use super::*;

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
        cx.set_global(Tray {
            icon:     None,
            location: None,
        });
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
fn tray_menu_dispatches_both_commands_at_popup_size(cx: &mut TestAppContext) {
    let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
    cx.update(|cx| {
        Session::start(runtime.handle().clone(), cx);
    });
    for (id, show) in [("tray-show", true), ("tray-exit", false)] {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let (_, cx) = cx.add_window_view(|window, cx| TrayMenu::new(tx, window, cx));
        let d = cx.update(|_, cx| crate::themes::current(cx).dimensions);
        let height = (d.control_height + d.gap + d.compact_gap + d.border) * 2.;
        cx.simulate_resize(size(px(TrayMenu::WIDTH) + d.gap * 2., height));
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
        let bounds = cx.debug_bounds(id).unwrap();
        assert!(bounds.bottom() <= height - d.gap && bounds.top() >= d.gap);
        cx.simulate_click(bounds.center(), Modifiers::default());
        cx.run_until_parked();
        let event = rx.try_recv().unwrap();
        assert!(matches!(
            (show, event),
            (true, TrayCommand::Show) | (false, TrayCommand::Exit)
        ));
    }
}
