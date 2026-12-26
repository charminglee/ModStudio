use super::*;
use crate::Installation;
use crate::scanner::scan_mod_library;

#[test]
fn hard_links_survive_failed_updates_and_repair_replaced_packages() {
    let (_tmp, paths) = setup_repo();
    let src = paths.backups_dir.join("角色");
    let dst = paths.mods_dir.join("角色");
    write_triplet(&src, "A_P", "old");
    fs::write(src.join("A.sig"), "sig").unwrap();
    let scan = || {
        scan_mod_library(&paths.backups_dir, &paths.mods_dir)
            .unwrap()
            .remove(0)
    };
    assert!(install(&paths, &scan(), |_| {}).success);
    assert_eq!(scan().installation, Some(Installation::HardLink));

    assert!(!dst.join("A.sig").exists());
    fs::remove_file(src.join("A_P.ucas")).unwrap();
    assert_eq!(scan().installation, Some(Installation::NeedsRepair));
    assert!(!install(&paths, &scan(), |_| {}).success);
    assert_eq!(fs::read(dst.join("A_P.ucas")).unwrap(), b"old");
    fs::write(src.join("A_P.ucas"), "new").unwrap();
    assert_eq!(scan().installation, Some(Installation::NeedsRepair));
    assert!(install(&paths, &scan(), |_| {}).success);
    assert_eq!(scan().installation, Some(Installation::HardLink));
    assert_eq!(fs::read(dst.join("A_P.ucas")).unwrap(), b"new");
    assert!(uninstall(&paths, &scan()).success);
    assert_eq!(fs::read(src.join("A_P.ucas")).unwrap(), b"new");
}

#[test]
fn manifest_error_restores_the_installed_directory() {
    let (_tmp, paths) = setup_repo();
    let src = paths.backups_dir.join("M");
    let dst = paths.mods_dir.join("M");
    write_triplet(&src, "A_P", "old");
    let scan = || {
        scan_mod_library(&paths.backups_dir, &paths.mods_dir)
            .unwrap()
            .remove(0)
    };
    assert!(install(&paths, &scan(), |_| {}).success);
    fs::remove_file(src.join("A_P.pak")).unwrap();
    fs::write(src.join("A_P.pak"), "new").unwrap();
    let manifest = paths.backups_dir.join(crate::logic::MANIFEST_FILE_NAME);
    let item = scan();
    fs::remove_file(&manifest).unwrap();
    fs::create_dir(&manifest).unwrap();
    assert!(!install(&paths, &item, |_| {}).success);
    assert_eq!(fs::read(dst.join("A_P.pak")).unwrap(), b"old");
    assert_eq!(fs::read_dir(&paths.mods_dir).unwrap().count(), 1);
}

#[test]
fn failed_repack_keeps_source_and_installed_triplet() {
    let (tmp, p) = setup_repo();
    let dir = p.backups_dir.join("M");
    write_triplet(&dir, "A_P", "old");
    fs::write(dir.join("info.txt"), "doc").unwrap();
    let scan = || {
        scan_mod_library(&p.backups_dir, &p.mods_dir)
            .unwrap()
            .remove(0)
    };
    assert!(install(&p, &scan(), |_| {}).success);
    for file in PACKAGED_MOD_FILES {
        assert!(!replace_packaged_mod(&p, &scan(), tmp.path()).success);
        assert_eq!(fs::read(dir.join("A_P.pak")).unwrap(), b"old");
        fs::write(tmp.path().join(file), "new").unwrap();
    }
    let item = scan();
    let manifest = p.backups_dir.join(crate::logic::MANIFEST_FILE_NAME);

    use std::os::windows::fs::OpenOptionsExt;
    let lock = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(manifest)
        .unwrap();
    assert!(!replace_packaged_mod(&p, &item, tmp.path()).success);
    drop(lock);
    assert_eq!(scan().installation, Some(Installation::HardLink));
    for ext in PACKAGE_EXTENSIONS {
        assert_eq!(fs::read(dir.join(format!("A_P.{ext}"))).unwrap(), b"old");
    }
    assert!(replace_packaged_mod(&p, &item, tmp.path()).success);
    assert_eq!(fs::read(dir.join("info.txt")).unwrap(), b"doc");
    assert_eq!(fs::read(p.mods_dir.join("M/A_P.pak")).unwrap(), b"new");
}

