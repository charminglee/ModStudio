use super::*;

#[test]
fn unreadable_mod_does_not_hide_other_items_or_allow_partial_writes() {
    use std::os::windows::fs::OpenOptionsExt;
    let tmp = tempfile::tempdir().unwrap();
    let backup = tmp.path().join("backup");
    let mods = tmp.path().join("mods");
    for name in ["A", "B"] {
        fs::create_dir_all(backup.join(name)).unwrap();
    }
    let _locked = fs::OpenOptions::new()
        .read(true)
        .custom_flags(0x02000000)
        .share_mode(0)
        .open(backup.join("A"))
        .unwrap();
    let scan = scan_for_display(&backup, &mods).unwrap();
    assert_eq!(scan.items.len(), 1);
    assert_eq!(scan.items[0].name, "B");
    assert!(scan.warnings[0].contains("A"));
    assert!(scan_mod_library(&backup, &mods).is_err());
}
