use super::*;

fn file(id: u64, name: &str, version: &str) -> GameBananaFile {
    GameBananaFile {
        id: id.to_string(),
        name: name.into(),
        uploaded_at: id,
        version: version.into(),
        ..Default::default()
    }
}

#[test]
fn matches_only_one_successor_of_the_same_variant() {
    let old = file(1, "mod-full-131_ee8e3.zip", "1.3.1");
    let local = old.release(12);
    let mut profile = GameBananaMod {
        id: 12,
        archived_files: vec![old],
        files: vec![file(2, "mod-lite-136.zip", "1.3.6"), file(3, "mod-patch.zip", "1.3.6")],
        ..Default::default()
    };
    assert_eq!(compare_release(&local, &profile), UpdateStatus::NewFiles);
    profile.files.push(file(4, "mod-full-136.zip", "1.3.6"));
    assert_eq!(
        compare_release(&local, &profile),
        UpdateStatus::Available(&profile.files[2])
    );
    profile.files.push(file(5, "mod-full-140.zip", "1.4.0"));
    assert_eq!(compare_release(&local, &profile), UpdateStatus::NewFiles);
}

#[test]

fn matches_renamed_upload_only_for_a_single_newer_replacement() {

    let old = file(1, "poker_helpers.zip", "0.1");

    let local = old.release(12);

    let mut profile = GameBananaMod {
        id: 12,
        archived_files: vec![old],
        files: vec![file(2, "poker_helpers_00a6b.zip", "0.2")],
        ..Default::default()
    };

    assert_eq!(
        compare_release(&local, &profile),
        UpdateStatus::Available(&profile.files[0])
    );

    let second = profile.files[0].release(12);

    profile.files.push(file(3, "poker_helpers_cab12.zip", "0.3"));

    assert_eq!(compare_release(&local, &profile), UpdateStatus::NewFiles);

    assert_eq!(compare_release(&second, &profile), UpdateStatus::NewFiles);

    profile.archived_files.push(profile.files.remove(0));

    assert_eq!(
        compare_release(&second, &profile),
        UpdateStatus::Available(&profile.files[0])
    );

    profile.files[0].version = "0.1".into();

    assert_eq!(compare_release(&second, &profile), UpdateStatus::NewFiles);

    profile.files[0] = file(4, "poker_helpers_lite_cab12.zip", "0.4");

    assert_eq!(compare_release(&second, &profile), UpdateStatus::NewFiles);
}

#[test]
fn metadata_edits_duplicates_and_downgrades_do_not_trigger_updates() {
    let mut old = file(3, "A_v1.10.zip", "1.10");
    old.md5 = Some("a".repeat(32));
    let local = old.release(22);
    let mut profile = GameBananaMod {
        id: 22,
        files: vec![old.clone(), file(2, "A_v1.9.zip", "1.9")],
        version: "2.0".into(),
        updated_at: 40,
        ..Default::default()
    };
    profile.files.push(GameBananaFile {
        id: "6".into(),
        uploaded_at: 6,
        ..old
    });
    assert_eq!(compare_release(&local, &profile), UpdateStatus::Current);
    profile.files.push(file(7, "A_v1.11.zip", "1.11"));
    assert_eq!(
        compare_release(&local, &profile),
        UpdateStatus::Available(&profile.files[3])
    );
}

#[test]
fn ignores_only_the_specific_revision_of_a_replaced_file() {
    let mut old = file(1, "outfit.7z", "1.0");
    old.md5 = Some("a".repeat(32));
    let mut local = old.release(1);
    old.md5 = Some("b".repeat(32));
    let mut profile = GameBananaMod {
        id: 1,
        files: vec![old],
        ..Default::default()
    };
    assert_eq!(
        compare_release(&local, &profile),
        UpdateStatus::Available(&profile.files[0])
    );
    local.ignored_release = Some(profile.files[0].release_key());
    assert_eq!(
        compare_release(&local, &profile),
        UpdateStatus::Ignored(&profile.files[0])
    );
    profile.files[0].md5 = Some("c".repeat(32));
    assert_eq!(
        compare_release(&local, &profile),
        UpdateStatus::Available(&profile.files[0])
    );
}

#[test]

fn archive_match_requires_two_valid_md5_values() {

    let mut archive = file(1, "renamed.zip", "2.0");

    let md5 = "900150983cd24fb0d6963f7d28e17f72";

    assert!(!archive.matches_archive(None));

    assert!(!archive.matches_archive(Some(md5)));

    for invalid in ["", "   ", "abc", "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx"] {

        archive.md5 = Some(invalid.into());

        assert!(!archive.matches_archive(Some(invalid)));
    }

    archive.md5 = Some(format!(" {} ", md5.to_ascii_uppercase()));

    assert!(archive.matches_archive(Some(md5)));

    assert!(!archive.matches_archive(None));

    assert!(!archive.matches_archive(Some("900150983cd24fb0d6963f7d28e17f73")));
}

#[test]
fn verifies_download_and_parses_only_mod_permalinks() {
    assert_eq!(mod_id_from_url("https://gamebanana.com/mods/32/?a=7"), Some(32));
    for other in [
        "https://example.org/mods/1",
        "https://gamebanana.com/mods/0",
        "https://gamebanana.com/dl/1",
    ] {
        assert_eq!(mod_id_from_url(other), None);
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("test.zip");
    std::fs::write(&path, b"abc").unwrap();
    let mut archive = file(1, "test.zip", "");
    archive.size_bytes = 3;
    archive.md5 = Some("900150983cd24fb0d6963f7d28e17f72".into());
    assert_eq!(
        archive.verify_archive(1, &path).unwrap().archive_hash.unwrap().len(),
        64
    );
    std::fs::write(&path, b"abd").unwrap();
    assert!(archive.verify_archive(1, &path).is_err());
    std::fs::write(&path, b"ab").unwrap();
    assert!(archive.verify_archive(1, &path).is_err());
}
