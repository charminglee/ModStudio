use super::*;
use crate::repository::tests::{setup_repo, write_triplet};
use crate::repository::{import_folder, import_packaged_mod, set_sub_mod_enabled};
use crate::scanner::scan_mod_library;

#[test]

fn records_each_package_including_disabled_children_and_ignores_other_files() {

    use std::os::windows::fs::OpenOptionsExt;

    let (tmp, paths) = setup_repo();

    let source = tmp.path().join("整合包");

    write_triplet(&source.join("甲/内层"), "A_P", "abc");

    write_triplet(&source.join("乙"), "A_P", "123");

    fs::write(source.join("乙/A_P.sig"), "sig").unwrap();

    fs::write(source.join("Root.PAK"), "abc").unwrap();

    assert!(import_folder(&paths, &source, None).success);

    let root = paths.backups_dir.join("整合包");

    let manifest = load_manifest(&paths.backups_dir).unwrap();

    let hashes = manifest.mods["整合包"].package_md5.as_ref().unwrap();

    assert_eq!(hashes.len(), 7);

    assert_eq!(hashes[Path::new("root.pak")], "900150983cd24fb0d6963f7d28e17f72");

    for ext in ["pak", "ucas", "utoc"] {

        assert_eq!(
            hashes[Path::new(&format!("甲/内层/a_p.{ext}"))],
            "900150983cd24fb0d6963f7d28e17f72"
        );

        assert_eq!(
            hashes[Path::new(&format!("乙/a_p.{ext}"))],
            "202cb962ac59075b964b07152d234b70"
        );
    }

    let item = scan_mod_library(&paths.backups_dir, &paths.mods_dir).unwrap().remove(0);

    assert!(set_sub_mod_enabled(&paths, &item, "乙", false).success);

    let aux = root.join("乙/A_P.sig");

    fs::write(&aux, "changed").unwrap();

    let _lock = fs::OpenOptions::new().read(true).share_mode(0).open(aux).unwrap();

    fs::write(root.join("readme.md"), "说明").unwrap();

    let cache = PackageCache::default();

    let scan = || cache.scan(&paths.backups_dir, true).unwrap();

    assert!(!scan().contains("整合包"));

    for ext in ["pak", "ucas", "utoc"] {

        let file = root.join(format!("乙/A_P.{ext}"));

        fs::write(&file, "456").unwrap();

        let changed = scan();

        assert!(changed.contains("整合包"));

        assert!(changed.contains_child("整合包", "乙"));

        assert!(!changed.contains_child("整合包", "甲"));

        fs::write(&file, "123").unwrap();

        assert!(!scan().contains("整合包"));
    }

    fs::remove_file(root.join("甲/内层/A_P.utoc")).unwrap();

    assert!(scan().contains_child("整合包", "甲"));

    fs::write(root.join("甲/内层/A_P.utoc"), "abc").unwrap();

    fs::write(root.join("乙/new.pak"), "abc").unwrap();

    assert!(scan().contains_child("整合包", "乙"));

    assert_eq!(
        load_manifest(&paths.backups_dir).unwrap().mods["整合包"]
            .package_md5
            .as_ref(),
        Some(hashes)
    );
}

#[test]

fn new_session_and_explicit_rescan_read_content_even_if_size_and_timestamp_are_unchanged() {

    let (tmp, paths) = setup_repo();

    write_triplet(tmp.path(), "Mod_P", "abc");

    assert!(import_packaged_mod(&paths, "M", tmp.path(), "_P").success);

    let file = paths.backups_dir.join("M/Mod_P.ucas");

    let write_time = fs::metadata(&file).unwrap().modified().unwrap();

    let cache = PackageCache::default();

    assert!(!cache.scan(&paths.backups_dir, false).unwrap().contains("M"));

    fs::write(&file, "xyz").unwrap();

    fs::File::options()
        .write(true)
        .open(file)
        .unwrap()
        .set_modified(write_time)
        .unwrap();

    assert!(cache.scan(&paths.backups_dir, true).unwrap().contains("M"));

    assert!(
        PackageCache::default()
            .scan(&paths.backups_dir, false)
            .unwrap()
            .contains("M")
    );
}

#[test]

fn renames_keep_original_digests_and_roll_back_when_the_manifest_is_locked() {

    use std::os::windows::fs::OpenOptionsExt;

    use crate::logic::MANIFEST_FILE_NAME;
    use crate::repository::{install, rename_mod_file, rename_sub_mod};

    let (tmp, paths) = setup_repo();

    let source = tmp.path().join("M");

    for variant in ["A", "B"] {

        write_triplet(&source.join(variant), "X_P", "abc");
    }

    assert!(import_folder(&paths, &source, None).success);

    let scan = || scan_mod_library(&paths.backups_dir, &paths.mods_dir).unwrap().remove(0);

    assert!(install(&paths, &scan(), |_| {}).success);

    let cache = PackageCache::default();

    let check = || cache.scan(&paths.backups_dir, true).unwrap();

    let rename = || rename_mod_file("_P", &paths, &scan(), "A/X_P.pak", "Y_P");

    let lock = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(paths.backups_dir.join(MANIFEST_FILE_NAME))
        .unwrap();

    assert!(!rename().success);

    assert!(!rename_sub_mod(&paths, &scan(), "A", "改名").success);

    for root in [&paths.backups_dir, &paths.mods_dir] {

        assert!(root.join("M/A/X_P.pak").is_file());
    }

    drop(lock);

    assert!(rename().success);

    assert!(!check().contains("M"));

    fs::write(paths.backups_dir.join("M/A/Y_P.ucas"), "xyz").unwrap();

    assert!(rename_sub_mod(&paths, &scan(), "A", "改名").success);

    assert!(check().contains_child("M", "改名"));

    fs::write(paths.backups_dir.join("M/改名/Y_P.ucas"), "abc").unwrap();

    assert!(!check().contains("M"));
}

#[test]

fn legacy_mods_without_import_records_are_left_untouched() {

    let (_tmp, paths) = setup_repo();

    write_triplet(&paths.backups_dir.join("旧模组"), "M_P", "old");

    assert!(crate::manifest::record_action(&paths.backups_dir, "旧模组", "imported").success);

    let changes = PackageCache::default().scan(&paths.backups_dir, false).unwrap();

    assert!(!changes.contains("旧模组"));

    assert!(
        load_manifest(&paths.backups_dir).unwrap().mods["旧模组"]
            .package_md5
            .is_none()
    );
}
