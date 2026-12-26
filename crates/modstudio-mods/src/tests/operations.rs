use super::*;
use crate::repository::{RandomSetting, set_random_on_launch};

#[test]
fn silver_palace_retry_targets_both_clients_and_excludes_launcher() {
    let game = GameRules::parse("sp", include_str!("../../../../assets/games/sp/game.ini")).unwrap();
    let snapshot = [
        "SilverPalaceLauncherCN.exe",
        "SilverPalaceClient.exe",
        "SilverPalaceClient-Win64-Shipping.exe",
        "SilverPalaceMonitorCN.exe",
    ]
    .into_iter()
    .map(|name| (std::process::id(), name.to_owned()));
    let captured = RunningGame::capture(&game, snapshot).unwrap();
    assert_eq!(
        captured.names(),
        "SilverPalaceClient.exe、SilverPalaceClient-Win64-Shipping.exe"
    );
    assert!(captured.terminate().is_err());
}

#[test]
fn terminate_all_captured_game_processes_in_one_retry() {
    let spawn = || {
        std::process::Command::new("pwsh")
            .args(["-NoProfile", "-Command", "Start-Sleep -Seconds 10"])
            .spawn()
            .unwrap()
    };
    let mut first = spawn();
    let mut second = spawn();
    let mut game = (*AppConfigData::default().game).clone();
    game.processes = vec!["pwsh.exe".into()];
    game.process_fragments.clear();
    let ids = [first.id(), second.id()];
    let snapshot = running_processes().filter(|(pid, _)| ids.contains(pid));
    let captured = RunningGame::capture(&game, snapshot).unwrap();
    assert_eq!(captured.processes.len(), 2);
    assert!(RunningGame::open(first.id(), "another.exe").is_err());
    let mut later = spawn();
    captured.terminate().unwrap();
    assert_eq!(first.wait().unwrap().code(), Some(1));
    assert_eq!(second.wait().unwrap().code(), Some(1));
    assert!(later.try_wait().unwrap().is_none());
    later.kill().unwrap();
    later.wait().unwrap();
}

#[test]
fn exclusive_install_uninstalls_same_group_and_respects_exempt() {
    let tmp = tempfile::tempdir().unwrap();
    let paths = RepoPaths {
        backups_dir: tmp.path().join("Backups"),
        mods_dir: tmp.path().join("Paks").join("~mods"),
    };
    fs::create_dir_all(&paths.backups_dir).unwrap();
    fs::create_dir_all(&paths.mods_dir).unwrap();

    for name in ["黑羽-泳装-白", "黑羽-泳装-黑", "黑羽-UI-一", "黑羽-UI-二"] {
        let dir = paths.backups_dir.join(name);
        fs::create_dir_all(&dir).unwrap();
        for ext in ["pak", "ucas", "utoc"] {
            fs::write(dir.join(format!("m_P.{ext}")), "data").unwrap();
        }
    }
    let mut config = AppConfigData {
        backups_directory: paths.backups_dir.display().to_string(),
        mods_directory: paths.mods_dir.display().to_string(),
        categories: vec!["黑羽".into()],
        exclusive_install_exempt_groups: vec!["UI".into()],
        ..Default::default()
    };
    let game = std::sync::Arc::make_mut(&mut config.game);
    game.processes.clear();
    game.process_fragments.clear();

    let list = scan_mod_library(&paths.backups_dir, &paths.mods_dir).unwrap();
    let white = list.iter().find(|m| m.name == "黑羽-泳装-白").unwrap();
    assert!(install_mod_exclusively(&config, &white.name, |_, _| {}).success);
    assert!(paths.mods_dir.join("黑羽-泳装-白").is_dir());

    // 安装同组「黑羽-泳装-黑」时应自动卸载「黑羽-泳装-白」
    let list = scan_mod_library(&paths.backups_dir, &paths.mods_dir).unwrap();
    let black = list.iter().find(|m| m.name == "黑羽-泳装-黑").unwrap();
    let occupied = paths.mods_dir.join(&black.name);
    fs::write(&occupied, "occupied").unwrap();
    assert!(!install_mod_exclusively(&config, &black.name, |_, _| {}).success);
    assert!(paths.mods_dir.join("黑羽-泳装-白").is_dir());
    fs::remove_file(&occupied).unwrap();
    use std::os::windows::fs::OpenOptionsExt;
    let lock = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(paths.backups_dir.join(crate::logic::MANIFEST_FILE_NAME))
        .unwrap();
    assert!(!install_mod_exclusively(&config, &black.name, |_, _| {}).success);
    assert!(paths.mods_dir.join("黑羽-泳装-白").is_dir());
    assert!(!occupied.exists());
    drop(lock);
    assert!(install_mod_exclusively(&config, &black.name, |_, _| {}).success);
    assert!(!paths.mods_dir.join("黑羽-泳装-白").exists());
    assert!(paths.mods_dir.join("黑羽-泳装-黑").is_dir());

    // 豁免组「UI」应允许同时安装两个
    let list = scan_mod_library(&paths.backups_dir, &paths.mods_dir).unwrap();
    let ui1 = list.iter().find(|m| m.name == "黑羽-UI-一").unwrap();
    let ui2 = list.iter().find(|m| m.name == "黑羽-UI-二").unwrap();
    assert!(install_mod_exclusively(&config, &ui1.name, |_, _| {}).success);
    assert!(install_mod_exclusively(&config, &ui2.name, |_, _| {}).success);
    assert!(paths.mods_dir.join("黑羽-UI-一").is_dir());
    assert!(paths.mods_dir.join("黑羽-UI-二").is_dir());
}

