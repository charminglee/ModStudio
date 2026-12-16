use super::*;

#[test]
fn preserves_comments_and_updates_modified_keys_in_place() {
    let original = "; 顶部注释\r\n[Paths]\r\nmods_directory = E:/Game/~mods\r\npython_executable = E:/py/python.exe\r\n\r\n[Preferences]\r\nrestore_last_category=0\r\n";
    let mut parsed = parse_ini(original, true).unwrap();
    parsed.set("Preferences", "restore_last_category", "1");
    parsed.set("BgService", "enabled", "1");

    let updated = update_ini_text(original, &parsed);
    assert!(updated.contains("; 顶部注释"));
    assert!(updated.contains("python_executable = E:/py/python.exe"));
    assert!(updated.contains("restore_last_category=1"));
    assert!(updated.contains("[BgService]\r\nenabled=1"));
}
