use super::*;

#[test]
fn obsolete_visual_keys_are_removed_without_touching_other_settings() {
    let original = "[Preferences]\r\n; 保留注释\r\nui_corner_radius=24\r\nbackground_mask_opacity=91\r\nlast_category=薄荷\r\nrestore_last_category=1\r\n[Paths]\r\nbackups_directory=E:/Mods\r\n[Custom]\r\nui_corner_radius=9\r\n[Debug]\r\nfps_counter=1\r\n";
    let mut ini = parse_ini(original, true).unwrap();
    let before = build_config_from_ini(&ini, PathBuf::new());
    remove_obsolete_keys(&mut ini);
    let text = update_ini_text(original, &ini);
    assert_eq!(
        text,
        original.replace("ui_corner_radius=24\r\nbackground_mask_opacity=91\r\n", "")
    );
    assert_eq!(
        build_config_from_ini(&parse_ini(&text, true).unwrap(), PathBuf::new()),
        before
    );
    for key in ["ui_corner_radius", "background_mask_opacity"] {
        assert_eq!(default_ini().get("Preferences", key), None);
    }
}
