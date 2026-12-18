use super::*;

#[test]
fn only_a_missing_manifest_is_initialized() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let path = dir.join(MANIFEST_FILE_NAME);
    assert!(record_action(dir, "M", "imported").success);
    fs::write(&path, r#"{"mods":{"M":{"invalid":true}}}"#).unwrap();
    assert!(load_manifest(dir).unwrap().mods["M"].invalid);
    for broken in ["{broken", ""] {
        fs::write(&path, broken).unwrap();
        assert!(!record_action(dir, "N", "imported").success);
        assert_eq!(fs::read_to_string(&path).unwrap(), broken);
    }
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    assert!(load_manifest(dir).is_err());
}

#[test]
fn packaging_paths_accept_old_separators_and_save_backslashes() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::write(
        dir.join(MANIFEST_FILE_NAME),
        r#"{"mods":{"M":{"lastPackagingPath":"D:/Source/Old"}}}"#,
    )
    .unwrap();
    assert_eq!(last_packaging_path(dir, "M"), r"D:\Source\Old");
    assert!(set_last_packaging_path(dir, "M", r"D:/Source\New").success);
    assert_eq!(
        load_manifest(dir).unwrap().mods["M"].last_packaging_path.as_deref(),
        Some(r"D:\Source\New")
    );
}

#[test]
fn stale_snapshot_cannot_erase_another_change() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let mut stale = load_manifest(dir).unwrap();
    stale.mods.entry("A".into()).or_default().invalid = true;
    assert!(record_action(dir, "B", "imported").success);
    assert!(!save_manifest(dir, &stale).success);
    assert!(load_manifest(dir).unwrap().mods.contains_key("B"));
    std::thread::scope(|scope| {
        for name in ["A", "C"] {
            scope.spawn(move || assert!(record_action(dir, name, "imported").success));
        }
    });
    assert_eq!(load_manifest(dir).unwrap().mods.len(), 3);
}
