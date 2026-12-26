use md5::{Digest, Md5};

use super::*;
use crate::archive::{create_zip_archive, find_7zip_executable};
use crate::repository::tests::{setup_repo, write_triplet};
use crate::repository::{import_archive, install, replace_from_archive, set_sub_mod_enabled};
use crate::scanner::scan_mod_library;

fn setup_update() -> (tempfile::TempDir, RepoPaths, AppConfigData) {
    use modstudio_core::config::{AppConfigPatch, GameRules, update_config};

    let (root, paths) = setup_repo();

    let games = GameRules::discover(root.path()).unwrap();

    let config = AppConfigData::load(&root.path().join("config.ini"), &games).unwrap();

    let mut config = update_config(
        &config,
        AppConfigPatch {
            backups_directory: Some(paths.backups_dir.display().to_string()),
            mods_directory: Some(paths.mods_dir.display().to_string()),
            ..Default::default()
        },
    )
    .unwrap();

    let game = std::sync::Arc::make_mut(&mut config.game);

    game.processes = vec!["ModStudioTestGame.exe".into()];

    game.process_fragments.clear();

    (root, paths, config)
}

fn release(id: &str) -> GameBananaRelease {
    GameBananaRelease {
        mod_id: 1,
        file_id: id.into(),
        ..Default::default()
    }
}

#[test]
fn update_preserves_identity_install_state_and_disabled_children_without_history() {
    for installed in [false, true] {
        let (_tmp, paths, config) = setup_update();
        let src = paths.backups_dir.join("自定义名称");
        let dst = paths.mods_dir.join("自定义名称");
        let next = paths.backups_dir.join(".next");
        for (dir, content) in [(&src, "before"), (&next, "after")] {
            for variant in ["A", "B"] {
                write_triplet(&dir.join(variant), "M", content);
            }
        }
        fs::write(next.join("A/预览.gif"), "preview").unwrap();
        let scan = || scan_mod_library(&paths.backups_dir, &paths.mods_dir).unwrap().remove(0);
        set_association(&paths, &scan(), Some(release("a"))).unwrap();
        assert!(set_sub_mod_enabled(&paths, &scan(), "B", false).success);
        if installed {
            assert!(install(&paths, &scan(), |_| {}).success);
        }
        let item = scan();
        let before = update_baseline(&config, &item).unwrap();
        assert!(before.warning.unwrap().contains("缺少"));

        let prepared = ImportSource::prepare(&next, None).unwrap();

        publish_update(&config, &item, prepared, &before, Some(release("b"))).unwrap();
        assert_ne!(before.current, package_md5(&src).unwrap());
        assert!(update_baseline(&config, &scan()).unwrap().warning.is_none());
        assert_eq!(scan().installed, installed);
        assert_eq!(scan().gamebanana.unwrap().file_id, "b");
        assert!(!scan().sub_mods.unwrap()[1].enabled);
        assert!(!dst.join("B").exists());
        assert_eq!(fs::read(src.join("A/预览.gif")).unwrap(), b"preview");
        assert!(!dst.join("A/预览.gif").exists());
        if installed {
            assert!(same_file::is_same_file(src.join("A/M.pak"), dst.join("A/M.pak")).unwrap());
            assert_eq!(fs::read(dst.join("A/M.pak")).unwrap(), b"after");
        }
        assert_eq!(fs::read_dir(&paths.backups_dir).unwrap().count(), 2);
        assert_eq!(fs::read_dir(&paths.mods_dir).unwrap().count(), usize::from(installed));
        assert!(ignore_release(&paths, &item, Some("stale".into())).is_err());
    }
}

#[test]
fn interrupted_update_restores_both_directories_unless_manifest_was_committed() {
    for committed in [false, true] {
        let (_tmp, paths) = setup_repo();
        let id = Uuid::new_v4().to_string();
        let name = format!("{PREFIX}{id}");
        for root in [&paths.backups_dir, &paths.mods_dir] {
            write_triplet(&root.join(&name).join("old"), "M", "before");
            write_triplet(&root.join("M"), "M", "after");
        }
        let stage = paths.backups_dir.join(&name);
        let journal = Journal {
            name:        "M".into(),
            mods_dir:    Some(paths.mods_dir.clone()),
            previous_id: None,
        };
        fs::write(stage.join("transaction.json"), serde_json::to_vec(&journal).unwrap()).unwrap();
        if committed {
            let mut manifest = Manifest::default();
            manifest.mods.entry("M".into()).or_default().update_id = Some(id);
            check(save_manifest(&paths.backups_dir, &manifest)).unwrap();
        }
        recover_updates(&paths).unwrap();
        recover_updates(&paths).unwrap();
        for root in [&paths.backups_dir, &paths.mods_dir] {
            assert!(!root.join(&name).exists());
            assert_eq!(
                fs::read_to_string(root.join("M/M.pak")).unwrap(),
                if committed { "after" } else { "before" }
            );
        }
    }
}