#[test]
fn batch_requires_all_choices_before_any_write() {
    let tmp = tempfile::tempdir().unwrap();
    let paths = RepoPaths {
        backups_dir: tmp.path().join("backup"),
        mods_dir: tmp.path().join("Paks/mods"),
    };
    let mut config = AppConfigData {
        backups_directory: paths.backups_dir.display().to_string(),
        mods_directory: paths.mods_dir.display().to_string(),
        categories: vec!["黑羽".into()],
        exclusive_install_exempt_groups: vec![],
        ..Default::default()
    };
    fs::create_dir_all(&paths.mods_dir).unwrap();
    let game = std::sync::Arc::make_mut(&mut config.game);
    game.processes.clear();
    game.process_fragments.clear();
    let names = ["黑羽-A-白", "黑羽-A-黑", "黑羽-B-白", "黑羽-B-黑", "独立"];
    for name in names {
        let dir = paths.backups_dir.join(name);
        fs::create_dir_all(&dir).unwrap();
        for ext in ["pak", "ucas", "utoc"] {
            fs::write(dir.join(format!("m_P.{ext}")), "old").unwrap();
        }
    }
    let request = BatchInstall {
        scope: InstallScope::Selected(names.iter().rev().map(|s| s.to_string()).collect()),
        conflicts: vec![],
    };
    let mut req = execute_install(&config, request, |_, _| {}).unwrap_err();
    assert_eq!(req.conflicts.len(), 2);
    req.conflicts[0].selected = Some(names[1].into());
    let mut req = execute_install(&config, req, |_, _| {}).unwrap_err();
    assert_eq!(req.pending().unwrap().0, 1);
    assert_eq!(fs::read_dir(&paths.mods_dir).unwrap().count(), 0);
    req.conflicts[1].selected = Some(names[2].into());
    assert!(execute_install(&config, req, |_, _| {}).unwrap().success);
    for (i, name) in names.iter().enumerate() {
        assert_eq!(paths.mods_dir.join(name).exists(), matches!(i, 1 | 2 | 4));
    }
    config.exclusive_install_exempt_groups = vec!["A".into()];
    let req = execute_install(
        &config,
        BatchInstall {
            scope: InstallScope::Category(ALL_CATEGORY.into()),
            conflicts: vec![],
        },
        |_, _| {},
    )
    .unwrap_err();
    assert_eq!(req.conflicts.len(), 1);
    assert_eq!(req.conflicts[0].group, "B");
    let selected: Vec<_> = names.map(String::from).into();
    for action in [
        BatchModAction::Uninstall,
        BatchModAction::MarkInvalid,
        BatchModAction::UnmarkInvalid,
        BatchModAction::Remove,
    ] {
        let res = run_batch_mod_action(&config, action, &selected, |_, _| {});
        assert!(res.success, "{}", res.message);
        let items = scan_mod_library(&paths.backups_dir, &paths.mods_dir).unwrap();
        if action == BatchModAction::Remove {
            assert!(items.is_empty());
        } else {
            assert_eq!(items.len(), 5);
            assert!(
                items.iter().all(|item| !item.installed
                    && item.invalid == (action == BatchModAction::MarkInvalid))
            );
        }
    }
}

#[test]
fn migrate_backups_moves_directory_and_rejects_nested() {
    let tmp = tempfile::tempdir().unwrap();
    let old_dir = tmp.path().join("old_backups");
    let new_dir = tmp.path().join("new_backups");
    let cfg = tmp.path().join("config.ini");
    fs::create_dir_all(old_dir.join("mod_a")).unwrap();
    fs::write(old_dir.join("mod_a").join("a_P.pak"), "hello").unwrap();
    fs::write(&cfg, "[Paths]\n").unwrap();

    // 禁止嵌套目录
    assert!(migrate_backups(&old_dir, &old_dir.join("sub"), &cfg).is_err());

    // 正常迁移
    migrate_backups(&old_dir, &new_dir, &cfg).unwrap();
    assert!(!old_dir.exists());
    assert!(new_dir.join("mod_a").join("a_P.pak").is_file());
}