#[test]
fn concurrent_imports_return_actual_paths() {
    let (_tmp, p) = setup_repo();
    std::thread::scope(|scope| {
        let mut jobs = vec![];
        for idx in 0..2 {
            let stage = p.backups_dir.join(format!(".stage-{idx}"));
            fs::create_dir(&stage).unwrap();
            fs::write(stage.join("data"), [idx]).unwrap();
            let paths = &p;
            jobs.push(scope.spawn(move || {
                publish_import(
                    paths,
                    ImportSource::prepare(&stage, None).unwrap(),
                    "M",
                    (idx == 0).then(|| "https://gamebanana.com/mods/123".into()),
                    None,
                )
                .unwrap()
            }));
        }
        let a = jobs.remove(0).join().unwrap();
        let b = jobs.remove(0).join().unwrap();
        assert_ne!(a.name, b.name);
        assert_eq!(fs::read(a.path.join("data")).unwrap(), [0]);
        assert_eq!(fs::read(b.path.join("data")).unwrap(), [1]);
        let mods = scan_mod_library(&p.backups_dir, &p.mods_dir).unwrap();
        assert_eq!(mods.len(), 2);
        let source = |name: &str| mods.iter().find(|item| item.name == name).unwrap().source_url.as_deref();
        assert_eq!(source(&a.name), Some("https://gamebanana.com/mods/123"));
        assert_eq!(source(&b.name), None);
    });
}

pub(super) fn setup_repo() -> (tempfile::TempDir, RepoPaths) {
    let tmp = tempfile::tempdir().unwrap();
    let backups = tmp.path().join("Backups");
    let mods = tmp.path().join("Paks").join("~mods");
    fs::create_dir_all(&backups).unwrap();
    fs::create_dir_all(&mods).unwrap();
    (
        tmp,
        RepoPaths {
            backups_dir: backups,
            mods_dir: mods,
        },
    )
}

pub(super) fn write_triplet(dir: &Path, stem: &str, content: &str) {
    fs::create_dir_all(dir).unwrap();
    for ext in PACKAGE_EXTENSIONS {
        fs::write(dir.join(format!("{stem}.{ext}")), content).unwrap();
    }
}

#[test]
fn install_rejects_previews_without_packages() {

    let (_tmp, paths) = setup_repo();

    let src = paths.backups_dir.join("预览");

    fs::create_dir(&src).unwrap();

    fs::write(src.join("封面.gif"), "gif").unwrap();

    let item = scan_mod_library(&paths.backups_dir, &paths.mods_dir).unwrap().remove(0);

    let result = install(&paths, &item, |_| {});

    assert!(!result.success);

    assert!(!paths.mods_dir.join("预览").exists());

    assert!(load_manifest(&paths.backups_dir).unwrap().mods.is_empty());
}

#[test]