#[test]
fn malformed_package_and_stale_target_leave_original_untouched() {
    let (_tmp, paths, config) = setup_update();
    let src = paths.backups_dir.join("M");
    let next = paths.backups_dir.join(".next");
    write_triplet(&src, "M", "before");
    let item = scan_mod_library(&paths.backups_dir, &paths.mods_dir).unwrap().remove(0);

    let before = update_baseline(&config, &item).unwrap();

    fs::create_dir(&next).unwrap();

    fs::write(next.join("预览.gif"), "gif").unwrap();

    let prepared = ImportSource::prepare(&next, None).unwrap();

    assert!(publish_update(&config, &item, prepared, &before, Some(release("1"))).is_err());

    assert_eq!(fs::read(src.join("M.pak")).unwrap(), b"before");

    write_triplet(&next, "M", "after");
    fs::remove_file(next.join("M.ucas")).unwrap();

    let prepared = ImportSource::prepare(&next, None).unwrap();

    assert!(publish_update(&config, &item, prepared, &before, Some(release("1"))).is_err());
    fs::write(next.join("M.ucas"), b"after").unwrap();
    set_association(&paths, &item, Some(release("2"))).unwrap();

    let prepared = ImportSource::prepare(&next, None).unwrap();

    assert!(publish_update(&config, &item, prepared, &before, Some(release("1"))).is_err());
    assert_eq!(fs::read(src.join("M.pak")).unwrap(), b"before");
}

#[test]
fn archive_update_detects_same_length_edits_and_can_skip_copy_or_replace() {
    use crate::repository::import_download;

    let Some(zip) = find_7zip_executable() else { return };

    let (root, paths, config) = setup_update();
    let source = root.path().join("source");
    let archive = root.path().join("download.zip");
    let scan = || {
        scan_mod_library(&paths.backups_dir, &paths.mods_dir)
            .unwrap()
            .into_iter()
            .find(|m| m.name == "M")
            .unwrap()
    };
    write_triplet(&source, "M", "old");
    create_zip_archive(&zip, &source, &archive, |_| {}).unwrap();

    let original = format!("{:x}", Md5::digest(fs::read(&archive).unwrap()));

    let (_, install) = import_download(
        &config,
        &archive,
        "M",
        Some("https://gamebanana.com/mods/1".into()),
        Some(release("1")),
        false,
        || panic!(),
    )
    .unwrap();
    assert!(install.is_none() && !archive.exists());
    let item = scan();

    assert_eq!(item.archive_md5.as_ref(), Some(&original));

    let local = paths.backups_dir.join("M/M.pak");
    assert_eq!(
        load_manifest(&paths.backups_dir).unwrap().mods["M"].package_md5,
        Some(package_md5(&source).unwrap())
    );

    assert!(update_baseline(&config, &item).unwrap().warning.is_none());
    fs::write(&local, "mod").unwrap();
    write_triplet(&source, "M", "new");
    create_zip_archive(&zip, &source, &archive, |_| {}).unwrap();

    let replacement = format!("{:x}", Md5::digest(fs::read(&archive).unwrap()));

    for choice in [UpdateChoice::Skip, UpdateChoice::ImportCopy, UpdateChoice::Replace] {
        let before = update_baseline(&config, &item).unwrap();
        assert!(before.warning.is_some());
        let result = update_archive(&config, &item, &archive, &before, Some(release("2")), |warning| {
            assert!(warning.contains("本地源文件已修改"));
            choice
        })
        .unwrap();
        assert_eq!(result.is_some(), choice != UpdateChoice::Skip);
        let replaced = choice == UpdateChoice::Replace;
        assert_eq!(
            fs::read_to_string(&local).unwrap(),
            if replaced { "new" } else { "mod" }
        );

        assert_eq!(scan().archive_md5.as_ref(), Some(if replaced { &replacement } else { &original }));

        assert_eq!(scan().gamebanana.unwrap().file_id, if replaced { "2" } else { "1" });
        assert!(!scan().installed);
    }
    assert_eq!(fs::read(paths.backups_dir.join("M (2)/M.pak")).unwrap(), b"new");

    for updated in scan_mod_library(&paths.backups_dir, &paths.mods_dir).unwrap() {

        assert_eq!(updated.archive_md5.as_ref(), Some(&replacement));

        assert!(update_baseline(&config, &updated).unwrap().warning.is_none());
    }
    assert_eq!(fs::read_dir(&paths.backups_dir).unwrap().count(), 3);
}