#[test]
fn running_game_protects_installed_mods_and_allows_library_edits() {
    let tmp = tempfile::tempdir().unwrap();
    let backup = tmp.path().join("backup");
    let mods = tmp.path().join("Paks/mods");
    let mut config = AppConfigData {
        backups_directory: backup.display().to_string(),
        mods_directory: mods.display().to_string(),
        categories: vec!["黑羽".into()],
        exclusive_install_exempt_groups: vec![],
        ..Default::default()
    };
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
    fs::create_dir_all(&mods).unwrap();
    let first = "黑羽-A-白";
    let other = "黑羽-A-黑";
    for name in [first, other, "独立"] {
        let dir = backup.join(name);
        fs::create_dir_all(&dir).unwrap();
        for ext in ["pak", "ucas", "utoc"] {
            fs::write(dir.join(format!("m_P.{ext}")), name).unwrap();
        }
    }
    assert!(install_mod_exclusively(&config, first, |_, _| {}).success);
    assert!(!install_mod_exclusively(&config, first, |_, _| {}).success);
    let blocked = install_mod_exclusively(&config, other, |_, _| {});
    assert!(blocked.blocking_game.is_some());
    let result = run_batch_mod_action(
        &config,
        BatchModAction::Install,
        &[other.into(), "独立".into()],
        |_, _| {},
    );
    assert!(!result.success);
    assert_eq!(result.failed_names, [other]);
    assert!(result.blocking_game.is_some());
    assert!(mods.join("独立").is_dir());
    assert!(!mods.join(other).exists());
    let items = scan_mod_library(&backup, &mods).unwrap();
    let installed = items.iter().find(|m| m.name == first).unwrap();
    if crate::archive::find_7zip_executable().is_some() {
        let archive = tmp.path().join("add.zip");
        let source = items.iter().find(|m| m.name == other).unwrap();
        let export = repository::export_archive(source, &archive, |_| {});
        assert!(export.success, "{}", export.message);
        let added = repository::add_from_archive(&config, installed, &archive, false);
        assert!(
            !added.success && added.message.contains("游戏进程"),
            "{}",
            added.message
        );
        assert!(added.blocking_game.is_some());
        assert!(archive.is_file());
        assert_eq!(
            fs::read_to_string(backup.join(first).join("m_P.pak")).unwrap(),
            first
        );
        assert_eq!(
            fs::read_to_string(mods.join(first).join("m_P.pak")).unwrap(),
            first
        );
        let exported = tmp.path().join("export.zip");
        assert!(repository::export_archive(installed, &exported, |_| {}).success);
        let added = repository::add_from_archive(&config, source, &exported, false);
        assert!(added.success, "{}", added.message);
        assert_eq!(
            fs::read_to_string(backup.join(other).join("m_P.pak")).unwrap(),
            first
        );
        let mut stopped = config.clone();
        std::sync::Arc::make_mut(&mut stopped.game)
            .processes
            .clear();
        let added = repository::add_from_archive(&stopped, installed, &archive, false);
        assert!(added.success, "{}", added.message);
        assert_eq!(
            fs::read_to_string(mods.join(first).join("m_P.pak")).unwrap(),
            other
        );
    }
    let result = run_batch_mod_action(
        &config,
        BatchModAction::Remove,
        &[first.into(), other.into()],
        |_, _| {},
    );
    assert!(!result.success);
    assert_eq!(result.failed_names, [first]);
    assert!(result.blocking_game.is_some());
    assert!(mods.join(first).exists());
    assert!(backup.join(first).exists());
    assert!(!backup.join(other).exists());

    std::sync::Arc::make_mut(&mut config.game).processes.clear();
    fs::create_dir(backup.join(other)).unwrap();
    let retried = run_batch_mod_action(&config, BatchModAction::Remove, &result.failed_names, |_, _| {});
    assert!(retried.success, "{}", retried.message);
    assert!(backup.join(other).is_dir());
    assert!(!backup.join(first).exists());
    assert!(!mods.join(first).exists());
}

#[test]
fn batch_install_retry_only_replays_failed_targets() {
    let root = tempfile::tempdir().unwrap();
    let backup = root.path().join("backup");
    let mods = root.path().join("Paks/mods");
    let mut config = AppConfigData {
        backups_directory: backup.display().to_string(),
        mods_directory: mods.display().to_string(),
        ..Default::default()
    };
    let game = std::sync::Arc::make_mut(&mut config.game);
    game.processes.clear();
    game.process_fragments.clear();
    fs::create_dir_all(&mods).unwrap();
    let names = ["目标".to_owned(), "无关".to_owned()];
    let install = |names: &[String]| run_batch_mod_action(&config, BatchModAction::Install, names, |_, _| {});
    assert!(install(&names).message.starts_with("无法读取模组备份目录："));
    for name in &names {
        fs::create_dir_all(backup.join(name)).unwrap();
        for ext in ["pak", "ucas", "utoc"] {
            fs::write(backup.join(name).join(format!("Mod_P.{ext}")), name).unwrap();
        }
    }
    let missing = backup.join("目标/Mod_P.ucas");
    fs::remove_file(&missing).unwrap();
    let result = install(&names);
    assert_eq!(result.failed_names, ["目标"]);
    assert!(result.blocking_game.is_none());
    assert!(mods.join("无关").exists());
    fs::write(missing, "目标").unwrap();
    fs::remove_dir_all(mods.join("无关")).unwrap();
    let retried = install(&result.failed_names);
    assert!(retried.success, "{}", retried.message);
    assert!(mods.join("目标/Mod_P.pak").is_file());
    assert!(!mods.join("无关").exists());
}

