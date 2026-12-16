use super::*;

#[test]
fn obsolete_visual_keys_are_removed_without_touching_other_settings() {
    let original = "[Preferences]\r\n; 保留注释\r\nui_corner_radius=24\r\nbackground_mask_opacity=91\r\nlast_category=薄荷\r\nrestore_last_category=1\r\n[Paths]\r\nbackups_directory=E:/Mods\r\n[Custom]\r\nui_corner_radius=9\r\n[Debug]\r\nfps_counter=1\r\n";
    let mut ini = parse_ini(original, true).unwrap();
    let before = build_config_from_ini(&ini, &IniFile::default(), PathBuf::new(), Arc::default());
    remove_obsolete_keys(&mut ini);
    let text = update_ini_text(original, &ini);
    assert_eq!(
        text,
        original.replace("ui_corner_radius=24\r\nbackground_mask_opacity=91\r\n", "")
    );
    assert_eq!(
        build_config_from_ini(
            &parse_ini(&text, true).unwrap(),
            &IniFile::default(),
            PathBuf::new(),
            Arc::default()
        ),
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
    let original = "[Preferences]\r\n; 保留\r\nlast_game=nte\r\nui_corner_radius=16\r\n[SplitPane]\r\ncustom=1\r\n";
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, original).unwrap();
    let save = |change| {
        update_config(
            &AppConfigData {
                config_path: path.clone(),
                ..Default::default()
            },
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
    assert!(before.contains("; 保留\r\nlast_game=nte\r\n"));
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
    assert_eq!(reset.game.id, "nte");
    fs::remove_file(path).unwrap();
}

#[test]
fn game_rules_reject_unsafe_paths_and_unknown_versions() {
    let base = "[Game]\r\nversion=1\r\nname=示例\r\ntheme=SP\r\n";
    assert!(GameRules::parse("../bad", base).is_err());
    assert!(GameRules::parse("demo", &base.replace("version=1", "version=2")).is_err());
    for field in [
        "[Paths]\r\nmods=../shared",
        "[Paths]\r\nlauncher=C:\\Game.exe",
        "[Paths]\r\nlauncher=run.cmd",
        "[Paths]\r\npaks=//server/share",
        "[Workbench]\r\ndefault_mapping=../file.usmap",
        "[Workbench]\r\nproject=..",
        "[Mods]\r\nrename_suffix=../../other",
    ] {
        assert!(
            GameRules::parse("demo", &format!("{base}{field}")).is_err(),
            "{field}"
        );
    }
    let game = GameRules::parse(
        "demo",
        &format!("{base}[Community]\r\ngamebanana_id=0\r\nayakamods_path=//other.site"),
    )
    .unwrap();
    assert!(game.ayakamods_url.is_none() && game.gamebanana_id.is_none());
}

fn games_without_local_settings(root: &Path) -> Vec<Arc<GameRules>> {
    let games = GameRules::discover(root).unwrap();
    for game in &games {
        let (_, mut ini) = game.read_ini().unwrap();
        for key in ["game_directory", "backups_directory", "workbench_mapping"] {
            ini.set("Paths", key, "");
        }
        ini.set("Workbench", "aes_key", "");
        ini.set("Categories", "last_category", "");
        fs::write(game.path.as_ref().unwrap(), serialize_ini(&ini)).unwrap();
    }
    games
}

#[test]
fn global_config_shares_preferences_and_isolates_game_paths() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../.tmp")
        .join(format!("games-{}", std::process::id()));
    let games = games_without_local_settings(&root);
    assert_eq!(games[0].id, "nte");
    let prefs = root.join("config.ini");
    let nte = AppConfigData::load(&prefs, &games).unwrap();
    assert!(nte.game_directory.is_empty() && nte.mods_directory.is_empty());
    assert!(nte.game_launcher.is_empty() && !nte.library_ready() && !nte.workbench_ready());
    let nte = update_config(
        &nte,
        AppConfigPatch {
            game_directory: Some("D:/NTE".into()),
            bg_service_exe: Some("D:/Background.exe".into()),
            restore_last_category: Some(true),
            workbench_aes_key: Some("nte-only".into()),
            split_layout: Some(LayoutChange::AssetsTree(444)),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(nte.game_launcher.ends_with("/NTELauncher.exe"));
    assert!(nte.library_ready() && nte.workbench_ready() && nte.game.supports_packages());
    let sp = AppConfigData::load(&prefs, &games[1..]).unwrap();
    assert_eq!(sp.config_path, nte.config_path);
    assert_eq!(sp.bg_service_exe, nte.bg_service_exe);
    assert!(sp.restore_last_category);
    assert_eq!(sp.split_layout.assets_tree_width, 444);
    assert!(sp.workbench_aes_key.is_empty());
    assert_eq!(AppConfigData::load(&prefs, &games).unwrap(), sp);
    assert_eq!(sp.game.id, "sp");
    assert!(sp.game_directory.is_empty() && sp.backups_directory.is_empty());
    assert!(sp.mods_directory.is_empty() && sp.game_launcher.is_empty());
    assert!(!sp.library_ready() && !sp.workbench_ready() && !sp.game.supports_packages());
    assert_eq!(sp.categories, ["侦探", "阿芙", "厄什栗", "灰姑娘"]);
    assert_eq!(sp.category_order, sp.categories);
    assert!(sp.exclusive_install_exempt_groups.is_empty());
    let rules = root.join("games/demo/game.ini");
    fs::create_dir_all(rules.parent().unwrap()).unwrap();
    let demo = "[Game]\r\nversion=1\r\nname=示例\r\ntheme=SP\r\n[Paths]\r\nlauncher=Bin/Start.exe\r\nmods=Paks/~mods\r\n[Mods]\r\nformat=ue_iostore\r\n[Process]\r\nnames=Demo.exe\r\n[Categories]\r\nnames=甲,乙\r\n";
    fs::write(&rules, demo).unwrap();
    let games = GameRules::discover(&root).unwrap();
    let demo_rules = games.iter().find(|g| g.id == "demo").unwrap();
    let config = AppConfigData::load(&prefs, std::slice::from_ref(demo_rules)).unwrap();
    assert!(!config.library_ready());
    let next = update_config(
        &config,
        AppConfigPatch {
            game_directory: Some("D:\\Example\\".into()),
            backups_directory: Some("D:/Backups".into()),
            last_category: Some("乙".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(next.library_ready());
    assert_eq!(next.game_launcher, "D:/Example/Bin/Start.exe");
    assert_eq!(next.mods_directory, "D:/Example/Paks/~mods");
    assert_eq!(next, config.reload().unwrap());
    assert_eq!(sp, sp.reload().unwrap());
    let raw = fs::read_to_string(&rules).unwrap();
    assert!(raw.contains("game_directory=D:/Example"));
    assert!(raw.contains("last_category=乙"));
    let global = fs::read_to_string(&prefs).unwrap();
    assert!(
        !global.contains("[Game.")
            && !global
                .lines()
                .any(|line| line.starts_with("last_category="))
            && !global.contains("aes_key=")
    );
    assert!(global.contains("exe_path=D:/Background.exe"));
    fs::write(&rules, raw.replace("甲,乙", "甲,乙,丙")).unwrap();
    let games = GameRules::discover(&root).unwrap();
    let updated = AppConfigData::load(&prefs, &games).unwrap();
    assert_eq!(updated.categories, ["甲", "乙", "丙"]);
    assert_eq!(updated.last_category, "乙");
    assert_eq!(nte.reload().unwrap(), nte);
    assert!(!root.join("games.ini").exists());
    assert!(
        games
            .iter()
            .all(|g| !root.join("games").join(&g.id).join("user.ini").exists())
    );
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn old_absolute_paths_collapse_to_one_root_and_follow_moves() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../.tmp")
        .join(format!("game-root-{}", std::process::id()));
    let games = games_without_local_settings(&root);
    let global = root.join("config.ini");
    let local = root.join("games/nte/game.ini");
    let sp = root.join("games/sp/game.ini");
    let inactive = fs::read_to_string(&sp).unwrap();
    let preferences = "[Preferences]\r\nlast_game=nte\r\n; 保留\r\n";
    fs::write(&global, preferences).unwrap();
    let game = &games[0];
    let raw = fs::read_to_string(&local)
        .unwrap()
        .replace(
            "game_directory=\r\n",
            &format!(
                "; 保留\r\nmods_directory=D:\\Game A\\{}\\\r\ngame_launcher=D:/Game A/{}\r\n",
                game.mods.replace('/', "\\"),
                game.launcher
            ),
        )
        .replace("backups_directory=", "backups_directory=F:/Backups");
    fs::write(&local, raw).unwrap();
    let loaded = AppConfigData::load(&global, &games).unwrap();
    assert_eq!(loaded.game_directory, "D:/Game A");
    assert_eq!(loaded.mods_directory, format!("D:/Game A/{}", game.mods));
    assert_eq!(loaded.game_launcher, "D:/Game A/NTELauncher.exe");
    let saved = fs::read_to_string(&local).unwrap();
    assert!(saved.contains("game_directory=D:/Game A") && saved.contains("; 保留"));
    assert!(!saved.contains("mods_directory=") && !saved.contains("game_launcher="));
    assert_eq!(AppConfigData::load(&global, &games).unwrap(), loaded);
    assert_eq!(fs::read_to_string(&local).unwrap(), saved);
    let moved = update_config(
        &loaded,
        AppConfigPatch {
            game_directory: Some("C:/Moved".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(moved.game_launcher, "C:/Moved/NTELauncher.exe");
    assert_eq!(moved.mods_directory, format!("C:/Moved/{}", game.mods));
    assert_eq!(moved.backups_directory, "F:/Backups");
    assert_eq!(loaded.reload().unwrap(), moved);
    assert_eq!(fs::read_to_string(&global).unwrap(), preferences);
    assert_eq!(fs::read_to_string(&sp).unwrap(), inactive);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn startup_moves_active_and_inactive_game_fields_once() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../.tmp")
        .join(format!("migrate-games-{}", std::process::id()));
    let games = games_without_local_settings(&root);
    let path = root.join("config.ini");
    let nte_path = root.join("games/nte/game.ini");
    let sp_path = root.join("games/sp/game.ini");
    fs::write(&path, "[Preferences]\r\n; 保留\r\nlast_game=sp\r\nrestore_last_category=1\r\n[Game.nte]\r\nmods_directory=D:/NTE/Mods\r\nbackups_directory=D:/Backup\r\ngame_launcher=D:/NTE/Run.exe\r\nnames=甲,乙\r\nmod_category_order=乙,甲\r\nexclusive_install_exempt_groups=特例\r\nlast_category=乙\r\naes_key=only-nte\r\n[Game.sp]\r\ngame_directory=D:/SP\r\nworkbench_mapping=D:/SP/usmap\r\n[Game.other]\r\nlast_category=保留\r\n").unwrap();
    let sp = AppConfigData::load(&path, &games).unwrap();
    assert_eq!(sp.game.id, "sp");
    assert_eq!(sp.game_directory, "D:/SP");
    assert_eq!(sp.workbench_mapping, "D:/SP/usmap");
    assert!(sp.workbench_aes_key.is_empty() && sp.last_category.is_empty());
    let global = fs::read_to_string(&path).unwrap();
    assert!(global.contains("; 保留\r\nlast_game=sp"));
    assert!(global.contains("[Game.other]\r\nlast_category=保留"));
    assert!(!global.contains("[Game.nte]") && !global.contains("[Game.sp]"));
    assert!(!global.contains("only-nte"));
    let nte_raw = fs::read_to_string(&nte_path).unwrap();
    let sp_raw = fs::read_to_string(&sp_path).unwrap();
    assert!(nte_raw.contains("launcher=NTELauncher.exe") && nte_raw.contains("aes_key=only-nte"));
    assert!(!sp_raw.contains("only-nte"));
    assert_eq!(AppConfigData::load(&path, &games).unwrap(), sp);
    assert_eq!(fs::read_to_string(&path).unwrap(), global);
    let nte = AppConfigData::load(&path, &games[..1]).unwrap();
    assert_eq!(nte.mods_directory, "D:/NTE/Mods");
    assert_eq!(nte.backups_directory, "D:/Backup");
    assert_eq!(nte.game_launcher, "D:/NTE/Run.exe");
    assert_eq!(nte.categories, ["甲", "乙"]);
    assert_eq!(nte.category_order, ["乙", "甲"]);
    assert_eq!(nte.exclusive_install_exempt_groups, ["特例"]);
    assert_eq!(nte.last_category, "乙");
    assert_eq!(nte.workbench_aes_key, "only-nte");
    assert_eq!(fs::read_to_string(&nte_path).unwrap(), nte_raw);
    assert_eq!(fs::read_to_string(&sp_path).unwrap(), sp_raw);
    let before = nte.read_config_file().unwrap();
    let next = update_config(
        &nte,
        AppConfigPatch {
            game_directory: Some("C:/Moved".into()),
            category_order: Some(vec!["甲".into(), "乙".into()]),
            exclusive_install_exempt_groups: Some(vec![]),
            last_category: Some("甲".into()),
            workbench_aes_key: Some("updated".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(before, next.read_config_file().unwrap());
    assert_eq!(next.game_launcher, "C:/Moved/NTELauncher.exe");
    assert_eq!(next, nte.reload().unwrap());
    assert_eq!(sp, sp.reload().unwrap());
    assert_eq!(fs::read_to_string(&sp_path).unwrap(), sp_raw);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn legacy_import_keeps_global_options_and_unrelated_keys() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../.tmp")
        .join(format!("legacy-games-{}", std::process::id()));
    let games = games_without_local_settings(&root);
    let path = root.join("config.ini");
    let raw = "[Paths]\r\nmods_directory=E:/NTE/Mods\r\nbackups_directory=E:/NTE/Backups\r\ngame_launcher=E:/NTE/Start.exe\r\n[Workbench]\r\naes_key=nte-only\r\n[BgService]\r\nexe_path=D:/Background.exe\r\n[Categories]\r\nnames=甲,乙\r\n[Preferences]\r\n; 保留\r\nlast_category=乙\r\nrestore_last_category=1\r\n[Custom]\r\nuntouched=1\r\n";
    fs::write(&path, raw).unwrap();
    let nte = AppConfigData::load(&path, &games).unwrap();
    assert_eq!(nte.last_category, "乙");
    assert_eq!(nte.workbench_aes_key, "nte-only");
    let global = nte.read_config_file().unwrap();
    assert!(global.contains("; 保留\r\n") && global.contains("[Custom]\r\nuntouched=1"));
    assert!(global.contains("last_game=nte") && !global.contains("aes_key"));
    let sp = AppConfigData::load(&path, &games[1..]).unwrap();
    assert_eq!(sp.bg_service_exe, nte.bg_service_exe);
    assert!(sp.restore_last_category && sp.last_category.is_empty());
    assert!(sp.game_launcher.is_empty() && sp.workbench_aes_key.is_empty());
    assert!(sp.mods_directory.is_empty() && sp.backups_directory.is_empty());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn global_conflict_rolls_back_game_file_without_overwriting_external_edit() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../.tmp")
        .join(format!("conflict-games-{}", std::process::id()));
    let games = GameRules::discover(&root).unwrap();
    let path = root.join("config.ini");
    let game_path = root.join("games/nte/game.ini");
    let original = fs::read_to_string(&game_path).unwrap();
    let mut local = parse_ini(&original, true).unwrap();
    local.set("Workbench", "aes_key", "cancelled");
    let changed = "[Preferences]\r\nlast_game=sp\r\n";
    fs::write(&path, changed).unwrap();
    let result = ConfigWrite::commit(&[
        ConfigWrite::new(&game_path, original.clone(), &local),
        ConfigWrite::new(&path, String::new(), &default_ini()),
    ]);
    assert!(result.unwrap_err().is::<ConfigFileConflict>());
    assert_eq!(fs::read_to_string(&game_path).unwrap(), original);
    assert_eq!(fs::read_to_string(&path).unwrap(), changed);
    assert_eq!(games.len(), 2);
    fs::remove_dir_all(root).unwrap();
}
