use super::*;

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
    let cats = vec!["黑羽".to_string()];
    let exempt = vec!["UI".to_string()];

    let list = scan_mod_library(&paths.backups_dir, &paths.mods_dir).unwrap();
    let white = list.iter().find(|m| m.name == "黑羽-泳装-白").unwrap();
    assert!(install_mod_exclusively(&paths, &white.name, &cats, &exempt, |_, _| {}).success);
    assert!(paths.mods_dir.join("黑羽-泳装-白").is_dir());

    // 安装同组「黑羽-泳装-黑」时应自动卸载「黑羽-泳装-白」
    let list = scan_mod_library(&paths.backups_dir, &paths.mods_dir).unwrap();
    let black = list.iter().find(|m| m.name == "黑羽-泳装-黑").unwrap();
    let occupied = paths.mods_dir.join(&black.name);
    fs::write(&occupied, "occupied").unwrap();
    assert!(!install_mod_exclusively(&paths, &black.name, &cats, &exempt, |_, _| {}).success);
    assert!(paths.mods_dir.join("黑羽-泳装-白").is_dir());
    fs::remove_file(&occupied).unwrap();
    use std::os::windows::fs::OpenOptionsExt;
    let lock = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(paths.backups_dir.join(crate::logic::MANIFEST_FILE_NAME))
        .unwrap();
    assert!(!install_mod_exclusively(&paths, &black.name, &cats, &exempt, |_, _| {}).success);
    assert!(paths.mods_dir.join("黑羽-泳装-白").is_dir());
    assert!(!occupied.exists());
    drop(lock);
    assert!(install_mod_exclusively(&paths, &black.name, &cats, &exempt, |_, _| {}).success);
    assert!(!paths.mods_dir.join("黑羽-泳装-白").exists());
    assert!(paths.mods_dir.join("黑羽-泳装-黑").is_dir());

    // 豁免组「UI」应允许同时安装两个
    let list = scan_mod_library(&paths.backups_dir, &paths.mods_dir).unwrap();
    let ui1 = list.iter().find(|m| m.name == "黑羽-UI-一").unwrap();
    let ui2 = list.iter().find(|m| m.name == "黑羽-UI-二").unwrap();
    assert!(install_mod_exclusively(&paths, &ui1.name, &cats, &exempt, |_, _| {}).success);
    assert!(install_mod_exclusively(&paths, &ui2.name, &cats, &exempt, |_, _| {}).success);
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