fn random_library(names: &[&str]) -> (tempfile::TempDir, AppConfigData, RepoPaths) {
    let root = tempfile::tempdir().unwrap();
    let mut config = AppConfigData {
        backups_directory: root.path().join("备份").display().to_string(),
        mods_directory: root.path().join("Paks/~mods").display().to_string(),
        categories: vec!["黑羽".into(), "薄荷".into()],
        exclusive_install_exempt_groups: vec!["UI".into()],
        ..Default::default()
    };
    let game = std::sync::Arc::make_mut(&mut config.game);
    game.processes = vec!["ModStudioTestGame.exe".into()];
    game.process_fragments.clear();
    let paths = RepoPaths::from_config(&config);
    fs::create_dir_all(&paths.mods_dir).unwrap();
    for name in names {
        let dir = paths.backups_dir.join(name);
        fs::create_dir_all(&dir).unwrap();
        for ext in ["pak", "ucas", "utoc"] {
            fs::write(dir.join(format!("M_P.{ext}")), name).unwrap();
        }
    }
    (root, config, paths)
}

fn launch_install() -> BatchInstall {
    BatchInstall {
        scope:     InstallScope::RandomOnLaunch,
        conflicts: Vec::new(),
    }
}

#[test]
fn random_launch_draws_only_enabled_valid_candidates_in_each_exclusive_group() {
    let names = [
        "黑羽-泳装-白",
        "黑羽-泳装-黑",
        "黑羽-泳装-灰",
        "黑羽-泳装-蓝",
        "薄荷-泳装",
        "黑羽-UI",
        "独立",
    ];
    let (_root, config, paths) = random_library(&names);
    let initial = execute_install(&config, launch_install(), |_, _| panic!()).unwrap();
    assert!(initial.success && initial.message.is_empty());
    assert!(install_mod_exclusively(&config, names[0], |_, _| {}).success);
    for key in ["黑羽-泳装", "薄荷-泳装", "黑羽-UI"] {
        assert!(set_random_on_launch(&paths, &RandomSetting::Group(key.into()), true).success);
    }
    assert!(set_random_on_launch(&paths, &RandomSetting::ExcludeMod(names[2].into()), true).success);
    let scan = || scan_mod_library(&paths.backups_dir, &paths.mods_dir).unwrap();
    let invalid = scan().into_iter().find(|m| m.name == names[3]).unwrap();
    assert!(repository::set_invalid(&paths, &invalid, true).success);
    let all = scan();
    let groups = load_manifest(&paths.backups_dir).unwrap().random_groups;
    let mut drawn = HashSet::new();
    let pinned = BTreeMap::new();
    fastrand::seed(2026);
    for _ in 0..16 {
        let mut request = launch_install();
        let targets = request.resolve(
            &all,
            &config.categories,
            &config.exclusive_install_exempt_groups,
            &groups,
            &pinned,
        );
        assert!(request.pending().is_none());
        assert_eq!(targets.len(), 2);
        assert!(targets.iter().any(|m| m.name == names[4]));
        for item in targets {
            drawn.insert(item.name.as_str());
        }
    }
    assert_eq!(drawn, HashSet::from([names[0], names[1], names[4]]));
}