fn install_only_deploys_packages_from_enabled_submods() {
    let (_tmp, paths) = setup_repo();
    let mod_dir = paths.backups_dir.join("黑羽-整合包");
    write_triplet(&mod_dir.join("款式A"), "A_P", "data-a");
    write_triplet(&mod_dir.join("款式B"), "B_P", "data-b");
    fs::write(mod_dir.join("readme.txt"), "ignore-me").unwrap();

    fs::create_dir_all(mod_dir.join("预览/动图")).unwrap();

    for file in [
        "封面.gif",
        "预览/动图/展示.GIF",
        "款式A/A_P.pak.gif",
        "款式A/说明",
        "款式B/B.webp",
    ] {

        fs::write(mod_dir.join(file), "preview").unwrap();
    }

    let mods = scan_mod_library(&paths.backups_dir, &paths.mods_dir).unwrap();
    assert_eq!(mods.len(), 1);
    assert!(mods[0].sub_mods.as_ref().is_some_and(|s| s.len() == 2));

    // 停用款式 B 再安装
    assert!(set_sub_mod_enabled(&paths, &mods[0], "款式B", false).success);
    let mods = scan_mod_library(&paths.backups_dir, &paths.mods_dir).unwrap();
    let mut last_pct = 0;
    let res = install(&paths, &mods[0], |pct| last_pct = pct);
    assert!(res.success, "{}", res.message);
    assert_eq!(last_pct, 100);

    let dst = paths.mods_dir.join("黑羽-整合包");

    assert!(!dst.join("封面.gif").exists());

    assert_eq!(fs::read_dir(&dst).unwrap().count(), 1);

    assert_eq!(fs::read_dir(dst.join("款式A")).unwrap().count(), 3);

    for ext in PACKAGE_EXTENSIONS {

        assert!(dst.join(format!("款式A/A_P.{ext}")).is_file());
    }

    assert_eq!(fs::read(mod_dir.join("预览/动图/展示.GIF")).unwrap(), b"preview");

    let mods = scan_mod_library(&paths.backups_dir, &paths.mods_dir).unwrap();
    let renamed = rename_mod_file("_P", &paths, &mods[0], r"款式A\A_P.pak", "New_P");
    assert!(renamed.success, "{}", renamed.message);
    assert!(mod_dir.join(r"款式A\New_P.pak").is_file());

    assert!(dst.join(r"款式A\New_P.pak").is_file());

    // 运行中启用款式 B
    assert!(set_sub_mod_enabled(&paths, &mods[0], "款式B", true).success);

    assert_eq!(fs::read_dir(&dst).unwrap().count(), 2);

    assert_eq!(fs::read_dir(dst.join("款式B")).unwrap().count(), 3);

    assert!(same_file::is_same_file(mod_dir.join("款式B/B_P.pak"), dst.join("款式B/B_P.pak")).unwrap());
    assert!(set_sub_mod_enabled(&paths, &mods[0], "款式B", false).success);

    assert!(!dst.join("款式B").exists());
    assert!(mod_dir.join("款式B/B_P.pak").is_file());

    assert!(set_sub_mod_enabled(&paths, &mods[0], "款式A", false).success);

    assert_eq!(fs::read_dir(&dst).unwrap().count(), 0);
    // 卸载后目录被清除
    let mods = scan_mod_library(&paths.backups_dir, &paths.mods_dir).unwrap();

    assert_ne!(mods[0].installation, Some(Installation::NeedsRepair));
    assert!(uninstall(&paths, &mods[0]).success);

    assert!(!dst.exists());
}

#[test]
fn triplet_rename_updates_source_and_installed_and_rejects_missing_suffix() {
    let (_tmp, paths) = setup_repo();
    let mod_dir = paths.backups_dir.join("灵可-默认");
    write_triplet(&mod_dir, "OldMod_P", "pkg");

    let mods = scan_mod_library(&paths.backups_dir, &paths.mods_dir).unwrap();
    assert!(install(&paths, &mods[0], |_| {}).success);
    let mods = scan_mod_library(&paths.backups_dir, &paths.mods_dir).unwrap();

    // 缺少 _P 必须拒绝
    let rejected = rename_mod_file("_P", &paths, &mods[0], "OldMod_P.pak", "BadName.pak");
    assert!(!rejected.success);

    // 路径遍历必须拒绝
    let traversal = rename_mod_file("_P", &paths, &mods[0], "../escape.pak", "Good_P.pak");
    assert!(!traversal.success);

    // 合法 _P 联动三件套重命名
    let ok = rename_mod_file("_P", &paths, &mods[0], "OldMod_P.pak", "NewMod_P");
    assert!(ok.success, "{}", ok.message);
    for ext in PACKAGE_EXTENSIONS {
        assert!(mod_dir.join(format!("NewMod_P.{ext}")).is_file());
        assert!(
            paths
                .mods_dir
                .join("灵可-默认")
                .join(format!("NewMod_P.{ext}"))
                .is_file()
        );
    }
}

