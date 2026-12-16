use super::*;

#[test]
fn archives_and_cache_follow_the_configured_paks_directory() {
    let tmp = tempfile::tempdir().unwrap();
    let paks = tmp.path().join("Game Data").join("Paks");
    fs::create_dir_all(&paks).unwrap();
    fs::write(paks.join("test.pak"), []).unwrap();
    let mut config = AppConfigData {
        game_directory: String::new(),
        paks_directory: paks.display().to_string(),
        ..Default::default()
    };
    assert!(config.workbench_ready());
    assert_eq!(list_game_archives(&config), ["Paks/test.pak"]);
    let cache = asset_cache_root(&config);
    config.game_directory = "D:/Other".into();
    assert_eq!(asset_cache_root(&config), cache);
    config.paks_directory.clear();
    assert!(!config.workbench_ready());
    assert!(list_game_archives(&config).is_empty());
    assert_ne!(asset_cache_root(&config), cache);
}

#[test]
fn export_failure_restores_current_and_previous_files() {
    use std::os::windows::fs::OpenOptionsExt;
    for locked in ["a", "c", "d"] {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let src = root.join("organized");
        fs::create_dir_all(src.join("d")).unwrap();
        for file in ["a", "b", "c", "d/file"] {
            fs::write(src.join(file), "new").unwrap();
        }
        for file in ["a", "c", "d"] {
            fs::write(root.join(file), "old").unwrap();
        }
        let _lock = (locked != "d").then(|| {
            fs::OpenOptions::new()
                .read(true)
                .share_mode(1)
                .open(src.join(locked))
                .unwrap()
        });
        let error = publish_export_transaction(&src, root).unwrap_err();
        assert!(error.to_string().contains("已回滚"));
        for file in ["a", "c", "d"] {
            assert_eq!(fs::read(root.join(file)).unwrap(), b"old");
        }
        assert!(!root.join("b").exists());
    }
}

#[test]
fn failed_restore_keeps_backup() {
    let tmp = tempfile::tempdir().unwrap();
    let backup = tmp.path().join("backup");
    fs::write(&backup, "old").unwrap();
    assert!(rollback_export(&[(tmp.path().to_owned(), Some(backup.clone()))]).is_err());
    assert_eq!(fs::read(backup).unwrap(), b"old");
}

#[test]
fn redacts_64_hex_aes_keys_in_errors() {
    let raw =
        "invalid key 0x0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef failed";
    let redacted = redact_aes_key(raw);
    assert!(!redacted.contains("0123456789abcdef"));
    assert!(redacted.contains("〔已隐藏〕"));
}

#[test]
fn effective_assets_prefers_highest_order_and_classifies_export_kinds() {
    let rows = vec![
        AssetEntry {
            path: "HT/Content/Char/T_Body.uasset".into(),
            archive: "Paks/base.utoc".into(),
            size: 100,
            encrypted: false,
            order: 1,
            asset_class: Some("Texture2D".into()),
        },
        AssetEntry {
            path: "HT/Content/Char/T_Body.uasset".into(),
            archive: "PatchPaks/patch.utoc".into(),
            size: 120,
            encrypted: false,
            order: 5,
            asset_class: Some("Texture2D".into()),
        },
    ];
    let eff = compute_effective_assets(&rows);
    let winner = eff.get("ht/content/char/t_body.uasset").unwrap();
    assert_eq!(winner.size, 120);
    assert_eq!(asset_export_kind(winner), Some(AssetExportKind::Texture));
}
