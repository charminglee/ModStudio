use nyui::gpui;

use super::*;

#[gpui::test]
fn community_section_saves_account_and_switches_and_updates_cached_cards(cx: &mut gpui::TestAppContext) {
    use std::fs;
    use std::path::PathBuf;

    use modstudio_core::config::{AppConfigData, GameRules};

    use crate::integrations::webview::{GameBananaAction, GameBananaReply};

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../.tmp")
        .join(format!("community-settings-{}", std::process::id()));
    let games = GameRules::discover(&root).unwrap();
    let path = root.join("config.ini");
    let config = AppConfigData::load(&path, &games).unwrap();
    let (window, cx) = TestWindow::open(cx);
    cx.simulate_resize(size(px(940.), px(660.)));
    window.edit(cx, |app, w, c| {
        c.global_mut::<Session>().config = config;
        app.switch_page(AppPage::GameBanana, w, c);
        app.community_page(w, c).update(c, |page, _| {
            page.mods.push(modstudio_community::GameBananaMod {
                id: 77,
                author: modstudio_community::GameBananaAuthor {
                    name: "Example User".into(),
                    ..Default::default()
                },
                ..Default::default()
            });
        });
    });
    window.settle(cx);
    assert!(cx.debug_bounds("gb-new-77").is_some());
    assert!(cx.debug_bounds("gb-owned-77").is_none());
    let click = |id: &'static str, cx: &mut VisualTestContext| {
        let bounds = cx.debug_bounds(id).unwrap_or_else(|| panic!("找不到控件：{id}"));
        cx.simulate_click(bounds.center(), Modifiers::default());
        window.settle(cx);
    };
    click("nav-set", cx);
    let preferences = cx.debug_bounds("set-nav-preferences").unwrap();
    assert!(cx.debug_bounds("set-nav-workbench").is_none());
    assert!(cx.debug_bounds("set-nav-general").unwrap().bottom() <= preferences.top());
    let community = cx.debug_bounds("set-nav-community").unwrap();
    assert!(preferences.bottom() <= community.top());
    assert!(community.bottom() <= cx.debug_bounds("set-nav-advanced").unwrap().top());
    assert!(cx.debug_bounds("set-nav-translation").is_none());
    click("set-nav-preferences", cx);
    assert!(cx.debug_bounds("set-toggle-pack").is_some());
    assert!(cx.debug_bounds("set-toggle-gb-install").is_none());
    click("set-nav-community", cx);
    let install = cx.debug_bounds("set-toggle-gb-install").unwrap();
    let heading = cx.debug_bounds("settings-heading").unwrap();
    let download = cx.debug_bounds("下载与安装").unwrap();
    let account = cx.debug_bounds("GameBanana").unwrap();
    assert_eq!(heading.left(), download.left());
    assert!(heading.bottom() < download.top() && download.bottom() < install.top());
    let login = cx.debug_bounds("set-gb-login").unwrap();
    let show_new = cx.debug_bounds("set-toggle-gb-new").unwrap();
    assert!(install.bottom() < account.top() && account.bottom() < login.top());
    assert!(login.bottom() < show_new.top());
    assert!(cx.debug_bounds("set-gb-login-icon").is_some());
    assert_eq!(login.right(), install.right());
    assert_eq!(login.right(), show_new.right());
    assert!(cx.debug_bounds("set-toggle-mod-updates").is_none());
    let youdao = cx.debug_bounds("有道翻译").unwrap();
    assert_eq!(download.left(), account.left());
    assert_eq!(account.left(), youdao.left());
    assert!(show_new.bottom() < youdao.top());
    assert!(youdao.bottom() < cx.debug_bounds("set-youdao-clear").unwrap().top());
    click("set-toggle-gb-install", cx);
    click("set-gb-login", cx);
    assert!(cx.debug_bounds("set-gb-login-icon").is_none());
    assert_eq!(cx.debug_bounds("set-gb-login").unwrap().right(), login.right());
    window.edit(cx, |app, w, c| {
        assert_eq!(
            c.global::<Session>().gamebanana_account.pending,
            Some(GameBananaAction::Login)
        );
        app.finish_gamebanana(
            GameBananaAction::Login,
            Ok(GameBananaReply::Member {
                id:   5,
                name: "Example User".into(),
            }),
            w,
            c,
        );
    });
    let member = cx.debug_bounds("set-gb-member").unwrap();
    let logout = cx.debug_bounds("set-gb-logout").unwrap();
    assert!(member.right() < logout.left());
    assert!(logout.size.width > login.size.width);
    assert_eq!(logout.right(), login.right());
    assert!(cx.debug_bounds("set-gb-login").is_none());
    assert_eq!(
        AppConfigData::load(&path, &games).unwrap().gamebanana_username,
        "Example User"
    );
    click("set-toggle-gb-new", cx);
    click("nav-gb", cx);
    assert!(cx.debug_bounds("gb-card-77").is_some());
    assert!(cx.debug_bounds("gb-new-77").is_none());
    assert!(cx.debug_bounds("gb-owned-77").is_some());
    let saved = AppConfigData::load(&path, &games).unwrap();
    assert!(saved.gamebanana_install_after_download && !saved.gamebanana_show_new);
    click("nav-set", cx);
    click("set-toggle-gb-new", cx);
    click("set-gb-logout", cx);
    assert_eq!(cx.debug_bounds("set-gb-logout").unwrap().right(), login.right());
    window.edit(cx, |app, w, c| {
        assert_eq!(
            c.global::<Session>().gamebanana_account.pending,
            Some(GameBananaAction::Logout)
        );
        app.finish_gamebanana(GameBananaAction::Logout, Ok(GameBananaReply::Guest), w, c);
    });
    assert!(cx.debug_bounds("set-gb-login").is_some());
    assert!(cx.debug_bounds("set-gb-member").is_none());
    click("nav-gb", cx);
    assert!(
        AppConfigData::load(&path, &games)
            .unwrap()
            .gamebanana_username
            .is_empty()
    );
    assert!(cx.debug_bounds("gb-new-77").is_some());
    assert!(cx.debug_bounds("gb-owned-77").is_none());
    fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn advanced_editors_save_independently_and_preserve_conflicting_game_edits(cx: &mut gpui::TestAppContext) {
    use std::fs;
    use std::path::PathBuf;

    use modstudio_core::config::{AppConfigData, GameRules};

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../.tmp")
        .join(format!("advanced-ini-{}", std::process::id()));
    let games = GameRules::discover(&root).unwrap();
    let global = root.join("config.ini");
    let config = AppConfigData::load(&global, &games).unwrap();
    let game = root.join("games/nte/game.ini");
    let original = fs::read_to_string(&game).unwrap();
    let (window, cx) = TestWindow::open(cx);
    cx.simulate_resize(size(px(1280.), px(800.)));
    window.edit(cx, |app, w, c| {
        c.global_mut::<Session>().config = config;
        app.switch_page(AppPage::Settings, w, c);
    });
    window.settle(cx);
    let click = |id: &'static str, cx: &mut VisualTestContext| {
        let center = cx.debug_bounds(id).unwrap().center();
        cx.simulate_click(center, Modifiers::default());
        cx.run_until_parked();
    };
    click("set-nav-advanced", cx);
    window.settle(cx);
    let first = cx.debug_bounds("set-ini-panel").unwrap();
    let second = cx.debug_bounds("set-game-ini-panel").unwrap();
    let heading = cx.debug_bounds("settings-heading").unwrap();
    let title = cx.debug_bounds("配置文件").unwrap();
    let files = cx.debug_bounds("set-config-files").unwrap();
    let global_title = cx.debug_bounds("全局配置").unwrap();
    let game_title = cx.debug_bounds("当前游戏配置").unwrap();
    assert_eq!(heading.left(), title.left());
    assert_eq!(title.left(), files.left());
    assert!(title.bottom() < files.top() && files.top() < global_title.top());
    assert!(files.left() < first.left() && second.right() < files.right());
    assert!(second.bottom() < files.bottom());
    assert_eq!(global_title.left(), first.left());
    assert_eq!(game_title.left(), second.left());
    assert!(global_title.bottom() < first.top());
    assert!(first.bottom() < game_title.top() && game_title.bottom() < second.top());
    assert_eq!(first.size, second.size);
    assert!(first.size.height > px(384.));
    click("set-ini-panel", cx);
    cx.simulate_keystrokes("ctrl-home");
    cx.simulate_input("; 全局编辑\n");
    cx.simulate_keystrokes("ctrl-s");
    cx.run_until_parked();
    assert!(fs::read_to_string(&global).unwrap().contains("; 全局编辑"));
    assert_eq!(fs::read_to_string(&game).unwrap(), original);

    cx.simulate_event(ScrollEvent {
        position: heading.center(),
        delta: ScrollDelta::Pixels(point(px(0.), px(-20.))),
        ..Default::default()
    });

    cx.run_until_parked();

    let shift = heading.top() - cx.debug_bounds("settings-heading").unwrap().top();

    assert!(shift > px(0.));

    assert_eq!(title.top() - cx.debug_bounds("配置文件").unwrap().top(), shift);

    cx.simulate_event(ScrollEvent {
        position: point(first.left() + px(5.), first.top() + px(5.)),
        delta: ScrollDelta::Lines(point(0., -38.)),
        ..Default::default()
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("set-game-ini-panel").unwrap().center().y < px(800.));
    click("set-game-ini-panel", cx);
    cx.simulate_keystrokes("ctrl-a");
    cx.simulate_input("[Game]\nversion=1\nname=异环\ntheme=NTE\n[Categories]\nnames=测试分类\n");
    cx.run_until_parked();
    window.settle(cx);
    cx.update(|_, c| assert_eq!(Session::config(c).categories, ["测试分类"]));
    let external = format!("{original}; 外部修改\r\n");
    fs::write(&game, &external).unwrap();
    cx.simulate_keystrokes("ctrl-home");
    cx.simulate_input("; 待保存\n");
    cx.simulate_keystrokes("ctrl-s");
    cx.run_until_parked();
    assert_eq!(fs::read_to_string(&game).unwrap(), external);
    assert!(cx.debug_bounds("set-ini-reload").is_none());
    assert!(cx.debug_bounds("set-game-ini-reload").is_some());
    let settings = cx.update(|_, c| window.app.read(c).pages.settings.clone().unwrap());
    cx.update(|_, c| assert!(settings.read(c).ini_dirty(c)));
    click("hdr-switch-game", cx);
    window.settle(cx);
    click("game-demo", cx);
    window.settle(cx);
    cx.update(|_, c| assert_eq!(Session::config(c).game.id, "nte"));
    cx.update(|_, c| c.background_executor().clone())
        .advance_clock(Duration::from_secs(5));
    cx.run_until_parked();
    window.settle(cx);
    let panel = cx.debug_bounds("set-game-ini-panel").unwrap();
    cx.simulate_event(ScrollEvent {
        position: point(panel.left() + px(5.), panel.top() + px(5.)),
        delta: ScrollDelta::Lines(point(0., -10.)),
        ..Default::default()
    });
    cx.run_until_parked();
    click("set-game-ini-reload", cx);
    cx.update(|_, c| assert!(!settings.read(c).ini_dirty(c)));
    assert_eq!(fs::read_to_string(&game).unwrap(), external);
    assert!(fs::read_to_string(&global).unwrap().contains("; 全局编辑"));
    fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn asset_export_updates_only_the_current_game_and_refreshes_settings(cx: &mut gpui::TestAppContext) {
    use std::fs;
    use std::path::PathBuf;

    use modstudio_core::config::{AppConfigData, GameRules};

    use crate::features::workbench::WorkbenchEvent;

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
        assert_eq!(Session::config(c).last_asset_export_directory, r"F:\Exports\新目录");
        assert!(
            app.settings_page(w, c)
                .update(c, |page, cx| page.flush(w, cx))
                .is_none()
        );
    });
    let loaded = AppConfigData::load(&global, &games).unwrap();
    assert_eq!(loaded.last_asset_export_directory, r"F:\Exports\新目录");
    assert_eq!(loaded.workbench_exports, r"E:\NteMod\Exports");
    assert_eq!(fs::read_to_string(global).unwrap(), original);
    assert_eq!(fs::read_to_string(other).unwrap(), unchanged);
    fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn settings_section_moves_as_one_page(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    cx.simulate_resize(size(px(1280.), px(800.)));
    window.edit(cx, |app, w, c| app.switch_page(AppPage::Settings, w, c));
    window.settle(cx);
    let background = cx.debug_bounds("settings-background").unwrap();
    let nav = cx.debug_bounds("set-nav-preferences").unwrap();
    cx.simulate_click(nav.center(), Modifiers::default());
    cx.run_until_parked();
    cx.update(|_, c| c.background_executor().clone())
        .advance_clock(Duration::from_millis(48));
    window.edit(cx, |_, _, _| {});

    let positions = |cx: &mut VisualTestContext| {
        [
            "settings-heading",
            "模组库",
            "set-toggle-pack",
            "工作台",
            "set-browse-mapping",
        ]
        .map(|id| cx.debug_bounds(id).unwrap().top())
    };
    let moving = positions(cx);
    assert_eq!(cx.debug_bounds("settings-background").unwrap(), background);
    window.settle(cx);
    let settled = positions(cx);
    let shift = moving[0] - settled[0];
    assert!(shift > px(0.));
    for (before, after) in moving.into_iter().zip(settled) {
        assert!((before - after - shift).abs() < px(0.01));
    }
    assert_eq!(cx.debug_bounds("set-nav-preferences").unwrap(), nav);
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
    click("set-nav-preferences", cx);
    window.settle(cx);
    let library = cx.debug_bounds("模组库").unwrap();
    let workbench = cx.debug_bounds("工作台").unwrap();
    let mapping = cx.debug_bounds("set-browse-mapping").unwrap();
    let exports = cx.debug_bounds("set-browse-exports").unwrap();
    assert_eq!(library.left(), workbench.left());
    assert!(library.bottom() < cx.debug_bounds("set-toggle-pack").unwrap().top());
    assert!(cx.debug_bounds("set-toggle-verify-mods-on-launch").unwrap().bottom() < workbench.top());
    assert!(workbench.bottom() < mapping.top() && mapping.bottom() <= exports.top());
    assert!(cx.debug_bounds("reset-workbench-layout").is_none());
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
            assert_eq!(settings.read(c).section, SettingsSection::Preferences);
            assert_eq!(app._subscriptions.len(), count);
        });
    }
}