#[test]
fn random_exclusion_follows_renames_without_installing_or_rewriting_history() {
    let (_tmp, paths) = setup_repo();
    let old = "薄荷-泳装-白";
    let new = "薄荷-泳装-黑";
    write_triplet(&paths.backups_dir.join(old), "M_P", "x");
    assert!(record_action(&paths.backups_dir, old, "imported").success);
    let scan = || scan_mod_library(&paths.backups_dir, &paths.mods_dir).unwrap().remove(0);
    let exclude = |name: &str, excluded| {
        set_random_on_launch(&paths, &RandomSetting::ExcludeMod(name.into()), excluded)
    };
    assert!(!scan().random_excluded);
    assert!(exclude(old, true).success);
    assert!(scan().random_excluded);
    assert!(!scan().installed);
    assert!(rename_mod(&paths, &scan(), new).success);
    assert!(scan().random_excluded);
    assert!(!exclude(old, true).success);
    assert!(exclude(new, false).success);
    assert!(!scan().random_excluded);
    let manifest = load_manifest(&paths.backups_dir).unwrap();
    assert_eq!(manifest.mods.len(), 1);
    assert_eq!(manifest.mods[new].history.len(), 1);
    assert_eq!(manifest.mods[new].history[0].action, "imported");
}

#[test]
fn rename_mod_and_remove_mod_sync_manifest_and_installed() {
    let (_tmp, paths) = setup_repo();
    write_triplet(&paths.backups_dir.join("薄荷-旧名"), "M_P", "x");
    let mods = scan_mod_library(&paths.backups_dir, &paths.mods_dir).unwrap();
    assert!(install(&paths, &mods[0], |_| {}).success);

    let mods = scan_mod_library(&paths.backups_dir, &paths.mods_dir).unwrap();
    let renamed = rename_mod(&paths, &mods[0], "薄荷-新名");
    assert!(renamed.success, "{}", renamed.message);
    assert!(paths.backups_dir.join("薄荷-新名").is_dir());
    assert!(paths.mods_dir.join("薄荷-新名").is_dir());
    assert!(
        load_manifest(&paths.backups_dir)
            .unwrap()
            .mods
            .contains_key("薄荷-新名")
    );

    let mods = scan_mod_library(&paths.backups_dir, &paths.mods_dir).unwrap();
    assert!(remove_mod(&paths, &mods[0]).success);
    assert!(!paths.backups_dir.join("薄荷-新名").exists());
    assert!(!paths.mods_dir.join("薄荷-新名").exists());
    assert!(load_manifest(&paths.backups_dir).unwrap().mods.is_empty());
}

