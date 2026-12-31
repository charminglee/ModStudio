use std::fs;
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use modstudio_core::config::{AppConfigData, AppConfigPatch, GameRules, update_config};
use modstudio_core::logger::AppLogger;
use modstudio_core::window_state::SavedWindowState;
use nyui::gpui::{self, AppContext as _};

use super::super::{ModStudioApp, Session, Tray};

fn finish_launch(cx: &mut gpui::TestAppContext) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        cx.run_until_parked();
        if cx.read(|cx| cx.global::<Session>().busy_activity.is_none()) {
            return;
        }
        assert!(Instant::now() < deadline, "等待托盘启动任务超时");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[gpui::test]
fn tray_launch_prepares_only_the_requested_game_without_opening_a_window(cx: &mut gpui::TestAppContext) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap()
        .join(".tmp")
        .join(format!("tray-launch-{}", uuid::Uuid::new_v4()));
    let backup = root.join("备份");
    let mods = root.join("模组");
    let launcher = root.join("test-launcher.exe");
    fs::create_dir_all(backup.join("角色-A")).unwrap();
    fs::create_dir_all(mods.join("角色-A")).unwrap();
    for ext in ["pak", "ucas", "utoc"] {
        fs::write(backup.join(format!("角色-A/Mod_P.{ext}")), b"test").unwrap();
    }
    let lock = fs::File::options()
        .write(true)
        .create_new(true)
        .share_mode(1)
        .open(&launcher)
        .unwrap();
    for (id, name, theme) in [("nte", "异环", "NTE"), ("sp", "白银之城", "SP")] {
        let dir = root.join("games").join(id);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("game.ini"),
            format!(
                "[Game]\r\nversion=1\r\nname={name}\r\ntheme={theme}\r\n[Mods]\r\nformat=ue_iostore\r\n[Process]\r\nnames=ModStudioTestGame.exe\r\n"
            ),
        )
        .unwrap();
    }
    let games = GameRules::discover(&root).unwrap();
    let path = root.join("config.ini");
    let current = AppConfigData::load(&path, &games).unwrap();
    let mut other = current.clone();
    other.game = games.iter().find(|game| game.id == "sp").unwrap().clone();
    let other = update_config(
        &other,
        AppConfigPatch {
            game_launcher: Some(launcher.display().to_string()),
            mods_directory: Some(mods.display().to_string()),
            backups_directory: Some(backup.display().to_string()),
            random_on_launch_enabled: Some(false),
            verify_mods_on_launch: Some(true),
            ..Default::default()
        },
    )
    .unwrap();
    let original = fs::read_to_string(&path).unwrap();
    assert!(original.contains("last_game=nte"));
    let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
    cx.update(|cx| {
        Session::start(runtime.handle().clone(), cx);
        cx.set_global(Tray::default());
        cx.background_executor().allow_parking();
        let session = cx.global_mut::<Session>();
        session
            .games
            .retain(|game| matches!(game.rules.id.as_str(), "nte" | "sp"));
        session.config = current;
        session.games[0].rules = session.config.game.clone();
        session.games[1].rules = other.game.clone();
        let target = Arc::make_mut(&mut session.games[1].rules);
        let exe = std::env::current_exe().unwrap();
        target.processes = vec![exe.file_name().unwrap().to_string_lossy().into_owned()];
        Tray::launch(1, cx);
        assert!(cx.global::<Session>().busy_activity.is_none());

        cx.global_mut::<Session>().games[1].rules = other.game;
        Tray::launch(1, cx);
        assert!(cx.global::<Session>().busy_activity.is_some());
        Tray::launch(1, cx);
    });
    finish_launch(cx);
    assert!(cx.windows().is_empty());
    cx.read(|cx| {
        let session = cx.global::<Session>();
        assert_eq!(session.game, 0);
        assert_eq!(session.config.game.id, "nte");
    });
    assert_eq!(fs::read_to_string(&path).unwrap(), original);
    assert_eq!(fs::read(mods.join("角色-A/Mod_P.pak")).unwrap(), b"test");
    let launch_message = format!("正在启动游戏：{}", launcher.display());
    let logs = AppLogger::global().snapshot();
    assert_eq!(logs.iter().filter(|entry| entry.message == launch_message).count(), 1);
    drop(lock);
    fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn tray_launch_keeps_the_existing_window_hidden(cx: &mut gpui::TestAppContext) {
    let launcher = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../.tmp")
        .join(format!("tray-hidden-{}.exe", uuid::Uuid::new_v4()));
    fs::create_dir_all(launcher.parent().unwrap()).unwrap();
    let lock = fs::File::options()
        .write(true)
        .create_new(true)
        .share_mode(0)
        .open(&launcher)
        .unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    cx.update(|cx| {
        Session::start(runtime.handle().clone(), cx);
        cx.background_executor().allow_parking();
        let session = cx.global_mut::<Session>();
        session.config.game_launcher = launcher.display().to_string();
        session.config.mods_directory.clear();
        let game = Arc::make_mut(&mut session.config.game);
        game.processes = vec!["ModStudioTestGame.exe".into()];
        game.process_fragments.clear();
        session.games[0].rules = session.config.game.clone();
    });
    cx.add_window(|window, cx| {
        let app = cx.new(|cx| ModStudioApp::new(window, cx, SavedWindowState::default()));
        cx.set_global(Tray {
            main: Some((window.window_handle(), app.downgrade())),
            ..Default::default()
        });
        app.update(cx, |app, cx| app.schedule_release(window, cx));
        gpui::base::Root::new(app, window, cx)
    });
    cx.update(|cx| {
        Tray::launch(0, cx);
        assert!(cx.global::<Session>().busy_activity.is_some());
    });
    finish_launch(cx);
    cx.read(|cx| {
        let (_, view) = cx.global::<Tray>().main.as_ref().unwrap();
        let app = view.upgrade().unwrap();
        assert!(app.read(cx).in_tray);
        assert!(app.read(cx).release_task.is_some());
        assert_eq!(cx.global::<Session>().game, 0);
    });
    drop(lock);
    fs::remove_file(launcher).unwrap();
}