#[test]

fn ordinary_replacement_uses_only_packages_and_keeps_the_association() {

    let Some(zip) = find_7zip_executable() else {

        return;
    };

    let (root, paths, config) = setup_update();

    let source = root.path().join("source");

    let archive = root.path().join("M.zip");

    let scan = || scan_mod_library(&paths.backups_dir, &paths.mods_dir).unwrap().remove(0);

    let pack = |content| {

        write_triplet(&source, "M", content);

        fs::write(source.join("M.sig"), "sig").unwrap();

        create_zip_archive(&zip, &source, &archive, |_| {}).unwrap();

        format!("{:x}", Md5::digest(fs::read(&archive).unwrap()))
    };

    let original = pack("one");

    let imported = import_archive(&paths, &archive, None, false).unwrap();

    assert!(!archive.exists());

    assert_eq!(scan().archive_md5.as_ref(), Some(&original));

    let mut linked = release("1");

    linked.md5 = Some("a".repeat(32));

    set_association(&paths, &scan(), Some(linked)).unwrap();

    assert_eq!(scan().archive_md5.as_ref(), Some(&original));

    assert!(install(&paths, &scan(), |_| {}).success);

    let item = scan();

    fs::write(imported.path.join("M.sig"), "local").unwrap();

    fs::write(imported.path.join("notes.txt"), "local").unwrap();

    let second = pack("two");

    let result = replace_from_archive(&config, &item, &archive, false, |warning| panic!("{warning}"));

    assert!(result.success, "{}", result.message);

    assert!(!archive.exists());

    assert_eq!(scan().gamebanana.unwrap().file_id, "1");

    assert_eq!(scan().archive_md5.as_ref(), Some(&second));

    assert!(set_association(&paths, &item, None).is_err());

    assert_eq!(fs::read(paths.mods_dir.join("M/M.ucas")).unwrap(), b"two");

    assert!(update_baseline(&config, &scan()).unwrap().warning.is_none());

    let local = imported.path.join("M.utoc");

    fs::write(&local, "mod").unwrap();

    set_association(&paths, &scan(), None).unwrap();

    set_association(&paths, &scan(), Some(release("3"))).unwrap();

    let third = pack("new");

    assert_eq!(scan().archive_md5.as_ref(), Some(&second));

    let item = scan();

    let cancelled = replace_from_archive(&config, &item, &archive, false, |warning| {

        assert!(warning.contains("已修改"));

        UpdateChoice::Skip
    });

    assert!(cancelled.cancelled && archive.is_file());

    assert_eq!(fs::read(&local).unwrap(), b"mod");

    let copy = replace_from_archive(&config, &item, &archive, true, |_| UpdateChoice::ImportCopy);

    assert!(copy.success, "{}", copy.message);

    let manifest = load_manifest(&paths.backups_dir).unwrap();

    assert_eq!(manifest.mods["M (2)"].archive_md5.as_ref(), Some(&third));

    assert_eq!(manifest.mods["M"].archive_md5.as_ref(), Some(&second));

    assert_eq!(fs::read(paths.backups_dir.join("M (2)/M.utoc")).unwrap(), b"new");

    assert_eq!(fs::read(&local).unwrap(), b"mod");

    let changed = replace_from_archive(&config, &item, &archive, false, |_| {

        fs::write(&local, "xxx").unwrap();

        UpdateChoice::Replace
    });

    assert!(
        !changed.success && changed.message.contains("已变化"),
        "{}",
        changed.message
    );

    assert_eq!(fs::read(&local).unwrap(), b"xxx");

    assert_eq!(scan().archive_md5.as_ref(), Some(&second));

    assert!(archive.is_file());

    let updated = replace_from_archive(&config, &item, &archive, false, |_| UpdateChoice::Replace);

    assert!(updated.success, "{}", updated.message);

    assert_eq!(scan().archive_md5.as_ref(), Some(&third));

    assert_eq!(fs::read(&local).unwrap(), b"new");

    assert!(update_baseline(&config, &scan()).unwrap().warning.is_none());
}

