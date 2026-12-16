use super::*;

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
    assert!(cx.debug_bounds("set-browse-mapping").is_none());
    assert!(cx.debug_bounds("set-browse-exports").is_none());
    assert!(cx.debug_bounds("set-browse-last-asset-export").is_none());
    click("set-nav-workbench", cx);
    window.settle(cx);
    let mapping = cx.debug_bounds("set-browse-mapping").unwrap();
    let exports = cx.debug_bounds("set-browse-exports").unwrap();
    assert!(mapping.bottom() <= exports.top());
    assert!(exports.bottom() <= cx.debug_bounds("reset-workbench-layout").unwrap().top());
    assert!(cx.debug_bounds("set-browse-last-asset-export").is_none());
    assert!(cx.debug_bounds("set-browse-game").is_none());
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