#[gpui::test]
fn general_and_merged_settings_save_preferences_independently(cx: &mut gpui::TestAppContext) {
    use std::fs;
    use std::path::PathBuf;

    use modstudio_core::config::{AppConfigData, GameRules};

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../.tmp")
        .join(format!("minimize-after-launch-{}", uuid::Uuid::new_v4()));
    let games = GameRules::discover(&root).unwrap();
    let path = root.join("config.ini");
    fs::write(&path, "[Preferences]\r\nlast_game=nte\r\n").unwrap();
    let (window, cx) = TestWindow::open(cx);
    cx.simulate_resize(size(px(1280.), px(1080.)));
    window.edit(cx, |app, w, c| {
        c.global_mut::<Session>().config = AppConfigData::load(&path, &games).unwrap();
        assert!(Session::config(c).minimize_after_game_launch);
        assert!(Session::config(c).bg_exit_on_fullscreen);
        assert!(Session::config(c).background_follow_mouse);
        assert!(Session::config(c).verify_mods_on_launch);
        app.switch_page(AppPage::Settings, w, c);
    });
    window.settle(cx);
    let toggle = cx.debug_bounds("set-toggle-minimize-after-launch").unwrap();
    assert!(cx.debug_bounds("set-toggle-verify-mods-on-launch").is_none());
    let follow = cx.debug_bounds("set-toggle-background-follow-mouse").unwrap();
    let fullscreen = cx.debug_bounds("set-toggle-bg-exit-on-fullscreen").unwrap();
    assert!(fullscreen.top() > cx.debug_bounds("set-browse-bg-exe").unwrap().bottom());
    assert!(fullscreen.bottom() < cx.debug_bounds("窗口行为").unwrap().top());
    assert!(follow.top() > fullscreen.bottom());
    assert!(toggle.top() > follow.bottom());
    assert!(toggle.bottom() < cx.debug_bounds("set-clear-cache").unwrap().top());
    for expected in [false, true] {
        cx.simulate_click(fullscreen.center(), Modifiers::default());
        window.settle(cx);
        let saved = AppConfigData::load(&path, &games).unwrap();
        assert_eq!(saved.bg_exit_on_fullscreen, expected);
        assert!(saved.background_follow_mouse);
        cx.update(|_, c| assert_eq!(Session::config(c).bg_exit_on_fullscreen, expected));
    }
    for expected in [false, true] {
        cx.simulate_click(follow.center(), Modifiers::default());
        window.settle(cx);
        assert_eq!(
            AppConfigData::load(&path, &games).unwrap().background_follow_mouse,
            expected
        );
        cx.update(|_, c| assert_eq!(Session::config(c).background_follow_mouse, expected));
        cx.simulate_click(toggle.center(), Modifiers::default());
        window.settle(cx);
        assert_eq!(AppConfigData::load(&path, &games).unwrap().minimize_after_game_launch, expected);
        cx.update(|_, c| assert_eq!(Session::config(c).minimize_after_game_launch, expected));
    }
    cx.simulate_resize(size(px(1280.), px(1600.)));
    window.settle(cx);
    let click = |id: &'static str, cx: &mut VisualTestContext| {
        let bounds = cx.debug_bounds(id).unwrap_or_else(|| panic!("找不到控件：{id}"));
        cx.simulate_click(bounds.center(), Modifiers::default());
        window.settle(cx);
    };
    click("set-default-page", cx);
    click("set-default-page-2", cx);
    click("set-tray-memory-release", cx);
    click("set-tray-memory-release-1", cx);
    click("set-reopen-page", cx);
    click("set-reopen-page-1", cx);
    click("set-close-to-tray", cx);
    let saved = AppConfigData::load(&path, &games).unwrap();
    assert_eq!(saved.default_page, modstudio_core::config::DefaultPage::GameBanana);
    assert_eq!(saved.tray_memory_release.delay(), Some(Duration::ZERO));
    assert!(saved.reopen_default_page);
    assert!(!saved.close_to_tray);
    cx.simulate_resize(size(px(1280.), px(1080.)));
    window.settle(cx);
    let library = cx.debug_bounds("set-nav-preferences").unwrap();
    cx.simulate_click(library.center(), Modifiers::default());
    window.settle(cx);
    let updates = cx.debug_bounds("set-toggle-mod-updates").unwrap();
    let verify = cx.debug_bounds("set-toggle-verify-mods-on-launch").unwrap();
    assert!(updates.bottom() < verify.top());
    assert!(cx.debug_bounds("set-exempt-groups-trigger").unwrap().bottom() < updates.top());
    assert!(AppConfigData::load(&path, &games).unwrap().check_mod_updates);
    for expected in [false, true] {
        cx.simulate_click(updates.center(), Modifiers::default());
        window.settle(cx);
        let saved = AppConfigData::load(&path, &games).unwrap();
        assert_eq!(saved.check_mod_updates, expected);
        assert_ne!(saved.verify_mods_on_launch, expected);
        cx.simulate_click(verify.center(), Modifiers::default());
        window.settle(cx);
        let saved = AppConfigData::load(&path, &games).unwrap();
        assert_eq!(saved.verify_mods_on_launch, expected);
        assert_eq!(saved.check_mod_updates, expected);
        cx.update(|_, c| {
            assert_eq!(Session::config(c).verify_mods_on_launch, expected);
            assert_eq!(Session::config(c).check_mod_updates, expected);
        });
    }

    cx.simulate_resize(size(px(940.), px(660.)));
    window.settle(cx);
    let position = cx.debug_bounds("模组库").unwrap().center();
    cx.simulate_event(ScrollEvent {
        position,
        delta: ScrollDelta::Lines(point(0., -38.)),
        ..Default::default()
    });
    window.settle(cx);
    let browse = cx.debug_bounds("set-browse-exports").unwrap();
    assert!(browse.bottom() < px(660.));
    let input = point(browse.left() - px(40.), browse.center().y);
    cx.simulate_click(input, Modifiers::default());
    cx.simulate_keystrokes("ctrl-a");
    cx.simulate_input(r"F:\Exports");
    let general = cx.debug_bounds("set-nav-general").unwrap();
    cx.simulate_click(general.center(), Modifiers::default());
    window.settle(cx);
    let saved = AppConfigData::load(&path, &games).unwrap();
    assert_eq!(saved.workbench_exports, r"F:\Exports");
    assert!(saved.check_mod_updates && saved.verify_mods_on_launch);
    fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn random_switch_persists_and_preserves_the_library_selection(cx: &mut gpui::TestAppContext) {
    use std::fs;
    use std::path::PathBuf;

    use modstudio_core::config::{AppConfigData, AppConfigPatch, GameRules, update_config};

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap()
        .join(".tmp")
        .join(format!("random-switch-{}", uuid::Uuid::new_v4()));
    let games = GameRules::discover(&root).unwrap();
    let path = root.join("config.ini");
    fs::write(&path, "[Preferences]\r\nlast_game=nte\r\n").unwrap();
    let config = update_config(
        &AppConfigData::load(&path, &games).unwrap(),
        AppConfigPatch {
            mods_directory: Some(root.join("Mods").display().to_string()),
            backups_directory: Some(root.join("Backups").display().to_string()),
            categories: Some(vec!["角色".into()]),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(config.random_on_launch_enabled);
    fs::create_dir_all(root.join("Backups/角色-组000-A")).unwrap();
    let (window, cx) = TestWindow::open(cx);
    cx.update(|_, c| c.background_executor().allow_parking());
    window.edit(cx, |_, _, c| c.global_mut::<Session>().config = config);
    populate_library(&window, cx);
    window.settle(cx);
    let click = |id: &'static str, cx: &mut VisualTestContext| {
        let bounds = cx.debug_bounds(id).unwrap_or_else(|| panic!("未找到控件：{id}"));
        cx.simulate_click(bounds.center(), Modifiers::default());
        window.settle(cx);
    };
    click("group-random-角色-组000", cx);
    wait_for_mod_job(cx);
    click("mod-random-exclude-角色-组000-A", cx);
    wait_for_mod_job(cx);
    click("mod-random-pin-角色-组000-A", cx);
    wait_for_mod_job(cx);
    click("nav-set", cx);
    click("set-nav-preferences", cx);
    for enabled in [false, true] {
        click("set-toggle-random-on-launch", cx);
        assert_eq!(AppConfigData::load(&path, &games).unwrap().random_on_launch_enabled, enabled);
        click("nav-mods", cx);
        assert_eq!(cx.debug_bounds("mod-act-角色-组000-A").is_some(), !enabled);
        assert_eq!(cx.debug_bounds("group-random-角色-组000").is_some(), enabled);
        assert_eq!(cx.debug_bounds("mod-random-exclude-角色-组000-A").is_some(), enabled);
        assert_eq!(cx.debug_bounds("mod-random-pin-角色-组000-A").is_some(), enabled);
        cx.update(|_, c| assert!(window.app.read(c).pages.library.read(c).mods[0].random_excluded));
        click("nav-set", cx);
    }
    click("nav-mods", cx);
    // 再次点击图钉应取消固定，验证切回全局开关后内存与持久化状态一致保留。
    click("mod-random-pin-角色-组000-A", cx);
    wait_for_mod_job(cx);
    assert!(
        modstudio_mods::scanner::scan_for_display(&root.join("Backups"), &root.join("Mods"))
            .unwrap()
            .random_next_launch
            .is_empty()
    );
    fs::remove_dir_all(root).unwrap();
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
        a.settings_page(w, c).update(c, |page, cx| {
            page.section = SettingsSection::Preferences;
            page.set_groups(Some(vec!["组000".into()]), cx);
        });
    });
    window.settle(cx);
    let trigger = cx.debug_bounds("set-exempt-groups-trigger").unwrap().center();
    cx.simulate_click(trigger, Modifiers::default());
    window.settle(cx);
    assert!(cx.debug_bounds("set-exempt-groups-options").is_some());
    cx.update(|_, c| assert!(gpui::base::GlobalState::is_in_deferred_context(c)));
    window.take_hits(cx);
    cx.simulate_event(ScrollEvent {
        position: outside,
        delta: ScrollDelta::Lines(point(0., -1.)),
        ..Default::default()
    });
    cx.simulate_mouse_down(outside, MouseButton::Right, Modifiers::default());
    cx.simulate_mouse_up(outside, MouseButton::Right, Modifiers::default());
    window.settle(cx);
    assert!(cx.debug_bounds("set-exempt-groups-options").is_none());
    cx.update(|_, c| assert!(!gpui::base::GlobalState::is_in_deferred_context(c)));

    cx.simulate_click(trigger, Modifiers::default());
    window.settle(cx);
    assert!(cx.debug_bounds("set-exempt-groups-options").is_some());
    window.take_hits(cx);
    cx.simulate_click(outside, Modifiers::default());
    window.settle(cx);
    assert!(cx.debug_bounds("set-exempt-groups-options").is_none());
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
    let arrow = cx.debug_bounds("set-exempt-groups-trigger-arrow").unwrap();
    assert_eq!(button.right() - arrow.right(), px(15.));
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
    assert_eq!(list.top(), button.bottom().round() + px(9.));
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
fn settings_picker_persists_each_toggle_and_clears_all(cx: &mut gpui::TestAppContext) {
    use std::fs;
    use std::path::PathBuf;

    use modstudio_core::config::{AppConfigData, GameRules};

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../.tmp")
        .join(format!("exempt-groups-{}", std::process::id()));
    let games = GameRules::discover(&root).unwrap();
    let global = root.join("config.ini");
    let config = AppConfigData::load(&global, &games).unwrap();
    let (window, cx) = TestWindow::open(cx);
    cx.simulate_resize(size(px(1280.), px(1080.)));
    window.edit(cx, |app, w, cx| {
        cx.global_mut::<Session>().config = config;
        app.active_page = AppPage::Settings;
        app.settings_page(w, cx)
            .update(cx, |page, _| page.section = SettingsSection::Preferences);
    });
    window.edit(cx, |app, w, cx| {
        app.settings_page(w, cx).update(cx, |page, cx| {
            page.set_groups(Some(vec!["组000".into(), "组001".into()]), cx);
        });
    });
    window.settle(cx);
    let click = |id: &'static str, cx: &mut VisualTestContext| {
        let row = cx
            .debug_bounds(id)
            .unwrap_or_else(|| panic!("未找到控件：{id}"));
        cx.simulate_click(row.center(), Modifiers::default());
        cx.run_until_parked();
    };
    click("set-exempt-groups-trigger", cx);
    window.settle(cx);
    click("set-exempt-group::组000", cx);
    let label = cx.debug_bounds("set-exempt-group::组000-label").unwrap();
    let check = cx.debug_bounds("set-exempt-group::组000-check").unwrap();
    assert!(check.left() > label.right());
    click("set-exempt-group::组001", cx);
    let saved = || {
        AppConfigData::load(&global, &games)
            .unwrap()
            .exclusive_install_exempt_groups
    };
    assert_eq!(saved(), ["组000", "组001"]);
    click("set-exempt-group::组000", cx);
    assert_eq!(saved(), ["组001"]);
    assert!(cx.debug_bounds("set-exempt-group::组000-check").is_none());
    assert!(cx.debug_bounds("set-exempt-group::组001-check").is_some());
    click("set-exempt-groups-clear", cx);
    window.settle(cx);
    assert!(saved().is_empty());
    assert!(cx.debug_bounds("set-exempt-groups-options").is_none());
    fs::remove_dir_all(root).unwrap();
}