#[test]

fn legacy_replacements_require_confirmation_until_successful_update() {

    let Some(zip) = find_7zip_executable() else {

        return;
    };

    let (root, paths, config) = setup_update();

    let old = paths.backups_dir.join("M");

    let next = root.path().join("next");

    let archive = root.path().join("M.zip");

    write_triplet(&old, "M", "old");

    write_triplet(&next, "M", "new");

    create_zip_archive(&zip, &next, &archive, |_| {}).unwrap();

    let scan = || scan_mod_library(&paths.backups_dir, &paths.mods_dir).unwrap().remove(0);

    let result = replace_from_archive(&config, &scan(), &archive, false, |warning| {

        assert!(warning.contains("缺少导入时"));

        UpdateChoice::Skip
    });

    assert!(result.cancelled);

    assert!(archive.exists());

    assert!(load_manifest(&paths.backups_dir).unwrap().mods.is_empty());

    set_association(&paths, &scan(), Some(release("1"))).unwrap();

    let item = scan();

    let before = update_baseline(&config, &item).unwrap();

    assert!(before.warning.unwrap().contains("缺少导入时"));

    assert!(item.archive_md5.is_none());

    assert!(
        load_manifest(&paths.backups_dir).unwrap().mods["M"]
            .package_md5
            .is_none()
    );

    let result = update_archive(&config, &item, &archive, &before, Some(release("2")), |warning| {

        assert!(warning.contains("缺少导入时"));

        UpdateChoice::Skip
    })
    .unwrap();

    assert!(result.is_none());

    assert_eq!(fs::read(old.join("M.pak")).unwrap(), b"old");

    let result = replace_from_archive(&config, &item, &archive, false, |warning| {

        assert!(warning.contains("缺少导入时"));

        UpdateChoice::Replace
    });

    assert!(result.success, "{}", result.message);

    assert!(!archive.exists());

    assert!(update_baseline(&config, &scan()).unwrap().warning.is_none());

    assert_eq!(fs::read(old.join("M.pak")).unwrap(), b"new");
}

#[test]
fn manifest_locked_after_staging_restores_source_and_installed_hardlinks() {
    use std::os::windows::fs::OpenOptionsExt;

    let (_root, paths, config) = setup_update();
    let source = paths.backups_dir.join("M");
    let installed = paths.mods_dir.join("M");
    let next = paths.backups_dir.join(".next");
    write_triplet(&source, "M", "original");
    write_triplet(&next, "M", "replacement");
    let scan = || scan_mod_library(&paths.backups_dir, &paths.mods_dir).unwrap().remove(0);
    set_association(&paths, &scan(), Some(release("1"))).unwrap();
    assert!(install(&paths, &scan(), |_| {}).success);
    let item = scan();
    let manifest = paths.backups_dir.join(crate::logic::MANIFEST_FILE_NAME);
    let _lock = fs::OpenOptions::new().read(true).share_mode(1).open(manifest).unwrap();

    let before = update_baseline(&config, &item).unwrap();

    let prepared = ImportSource::prepare(&next, Some("a".repeat(32))).unwrap();

    let error = publish_update(&config, &item, prepared, &before, Some(release("2"))).unwrap_err();
    assert!(error.to_string().contains("替换状态清单失败"), "{error:#}");
    assert_eq!(scan(), item);
    assert_eq!(fs::read(source.join("M.pak")).unwrap(), b"original");
    assert!(same_file::is_same_file(source.join("M.pak"), installed.join("M.pak")).unwrap());
    assert_eq!(fs::read_dir(&paths.backups_dir).unwrap().count(), 2);
    assert_eq!(fs::read_dir(&paths.mods_dir).unwrap().count(), 1);
}
