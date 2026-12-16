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

#[test]
fn split_layout_rejects_invalid_versions_and_recovers_per_panel() {
    let mut ini = IniFile::default();
    ini.set("SplitPane", "assets_tree_width", "360");
    ini.set("SplitPane", "spine_bones_width", "400");
    for version in ["", "2", "损坏"] {
        ini.set("SplitPane", "version", version);
        assert_eq!(SplitLayout::read(&ini), SplitLayout::default());
    }
    ini.set("SplitPane", "version", "1");
    for invalid in ["0", "199", "-5", "7681", "NaN", "300px"] {
        ini.set("SplitPane", "assets_tree_width", invalid);
        let layout = SplitLayout::read(&ini);
        assert_eq!(layout.assets_tree_width, 320);
        assert_eq!(layout.spine_bones_width, 400);
    }
}

#[test]
fn save_reopen_reset_and_conflict_preserve_unrelated_ini_data() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../.tmp")
        .join(format!("layout-{}.ini", std::process::id()));
    let original = "[Preferences]\r\n; 保留\r\nlast_category=薄荷\r\nui_corner_radius=16\r\n[SplitPane]\r\ncustom=1\r\n";
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, original).unwrap();
    let save = |change| {
        update_config_at(
            &path,
            AppConfigPatch {
                split_layout: Some(change),
                ..Default::default()
            },
        )
    };
    let first = save(LayoutChange::AssetsTree(446)).unwrap();
    assert_eq!(first.split_layout.assets_tree_width, 446);
    assert_eq!(first.split_layout.spine_bones_width, 280);
    let next = save(LayoutChange::SpineBones(302)).unwrap();
    assert_eq!(next.split_layout.assets_tree_width, 446);
    assert_eq!(next.split_layout.spine_bones_width, 302);
    let before = read_config_at(&path).unwrap();
    assert!(before.contains("; 保留\r\nlast_category=薄荷\r\n"));
    assert!(before.contains("custom=1"));
    assert!(!before.contains("ui_corner_radius"));
    assert_eq!(
        SplitLayout::read(&parse_ini(&before, true).unwrap()),
        next.split_layout
    );
    let err = write_text_atomically(&path, "test", Some(original)).unwrap_err();
    assert!(err.is::<ConfigFileConflict>());
    assert_eq!(fs::read_to_string(&path).unwrap(), before);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt as _;
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&path)
            .unwrap();
        assert!(save(LayoutChange::Reset).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), before);
        assert!(
            !path
                .with_extension(format!("ini.{}.tmp", std::process::id()))
                .exists()
        );
        drop(held);
    }
    let reset = save(LayoutChange::Reset).unwrap();
    assert_eq!(reset.split_layout, SplitLayout::default());
    assert_eq!(reset.last_category, "薄荷");
    fs::remove_file(path).unwrap();
}