#[test]
fn single_pak_mod_supports_install_rename_and_rejects_partial_triplet() {
    let (_tmp, paths) = setup_repo();
    let mod_dir = paths.backups_dir.join("可交互地图");
    fs::create_dir_all(&mod_dir).unwrap();
    fs::write(mod_dir.join("mod.json"), r#"{"name":"map"}"#).unwrap();
    fs::write(mod_dir.join("SPInteractiveMap_99_P.pak"), "pak-data").unwrap();

    let scan = || {
        scan_mod_library(&paths.backups_dir, &paths.mods_dir)
            .unwrap()
            .into_iter()
            .find(|item| item.name == "可交互地图")
            .unwrap()
    };

    let installed = install(&paths, &scan(), |_| {});
    assert!(installed.success, "{}", installed.message);
    assert_eq!(scan().installation, Some(Installation::HardLink));
    let dst = paths.mods_dir.join("可交互地图");
    assert!(same_file::is_same_file(
        mod_dir.join("SPInteractiveMap_99_P.pak"),
        dst.join("SPInteractiveMap_99_P.pak"),
    )
    .unwrap());
    assert!(!dst.join("mod.json").exists());

    // 单独的 .pak 重命名拒绝改用 .ucas 或缺少游戏后缀
    assert!(!rename_mod_file("_P", &paths, &scan(), "SPInteractiveMap_99_P.pak", "Map_P.ucas").success);
    assert!(!rename_mod_file("_P", &paths, &scan(), "SPInteractiveMap_99_P.pak", "Map.pak").success);

    let renamed = rename_mod_file("_P", &paths, &scan(), "SPInteractiveMap_99_P.pak", "Map_P");
    assert!(renamed.success, "{}", renamed.message);
    assert!(mod_dir.join("Map_P.pak").is_file());
    assert!(dst.join("Map_P.pak").is_file());
    assert!(!mod_dir.join("SPInteractiveMap_99_P.pak").exists());
    assert!(!dst.join("SPInteractiveMap_99_P.pak").exists());

    // 混入残缺三件套（仅加 .ucas，缺 .utoc）时仍拒绝安装和重命名
    fs::write(mod_dir.join("Map_P.ucas"), "partial").unwrap();
    assert_eq!(scan().installation, Some(Installation::NeedsRepair));
    assert!(!install(&paths, &scan(), |_| {}).success);
    assert!(!rename_mod_file("_P", &paths, &scan(), "Map_P.pak", "Broken_P").success);

    // 移除残缺的 .ucas 后恢复正常并可卸载
    fs::remove_file(mod_dir.join("Map_P.ucas")).unwrap();
    assert_eq!(scan().installation, Some(Installation::HardLink));
    assert!(uninstall(&paths, &scan()).success);
    assert!(!dst.exists());

    // 仅有 .ucas 或 .utoc 的残缺组仍拒绝安装
    for ext in ["ucas", "utoc"] {
        let broken_dir = paths.backups_dir.join(format!("残缺-{ext}"));
        fs::create_dir_all(&broken_dir).unwrap();
        fs::write(broken_dir.join(format!("Only_P.{ext}")), "data").unwrap();
        let item = scan_mod_library(&paths.backups_dir, &paths.mods_dir)
            .unwrap()
            .into_iter()
            .find(|m| m.name == format!("残缺-{ext}"))
            .unwrap();
        assert!(!install(&paths, &item, |_| {}).success);
    }
}

#[test]
fn single_pak_bundle_and_mixed_triplet_mod_install_cleanly() {
    let (_tmp, paths) = setup_repo();
    let mod_dir = paths.backups_dir.join("整合单包");
    fs::create_dir_all(mod_dir.join("子包A")).unwrap();
    fs::create_dir_all(mod_dir.join("子包B")).unwrap();
    fs::write(mod_dir.join("子包A/OnlyA_P.pak"), "a").unwrap();
    write_triplet(&mod_dir.join("子包A"), "Triplet_P", "t");
    fs::write(mod_dir.join("子包B/OnlyB_P.pak"), "b").unwrap();

    let scan = || {
        scan_mod_library(&paths.backups_dir, &paths.mods_dir)
            .unwrap()
            .remove(0)
    };
    let item = scan();
    assert_eq!(item.sub_mods.as_ref().map(Vec::len), Some(2));
    assert!(set_sub_mod_enabled(&paths, &item, "子包B", false).success);

    let res = install(&paths, &scan(), |_| {});
    assert!(res.success, "{}", res.message);
    assert_eq!(scan().installation, Some(Installation::HardLink));
    let dst = paths.mods_dir.join("整合单包");
    assert!(dst.join("子包A/OnlyA_P.pak").is_file());
    assert!(dst.join("子包A/Triplet_P.utoc").is_file());
    assert!(!dst.join("子包B").exists());
}