#[test]
fn legacy_flags_stay_off_and_new_mods_join_only_their_enabled_group() {
    let old = "黑羽-原皮-白";
    let other = "薄荷-原皮-黑";
    let new = "黑羽-原皮-新";
    let (_root, config, paths) = random_library(&[old, other]);
    let manifest_path = paths.backups_dir.join(crate::logic::MANIFEST_FILE_NAME);
    fs::write(&manifest_path, r#"{"mods":{"黑羽-原皮-白":{"randomOnLaunch":true}}}"#).unwrap();
    let launch = || execute_install(&config, launch_install(), |_, _| {}).unwrap();
    assert!(launch().message.is_empty());
    assert!(!paths.mods_dir.join(old).exists());
    let group = RandomSetting::Group("黑羽-原皮".into());
    assert!(set_random_on_launch(&paths, &group, true).success);
    let excluded = RandomSetting::ExcludeMod(old.into());
    assert!(set_random_on_launch(&paths, &excluded, true).success);
    assert!(launch().message.is_empty());
    assert!(!paths.mods_dir.join(other).exists());
    let dir = paths.backups_dir.join(new);
    fs::create_dir_all(&dir).unwrap();
    for ext in ["pak", "ucas", "utoc"] {
        fs::write(dir.join(format!("M_P.{ext}")), new).unwrap();
    }
    assert!(launch().success);
    assert!(paths.mods_dir.join(new).join("M_P.pak").is_file());
    assert!(!paths.mods_dir.join(old).exists() && !paths.mods_dir.join(other).exists());
    assert!(set_random_on_launch(&paths, &group, false).success);
    assert!(launch().message.is_empty());
    assert!(paths.mods_dir.join(new).exists());
    assert!(set_random_on_launch(&paths, &group, true).success);
    let scan = crate::scanner::scan_for_display(&paths.backups_dir, &paths.mods_dir).unwrap();
    assert!(scan.random_groups.contains("黑羽-原皮"));
    assert!(scan.items.iter().find(|item| item.name == old).unwrap().random_excluded);
    assert!(set_random_on_launch(&paths, &excluded, false).success);
    assert!(!load_manifest(&paths.backups_dir).unwrap().mods[old].random_excluded);
}

#[test]
fn random_launch_replaces_excluded_installs_and_skips_the_current_pick() {
    let old = "黑羽-泳装-白";
    let new = "黑羽-泳装-黑";
    let other = "薄荷-泳装";
    let (_root, mut config, paths) = random_library(&[old, new, other]);
    config.random_on_launch_enabled = false;
    assert!(install_mod_exclusively(&config, old, |_, _| {}).success);
    for key in ["黑羽-泳装", "薄荷-泳装"] {
        assert!(set_random_on_launch(&paths, &RandomSetting::Group(key.into()), true).success);
    }
    assert!(set_random_on_launch(&paths, &RandomSetting::ExcludeMod(old.into()), true).success);
    let skipped = execute_install(&config, launch_install(), |_, _| panic!()).unwrap();
    assert!(skipped.success && skipped.message.is_empty());
    assert!(paths.mods_dir.join(old).is_dir());
    assert!(!paths.mods_dir.join(new).exists() && !paths.mods_dir.join(other).exists());
    config.random_on_launch_enabled = true;
    let mut progress = 0;
    let result = execute_install(&config, launch_install(), |_, pct| progress = pct).unwrap();
    assert!(result.success, "{}", result.message);
    assert_eq!(progress, 100);
    assert!(!paths.mods_dir.join(old).exists());
    for name in [new, other] {
        assert_eq!(
            fs::read_to_string(paths.mods_dir.join(name).join("M_P.pak")).unwrap(),
            name
        );
    }
    assert!(
        execute_install(&config, launch_install(), |_, _| panic!())
            .unwrap()
            .success
    );
    let manifest = load_manifest(&paths.backups_dir).unwrap();
    assert_eq!(manifest.mods[old].history[1].action, "uninstalled");
    for name in [new, other] {
        assert_eq!(manifest.mods[name].history.len(), 1);
        assert_eq!(manifest.mods[name].history[0].action, "installed");
        assert!(!manifest.mods[name].random_excluded);
    }
}

#[test]
fn random_launch_failure_preserves_the_previous_install_and_continues_other_groups() {
    let old = "黑羽-A-白";
    let broken = "黑羽-A-黑";
    let good = "黑羽-B";
    let missing = "黑羽-C";
    let (_root, config, paths) = random_library(&[old, broken, good, missing]);
    assert!(install_mod_exclusively(&config, old, |_, _| {}).success);
    for key in ["黑羽-A", "黑羽-B", "黑羽-C"] {
        assert!(set_random_on_launch(&paths, &RandomSetting::Group(key.into()), true).success);
    }
    assert!(set_random_on_launch(&paths, &RandomSetting::ExcludeMod(old.into()), true).success);
    fs::remove_file(paths.backups_dir.join(broken).join("M_P.utoc")).unwrap();
    fs::remove_file(paths.backups_dir.join(missing).join("M_P.ucas")).unwrap();
    let result = execute_install(&config, launch_install(), |_, _| {}).unwrap();
    assert!(!result.success);
    assert_eq!(result.failed_names, [broken, missing]);
    for name in [broken, missing] {
        assert!(result.message.contains(name));
        assert!(!paths.mods_dir.join(name).exists());
    }
    assert!(paths.mods_dir.join(old).join("M_P.pak").is_file());
    assert!(paths.mods_dir.join(good).join("M_P.pak").is_file());
}

#[test]
fn random_launch_rechecks_for_a_running_game_before_writing() {
    let name = "黑羽-A";
    let (_root, mut config, paths) = random_library(&[name]);
    assert!(set_random_on_launch(&paths, &RandomSetting::Group(name.into()), true).success);
    let exe = std::env::current_exe().unwrap();
    std::sync::Arc::make_mut(&mut config.game).processes =
        vec![exe.file_name().unwrap().to_string_lossy().into_owned()];
    let result = execute_install(&config, launch_install(), |_, _| panic!()).unwrap();
    assert!(result.blocking_game.is_some());
    assert!(!paths.mods_dir.join(name).exists());
}

#[test]
fn launch_verifies_only_installed_files_even_without_random_switching() {
    let name = "独立";
    let (_root, mut config, paths) = random_library(&[name, "未安装"]);
    config.random_on_launch_enabled = false;
    let src = paths.backups_dir.join(name);
    let dst = paths.mods_dir.join(name);
    fs::create_dir(src.join("子目录")).unwrap();

    fs::write(src.join("子目录/预览.gif"), "gif").unwrap();
    fs::write(src.join("说明.txt"), "说明").unwrap();
    assert!(install_mod_exclusively(&config, name, |_, _| {}).success);

    assert!(!dst.join("子目录").exists());

    fs::create_dir(dst.join("子目录")).unwrap();

    fs::copy(src.join("子目录/预览.gif"), dst.join("子目录/预览.gif")).unwrap();

    let items = scan_mod_library(&paths.backups_dir, &paths.mods_dir).unwrap();

    assert_eq!(items[0].installation, Some(Installation::NeedsRepair));
    config.verify_mods_on_launch = false;
    assert!(prepare_mods_for_launch(&config, |_, _| panic!()).success);

    assert!(dst.join("子目录/预览.gif").is_file());

    config.verify_mods_on_launch = true;
    let launch = || prepare_mods_for_launch(&config, |_, _| {});
    assert!(launch().success);

    assert!(!dst.join("子目录").exists());

    assert_eq!(fs::read(src.join("子目录/预览.gif")).unwrap(), b"gif");
    fs::remove_file(dst.join("M_P.ucas")).unwrap();
    assert!(launch().success);
    assert!(same_file::is_same_file(src.join("M_P.ucas"), dst.join("M_P.ucas")).unwrap());
    fs::write(dst.join("过期.sig"), "old").unwrap();
    assert!(launch().success);
    assert!(!dst.join("过期.sig").exists());
    assert!(!dst.join("说明.txt").exists());
    assert!(!paths.mods_dir.join("未安装").exists());

    fs::write(src.join("子目录/预览.gif"), "changed").unwrap();
    let before = load_manifest(&paths.backups_dir).unwrap().mods[name].history.len();
    let unchanged = launch();
    assert!(unchanged.success && unchanged.message.is_empty());
    assert_eq!(
        load_manifest(&paths.backups_dir).unwrap().mods[name].history.len(),
        before
    );
}

#[test]
fn launch_keeps_the_install_when_a_file_is_unreadable() {
    use std::os::windows::fs::OpenOptionsExt;

    let name = "占用";
    let (_root, config, paths) = random_library(&[name]);
    let src = paths.backups_dir.join(name).join("M_P.pak");
    let dst = paths.mods_dir.join(name).join("M_P.pak");
    assert!(install_mod_exclusively(&config, name, |_, _| {}).success);
    fs::remove_file(&src).unwrap();
    fs::write(&src, "new").unwrap();
    let lock = fs::File::options().read(true).share_mode(0).open(&src).unwrap();
    let result = prepare_mods_for_launch(&config, |_, _| {});
    assert!(!result.success && result.message.contains(name), "{}", result.message);
    assert_eq!(fs::read_to_string(&dst).unwrap(), name);
    drop(lock);
    assert!(prepare_mods_for_launch(&config, |_, _| {}).success);
    assert_eq!(fs::read_to_string(dst).unwrap(), "new");
}

#[test]
fn launch_compares_copied_packages_beyond_the_first_buffer() {
    let name = "复制安装";
    let (_root, config, paths) = random_library(&[name]);
    let src = paths.backups_dir.join(name);
    let dst = paths.mods_dir.join(name);
    fs::create_dir(&dst).unwrap();
    let mut bytes = vec![1; 300_001];
    fs::write(src.join("M_P.ucas"), &bytes).unwrap();
    for ext in ["pak", "ucas", "utoc"] {
        let file = format!("M_P.{ext}");
        fs::copy(src.join(&file), dst.join(&file)).unwrap();
    }
    let mut manifest = load_manifest(&paths.backups_dir).unwrap();
    manifest.mods.entry(name.into()).or_default().copied_packages = true;
    assert!(crate::manifest::save_manifest(&paths.backups_dir, &manifest).success);
    let launch = || prepare_mods_for_launch(&config, |_, _| {});
    assert!(launch().message.is_empty());
    *bytes.last_mut().unwrap() = 2;
    fs::write(src.join("M_P.ucas"), &bytes).unwrap();
    assert!(launch().success);
    assert_eq!(fs::read(dst.join("M_P.ucas")).unwrap(), bytes);
}

#[test]
fn launch_verifies_the_final_random_selection_and_preserves_broken_backups() {
    let old = "黑羽-A-白";
    let new = "黑羽-A-黑";
    let broken = "损坏";
    let (_root, config, paths) = random_library(&[old, new, broken]);
    for name in [old, broken] {
        assert!(install_mod_exclusively(&config, name, |_, _| {}).success);
    }
    assert!(set_random_on_launch(&paths, &RandomSetting::Group("黑羽-A".into()), true).success);
    assert!(set_random_on_launch(&paths, &RandomSetting::ExcludeMod(old.into()), true).success);
    fs::remove_file(paths.backups_dir.join(old).join("M_P.pak")).unwrap();
    let launch = || prepare_mods_for_launch(&config, |_, _| {});
    let first = launch();
    assert!(first.success, "{}", first.message);
    assert!(!paths.mods_dir.join(old).exists());
    let dst = paths.mods_dir.join(new).join("M_P.pak");
    fs::remove_file(&dst).unwrap();
    fs::write(&dst, "old").unwrap();
    fs::remove_file(paths.backups_dir.join(broken).join("M_P.pak")).unwrap();
    let next = launch();
    assert!(!next.success && next.message.contains(broken));
    assert_eq!(fs::read_to_string(dst).unwrap(), new);
    assert_eq!(
        fs::read_to_string(paths.mods_dir.join(broken).join("M_P.pak")).unwrap(),
        broken
    );
}

#[test]
fn launch_sync_respects_disabled_children_and_running_game() {
    let name = "整合包";
    let (_root, mut config, paths) = random_library(&[name]);
    let src = paths.backups_dir.join(name);
    let dst = paths.mods_dir.join(name);
    for child in ["启用", "停用"] {
        fs::create_dir(src.join(child)).unwrap();
        for ext in ["pak", "ucas", "utoc"] {
            fs::write(src.join(child).join(format!("A_P.{ext}")), child).unwrap();
        }
    }
    let item = scan_mod_library(&paths.backups_dir, &paths.mods_dir).unwrap().remove(0);
    assert!(repository::set_sub_mod_enabled(&paths, &item, "停用", false).success);
    assert!(install_mod_exclusively(&config, name, |_, _| {}).success);
    fs::remove_file(dst.join("启用/A_P.utoc")).unwrap();
    let exe = std::env::current_exe().unwrap();
    std::sync::Arc::make_mut(&mut config.game).processes =
        vec![exe.file_name().unwrap().to_string_lossy().into_owned()];
    assert!(prepare_mods_for_launch(&config, |_, _| {}).blocking_game.is_some());
    assert!(!dst.join("启用/A_P.utoc").exists());
    std::sync::Arc::make_mut(&mut config.game).processes.clear();
    assert!(prepare_mods_for_launch(&config, |_, _| {}).success);
    assert!(dst.join("启用/A_P.utoc").is_file());
    assert!(!dst.join("停用").exists());
    assert!(prepare_mods_for_launch(&config, |_, _| {}).message.is_empty());
}

#[test]
fn random_next_launch_pins_once_overrides_exclusion_and_keeps_exclusion() {
    let a = "黑羽-泳装-白";
    let b = "黑羽-泳装-黑";
    let c = "黑羽-泳装-灰";
    let group = "黑羽-泳装";
    let (_root, config, paths) = random_library(&[a, b, c]);
    assert!(install_mod_exclusively(&config, a, |_, _| {}).success);
    assert!(set_random_on_launch(&paths, &RandomSetting::Group(group.into()), true).success);
    assert!(set_random_on_launch(&paths, &RandomSetting::ExcludeMod(b.into()), true).success);
    assert!(set_random_on_launch(&paths, &RandomSetting::ExcludeMod(c.into()), true).success);

    let pin = |name: &str, enabled| {
        set_random_on_launch(
            &paths,
            &RandomSetting::NextLaunch {
                group:    group.into(),
                mod_name: name.into(),
            },
            enabled,
        )
    };
    assert!(pin(c, true).success);
    assert!(pin(b, true).success);
    let manifest = load_manifest(&paths.backups_dir).unwrap();
    assert_eq!(manifest.random_next_launch.get(group).map(String::as_str), Some(b));
    assert!(manifest.mods[b].random_excluded);

    // 首次启动：即使 b 处于排除状态，仍按规则 A 优先安装 b，并清除一次性指定且保留排除标记。
    let first = execute_install(&config, launch_install(), |_, _| {}).unwrap();
    assert!(first.success, "{}", first.message);
    assert!(paths.mods_dir.join(b).join("M_P.pak").is_file());
    assert!(!paths.mods_dir.join(a).exists());
    let manifest = load_manifest(&paths.backups_dir).unwrap();
    assert!(manifest.random_next_launch.is_empty());
    assert!(manifest.mods[b].random_excluded);

    // 将已安装的 b 设为下次启用：保留当前安装并消费一次性标记。
    assert!(pin(b, true).success);
    let keep = execute_install(&config, launch_install(), |_, _| panic!()).unwrap();
    assert!(keep.success && !keep.message.is_empty(), "{}", keep.message);
    assert!(paths.mods_dir.join(b).join("M_P.pak").is_file());
    assert!(load_manifest(&paths.backups_dir).unwrap().random_next_launch.is_empty());

    // 再次启动：恢复常规随机，因为 b、c 仍被排除，只能切回 a。
    let restored = execute_install(&config, launch_install(), |_, _| {}).unwrap();
    assert!(restored.success, "{}", restored.message);
    assert!(paths.mods_dir.join(a).join("M_P.pak").is_file());
    assert!(!paths.mods_dir.join(b).exists());
}

#[test]
fn random_next_launch_preserves_pin_on_block_or_failure_and_clears_on_changes() {
    let a = "黑羽-泳装-白";
    let b = "黑羽-泳装-黑";
    let group = "黑羽-泳装";
    let (_root, mut config, paths) = random_library(&[a, b]);
    let pin = |name: &str, enabled| {
        set_random_on_launch(
            &paths,
            &RandomSetting::NextLaunch {
                group:    group.into(),
                mod_name: name.into(),
            },
            enabled,
        )
    };
    assert!(!pin(b, true).success);
    assert!(set_random_on_launch(&paths, &RandomSetting::Group(group.into()), true).success);
    assert!(pin(b, true).success);

    // 游戏进程运行时拦截：保留下次启用标记。
    let exe = std::env::current_exe().unwrap();
    std::sync::Arc::make_mut(&mut config.game).processes =
        vec![exe.file_name().unwrap().to_string_lossy().into_owned()];
    assert!(execute_install(&config, launch_install(), |_, _| panic!()).unwrap().blocking_game.is_some());
    assert_eq!(
        load_manifest(&paths.backups_dir).unwrap().random_next_launch.get(group).map(String::as_str),
        Some(b)
    );
    std::sync::Arc::make_mut(&mut config.game).processes.clear();

    // 安装失败时保留下次启用标记。
    let broken_utoc = paths.backups_dir.join(b).join("M_P.utoc");
    fs::remove_file(&broken_utoc).unwrap();
    let failed = execute_install(&config, launch_install(), |_, _| {}).unwrap();
    assert!(!failed.success);
    assert_eq!(
        load_manifest(&paths.backups_dir).unwrap().random_next_launch.get(group).map(String::as_str),
        Some(b)
    );
    fs::write(&broken_utoc, b).unwrap();

    // 同组重命名跟随更新。
    let item_b = scan_mod_library(&paths.backups_dir, &paths.mods_dir)
        .unwrap()
        .into_iter()
        .find(|m| m.name == b)
        .unwrap();
    let b_renamed = "黑羽-泳装-银";
    assert!(repository::rename_mod(&paths, &item_b, b_renamed).success);
    assert_eq!(
        load_manifest(&paths.backups_dir).unwrap().random_next_launch.get(group).map(String::as_str),
        Some(b_renamed)
    );

    // 跨组重命名后，启动时自动忽略并清理过期指定，正常随机启用原组剩余模组。
    let item_silver = scan_mod_library(&paths.backups_dir, &paths.mods_dir)
        .unwrap()
        .into_iter()
        .find(|m| m.name == b_renamed)
        .unwrap();
    let moved = "黑羽-礼服-银";
    assert!(repository::rename_mod(&paths, &item_silver, moved).success);
    let launched = execute_install(&config, launch_install(), |_, _| {}).unwrap();
    assert!(launched.success, "{}", launched.message);
    assert!(paths.mods_dir.join(a).join("M_P.pak").is_file());
    assert!(load_manifest(&paths.backups_dir).unwrap().random_next_launch.is_empty());

    // 标记失效清除指定，且失效模组不可设为下次启用。
    assert!(pin(a, true).success);
    let item_a = scan_mod_library(&paths.backups_dir, &paths.mods_dir)
        .unwrap()
        .into_iter()
        .find(|m| m.name == a)
        .unwrap();
    assert!(repository::set_invalid(&paths, &item_a, true).success);
    assert!(load_manifest(&paths.backups_dir).unwrap().random_next_launch.is_empty());
    assert!(!pin(a, true).success);
    assert!(repository::set_invalid(&paths, &item_a, false).success);

    // 关闭分组随机清除该组指定。
    assert!(pin(a, true).success);
    assert!(set_random_on_launch(&paths, &RandomSetting::Group(group.into()), false).success);
    assert!(load_manifest(&paths.backups_dir).unwrap().random_next_launch.is_empty());

    // 删除模组清除该模组指定。
    assert!(set_random_on_launch(&paths, &RandomSetting::Group(group.into()), true).success);
    assert!(pin(a, true).success);
    let item_a = scan_mod_library(&paths.backups_dir, &paths.mods_dir)
        .unwrap()
        .into_iter()
        .find(|m| m.name == a)
        .unwrap();
    assert!(repository::remove_mod(&paths, &item_a).success);
    assert!(load_manifest(&paths.backups_dir).unwrap().random_next_launch.is_empty());
}
