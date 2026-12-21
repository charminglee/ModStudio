use std::fs;
use std::path::PathBuf;

use modstudio_core::config::{AppConfigPatch, GameRules, update_config};
use modstudio_mods::manifest::{Manifest, save_manifest};

use super::*;

#[test]
fn startup_reads_each_game_without_switching_and_skips_history_only_and_other_providers() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap()
        .join(".tmp")
        .join(format!("global-check-{}", uuid::Uuid::new_v4()));
    let games = GameRules::discover(&root).unwrap();
    let path = root.join("config.ini");
    let mut config = AppConfigData::load(&path, &games).unwrap();
    for (i, game) in games.iter().enumerate() {
        config.game = game.clone();
        let base = root.join(&game.id);
        let backups = base.join("backups");
        let mods = base.join("mods");
        update_config(
            &config,
            AppConfigPatch {
                backups_directory: Some(backups.display().to_string()),
                mods_directory: Some(mods.display().to_string()),
                ..Default::default()
            },
        )
        .unwrap();
        let mut manifest = Manifest::default();
        for (name, url) in [
            ("local", format!("https://gamebanana.com/mods/{}", i + 1)),
            ("removed", "https://gamebanana.com/mods/99".to_owned()),
            ("other", "https://ayakamods.com/mods/32".to_owned()),
        ] {
            if name != "removed" {
                fs::create_dir_all(backups.join(name)).unwrap();
            }
            manifest.mods.entry(name.into()).or_default().source_url = Some(url);
        }
        assert!(save_manifest(&backups, &manifest).success);
    }
    let before = fs::read(&path).unwrap();
    assert!(games.len() >= 2);
    for (i, game) in games.iter().enumerate() {
        config.game = game.clone();
        assert_eq!(discover_ids(&config).unwrap(), vec![i as u64 + 1]);
    }
    assert_eq!(fs::read(path).unwrap(), before);
    fs::remove_dir_all(root).unwrap();
}
