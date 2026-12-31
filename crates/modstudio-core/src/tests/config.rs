use super::*;

#[test]
fn tray_preferences_default_and_round_trip() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../.tmp")
        .join(format!("tray-{}.ini", std::process::id()));
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(
        &path,
        "[Preferences]\r\ndefault_page=unknown\r\ntray_memory_release=5\r\n",
    )
    .unwrap();
    let mut config = AppConfigData {
        config_path: path.clone(),
        ..Default::default()
    }
    .reload()
    .unwrap();
    assert_eq!(config.default_page, DefaultPage::Mods);
    assert_eq!(config.tray_memory_release.delay(), Some(Duration::from_secs(180)));
    assert!(config.close_to_tray && !config.reopen_default_page);
    for (page, release, seconds) in [
        (DefaultPage::Workbench, MemoryRelease::Never, None),
        (DefaultPage::GameBanana, MemoryRelease::Immediately, Some(0)),
        (DefaultPage::AyakaMods, MemoryRelease::TenMinutes, Some(600)),
        (DefaultPage::Mods, MemoryRelease::ThirtyMinutes, Some(1800)),
        (DefaultPage::Mods, MemoryRelease::ThreeMinutes, Some(180)),
    ] {
        config = update_config(
            &config,
            AppConfigPatch {
                default_page: Some(page),
                close_to_tray: Some(false),
                tray_memory_release: Some(release),
                reopen_default_page: Some(true),
                ..Default::default()
            },
        )
        .unwrap()
        .reload()
        .unwrap();
        assert_eq!(config.default_page, page);
        assert_eq!(config.tray_memory_release, release);
        assert_eq!(release.delay(), seconds.map(Duration::from_secs));
        assert!(!config.close_to_tray && config.reopen_default_page);
    }
    fs::remove_file(path).unwrap();
}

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
fn community_preferences_preserve_existing_install_choice_and_allow_unlinking() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../.tmp")
        .join(format!("community-{}.ini", std::process::id()));
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "[Preferences]\r\ngamebanana_install_after_download=1\r\n").unwrap();
    let old = AppConfigData {
        config_path: path.clone(),
        ..Default::default()
    }
    .reload()
    .unwrap();
    assert!(old.gamebanana_install_after_download && old.gamebanana_show_new);
    assert!(old.gamebanana_username.is_empty());
    let configured = update_config(
        &old,
        AppConfigPatch {
            gamebanana_username: Some("  #示例 & 玩家  ".into()),
            gamebanana_show_new: Some(false),
            ..Default::default()
        },
    )
    .unwrap();
    let saved = configured.reload().unwrap();
    assert_eq!(saved.gamebanana_username, "#示例 & 玩家");
    assert!(!saved.gamebanana_show_new && saved.gamebanana_install_after_download);
    assert!(
        update_config(
            &saved,
            AppConfigPatch {
                gamebanana_username: Some("name\r\nlast_game=sp".into()),
                ..Default::default()
            },
        )
        .is_err()
    );
    assert_eq!(saved.reload().unwrap(), saved);
    let cleared = update_config(
        &saved,
        AppConfigPatch {
            gamebanana_username: Some(" ".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(cleared.reload().unwrap().gamebanana_username.is_empty());
    assert!(!cleared.gamebanana_show_new);
    fs::remove_file(path).unwrap();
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
    assert_eq!(SplitLayout::read(&ini).sidebar_width, 205);
    for invalid in ["159", "401", "-1", "损坏"] {
        ini.set("SplitPane", "sidebar_width", invalid);
        let layout = SplitLayout::read(&ini);
        assert_eq!(layout.sidebar_width, 205);
        assert_eq!(layout.assets_tree_width, 360);
    }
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
    for (input, expected) in [(45, 160), (420, 400)] {
        let config = save(LayoutChange::Sidebar(input)).unwrap();
        assert_eq!(config.split_layout.sidebar_width, expected);
        assert_eq!(config.reload().unwrap().split_layout, config.split_layout);
    }
    let next = save(LayoutChange::SpineBones(302)).unwrap();
    assert_eq!(next.split_layout.sidebar_width, 400);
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
        assert!(save(LayoutChange::ResetWorkbench).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), before);
        assert!(
            !path
                .with_extension(format!("ini.{}.tmp", std::process::id()))
                .exists()
        );
        drop(held);
    }
    let workbench = save(LayoutChange::ResetWorkbench).unwrap();
    assert_eq!(
        workbench.split_layout,
        SplitLayout {
            sidebar_width: 400,
            ..Default::default()
        }
    );
    let reset = save(LayoutChange::Sidebar(205)).unwrap();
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
        "[Paths]\r\nlauncher=C:Game.exe",
        "[Paths]\r\nlauncher=run.cmd",
        "[Paths]\r\npaks=/relative",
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

fn game_by_id<'a>(games: &'a [Arc<GameRules>], id: &str) -> &'a Arc<GameRules> {
    games
        .iter()
        .find(|game| game.id == id)
        .unwrap_or_else(|| panic!("未注册游戏「{id}」"))
}

#[test]
fn builtin_games_match_asset_directories_and_preserve_local_rules() {
    let assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/games");
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../.tmp")
        .join(format!("builtin-games-{}", std::process::id()));
    let builtins = GameRules::builtins();
    assert_eq!(*builtins[0], GameRules::default());
    let mut count = 0;
    for entry in fs::read_dir(assets).unwrap() {
        let dir = entry.unwrap().path();
        if !dir.join("game.ini").is_file() {
            continue;
        }
        let id = dir.file_name().unwrap().to_str().unwrap();
        let game = game_by_id(&builtins, id);
        assert_eq!(
            game.template(),
            fs::read_to_string(dir.join("game.ini")).unwrap()
        );
        let logo = dir.join("logo.png");
        assert!(
            game.builtin_logo() == logo.is_file().then(|| fs::read(logo).unwrap()).as_deref(),
            "游戏「{id}」的标志与源文件不一致"
        );
        let icon = dir.join("icon.png");
        assert!(
            game.builtin_icon() == icon.is_file().then(|| fs::read(icon).unwrap()).as_deref(),
            "游戏「{id}」的启动器图标与源文件不一致"
        );
        count += 1;
    }
    assert_eq!(builtins.len(), count);
    let discovered = GameRules::discover(&root).unwrap();
    assert!(
        discovered
            .iter()
            .map(|g| &g.id)
            .eq(builtins.iter().map(|g| &g.id))
    );
    let path = discovered[0].config_path().unwrap();
    let local = "[Game]\r\nversion=1\r\nname=自定义名称\r\ntheme=SP\r\n";
    fs::write(path, local).unwrap();
    let updated = GameRules::discover(&root).unwrap();
    assert_eq!(updated[0].name, "自定义名称");
    assert_eq!(updated[0].builtin_logo(), builtins[0].builtin_logo());
    assert_eq!(fs::read_to_string(path).unwrap(), local);
    fs::remove_dir_all(root).unwrap();
}

fn games_without_local_settings(root: &Path) -> Vec<Arc<GameRules>> {
    let games = GameRules::discover(root).unwrap();
    for game in &games {
        let (_, mut ini) = game.read_ini().unwrap();
        for key in [
            "game_directory",
            "launcher",
            "mods",
            "paks",
            "backups_directory",
            "workbench_mapping",
        ] {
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
    assert!(nte.bg_exit_on_fullscreen);
    assert!(nte.random_on_launch_enabled);
    assert!(nte.verify_mods_on_launch);
    assert!(nte.minimize_after_game_launch);
    assert!(nte.game_directory.is_empty() && nte.mods_directory.is_empty());
    assert!(nte.game_launcher.is_empty() && !nte.library_ready() && !nte.workbench_ready());
    let nte = update_config(
        &nte,
        AppConfigPatch {
            game_directory: Some("D:/NTE".into()),
            game_launcher: Some("C:/Launch/NTELauncher.exe".into()),
            mods_directory: Some("E:/Mods".into()),
            paks_directory: Some("F:/Paks".into()),
            workbench_mapping: Some("G:/Mapping.usmap".into()),
            bg_service_exe: Some("D:/Background.exe".into()),
            bg_exit_on_fullscreen: Some(false),
            restore_last_category: Some(true),
            random_on_launch_enabled: Some(false),
            verify_mods_on_launch: Some(false),
            minimize_after_game_launch: Some(false),
            workbench_aes_key: Some("nte-only".into()),
            split_layout: Some(LayoutChange::AssetsTree(444)),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(nte.game_launcher.ends_with(r"\NTELauncher.exe"));
    assert!(nte.library_ready() && nte.workbench_ready() && nte.game.supports_packages());
    let sp_rules = game_by_id(&games, "sp");
    let sp = AppConfigData::load(&prefs, std::slice::from_ref(sp_rules)).unwrap();
    assert_eq!(sp.config_path, nte.config_path);
    assert_eq!(sp.bg_service_exe, nte.bg_service_exe);
    assert!(!sp.bg_exit_on_fullscreen);
    assert!(sp.restore_last_category);
    assert!(!sp.random_on_launch_enabled);
    assert!(!sp.verify_mods_on_launch);
    assert!(!sp.minimize_after_game_launch);
    assert_eq!(sp.split_layout.assets_tree_width, 444);
    assert!(sp.workbench_aes_key.is_empty());
    assert_eq!(AppConfigData::load(&prefs, &games).unwrap(), sp);
    assert_eq!(sp.game.id, "sp");
    assert!(sp.game_directory.is_empty() && sp.backups_directory.is_empty());
    assert!(sp.mods_directory.is_empty() && sp.game_launcher.is_empty());
    assert!(!sp.library_ready() && !sp.workbench_ready() && !sp.game.supports_packages());
    let defaults = AppConfigData::defaults(sp_rules.clone());
    assert_eq!(sp.categories, defaults.categories);
    assert!(sp.paks_directory.is_empty() && sp.workbench_mapping.is_empty());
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
            categories: Some(vec!["乙".into(), "甲".into()]),
            last_category: Some("乙".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(next.categories, ["乙", "甲"]);
    assert!(next.library_ready());
    assert_eq!(next.game_launcher, r"D:\Example\Bin\Start.exe");
    assert_eq!(next.mods_directory, r"D:\Example\Paks\~mods");
    assert_eq!(next, config.reload().unwrap());
    assert_eq!(sp, sp.reload().unwrap());
    let raw = fs::read_to_string(&rules).unwrap();
    assert!(raw.contains(r"game_directory=D:\Example"));
    assert!(raw.contains("last_category=乙"));
    let global = fs::read_to_string(&prefs).unwrap();
    assert!(
        !global.contains("[Game.")
            && !global
                .lines()
                .any(|line| line.starts_with("last_category="))
            && !global.contains("aes_key=")
    );
    assert!(global.contains(r"exe_path=D:\Background.exe"));
    fs::write(&rules, raw.replace("乙,甲", "甲,乙,丙")).unwrap();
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
fn only_current_game_settings_are_read_and_missing_config_uses_defaults() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../.tmp")
        .join(format!("current-games-{}", std::process::id()));
    let games = games_without_local_settings(&root);
    let global = root.join("config.ini");
    let local = root.join("games/nte/game.ini");
    assert_eq!(games[0].data_dir(), local.parent().unwrap());
    assert_eq!(game_by_id(&games, "sp").data_dir(), root.join("games/sp"));
    let stale = "[Preferences]\r\nlast_game=nte\r\n[Game.nte]\r\ngame_directory=D:/Other\r\n[Paths]\r\nbackups_directory=D:/Other/Backups\r\n[Workbench]\r\naes_key=ignored\r\n";
    fs::write(&global, stale).unwrap();
    let raw = fs::read_to_string(&local).unwrap().replace(
        "game_directory=\r\n",
        "mods_directory=F:/Mods\r\ngame_launcher=F:/Run.exe\r\n",
    );
    fs::write(&local, &raw).unwrap();
    let loaded = AppConfigData::load(&global, &games).unwrap();
    assert!(loaded.game_directory.is_empty() && loaded.mods_directory.is_empty());
    assert!(loaded.game_launcher.is_empty() && loaded.workbench_aes_key.is_empty());
    assert_ne!(loaded.backups_directory, r"D:\Other\Backups");
    assert_eq!(fs::read_to_string(&global).unwrap(), stale);
    assert_eq!(fs::read_to_string(&local).unwrap(), raw);
    let moved = update_config(
        &loaded,
        AppConfigPatch {
            game_directory: Some("C:/Moved".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(moved.game_launcher.is_empty() && moved.mods_directory.is_empty());
    fs::remove_file(&global).unwrap();
    assert_eq!(AppConfigData::load(&global, &games).unwrap(), moved);
    assert_eq!(
        fs::read_to_string(&global).unwrap(),
        serialize_ini(&default_ini())
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn windows_paths_keep_drive_and_network_roots() {
    assert_eq!(normalize_path_input(" D:/ "), r"D:\");
    assert_eq!(normalize_path_input(r"//server/share\目录/"), r"\\server\share\目录");
    let backups = normalize_path_input(r"E:/SpMod\Backups/");
    assert_eq!(
        Path::new(&backups).join("主角-原皮之链").to_string_lossy(),
        r"E:\SpMod\Backups\主角-原皮之链"
    );
}

#[test]
fn legacy_paths_migrate_once_and_new_paths_are_independent() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../.tmp")
        .join(format!("absolute-paths-{}", std::process::id()));
    let path = root.join("games/nte/game.ini");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let original = "\u{feff}[Game]\r\nversion=1\r\nname=示例\r\ntheme=NTE\r\n; 以下路径都相对于用户选择的游戏安装目录。\r\n[Paths]\r\n; 保留\r\ngame_directory=D:\\Game Dir\\\r\nlauncher=Bin\\Start.exe\r\nmods=Custom/Mods\r\npaks=F:\\Assets\r\nbackups_directory=E:/Backup\r\nworkbench_mapping=\r\n[Workbench]\r\nproject=HT\r\nengine=UE5_6\r\n";
    fs::write(&path, original).unwrap();
    let games = GameRules::discover(&root).unwrap();
    let config = AppConfigData::load(&root.join("config.ini"), &games).unwrap();
    assert_eq!(config.game_launcher, r"D:\Game Dir\Bin\Start.exe");
    assert_eq!(config.mods_directory, r"D:\Game Dir\Custom\Mods");
    assert_eq!(config.paks_directory, r"F:\Assets");
    let migrated = fs::read_to_string(&path).unwrap();
    assert_eq!(
        migrated,
        original
            .replace("Bin\\Start.exe", &config.game_launcher)
            .replace("Custom/Mods", &config.mods_directory)
            .replace(
                "workbench_mapping=\r\n",
                "workbench_mapping=\r\nworkbench_exports=E:\\NteMod\\Exports\r\nlast_asset_export_directory=\r\n"
            )
            .replace(
                "; 以下路径都相对于用户选择的游戏安装目录。",
                "; 各项独立填写绝对路径，属性映射文件留空时使用默认映射。"
            )
    );
    let moved = update_config(
        &config,
        AppConfigPatch {
            game_directory: Some("Z:\\".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(moved.game_directory, r"Z:\");
    assert_eq!(moved.game_launcher, config.game_launcher);
    assert_eq!(moved.mods_directory, config.mods_directory);
    assert_eq!(moved.paks_directory, config.paks_directory);
    let changed = update_config(
        &moved,
        AppConfigPatch {
            game_launcher: Some("C:/Start.exe".into()),
            mods_directory: Some("E:/Other".into()),
            paks_directory: Some("G:/Other/Paks".into()),
            workbench_mapping: Some("D:/My.usmap".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(changed.workbench_ready());
    assert_eq!(
        changed,
        AppConfigData::load(&root.join("config.ini"), &games).unwrap()
    );
    let saved = fs::read_to_string(&path).unwrap();
    for line in [
        r"launcher=C:\Start.exe",
        r"mods=E:\Other",
        r"paks=G:\Other\Paks",
        r"workbench_mapping=D:\My.usmap",
    ] {
        assert!(saved.contains(line));
    }
    for patch in [
        AppConfigPatch {
            game_launcher: Some("C:/Launch.cmd".into()),
            ..Default::default()
        },
        AppConfigPatch {
            mods_directory: Some("Mods".into()),
            ..Default::default()
        },
        AppConfigPatch {
            workbench_mapping: Some("custom.usmap".into()),
            ..Default::default()
        },
    ] {
        assert!(update_config(&changed, patch).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), saved);
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn legacy_export_paths_migrate_to_nte_once_and_remain_game_specific() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../.tmp")
        .join(format!("export-paths-{}", std::process::id()));
    let games = GameRules::discover(&root).unwrap();
    let global = root.join("config.ini");
    let original = "[Preferences]\r\nlast_game=sp\r\n[Paths]\r\n; 保留\r\nother=X:/Other\r\nworkbench_exports=D:\\Exports\r\nlast_asset_export_directory=D:/Exports/真红猎龙者\r\n";
    fs::write(&global, original).unwrap();
    let sp = AppConfigData::load(&global, &games).unwrap();
    assert_eq!(sp.workbench_exports, r"E:\SpMod\Exports");
    assert!(sp.last_asset_export_directory.is_empty());
    assert_eq!(fs::read_to_string(&global).unwrap(), original);
    let sp = update_config(
        &sp,
        AppConfigPatch {
            workbench_exports: Some("F:/SpExports".into()),
            last_asset_export_directory: Some("F:/SpExports/角色".into()),
            ..Default::default()
        },
    )
    .unwrap();
    let nte = AppConfigData::load(&global, &games[..1]).unwrap();
    assert_eq!(nte.workbench_exports, r"D:\Exports");
    assert_eq!(nte.last_asset_export_directory, r"D:\Exports\真红猎龙者");
    let migrated = fs::read_to_string(&global).unwrap();
    assert_eq!(
        migrated,
        "[Preferences]\r\nlast_game=nte\r\n[Paths]\r\n; 保留\r\nother=X:/Other\r\n"
    );
    let next = update_config(
        &nte,
        AppConfigPatch {
            last_asset_export_directory: Some("G:\\New\\Export\\".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(next.last_asset_export_directory, r"G:\New\Export");
    assert_eq!(fs::read_to_string(&global).unwrap(), migrated);
    let sp_rules = game_by_id(&games, "sp");
    assert_eq!(
        AppConfigData::load(&global, std::slice::from_ref(sp_rules)).unwrap(),
        sp
    );
    assert_eq!(AppConfigData::load(&global, &games[..1]).unwrap(), next);
    fs::write(&global, original).unwrap();
    assert_eq!(AppConfigData::load(&global, &games[..1]).unwrap(), next);
    for patch in [
        AppConfigPatch {
            workbench_exports: Some("relative".into()),
            ..Default::default()
        },
        AppConfigPatch {
            last_asset_export_directory: Some("../relative".into()),
            ..Default::default()
        },
    ] {
        assert!(update_config(&next, patch).is_err());
    }
    let cleared = update_config(
        &next,
        AppConfigPatch {
            last_asset_export_directory: Some(String::new()),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(
        cleared
            .reload()
            .unwrap()
            .last_asset_export_directory
            .is_empty()
    );
    assert_eq!(sp.reload().unwrap(), sp);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn raw_game_edits_validate_rules_and_only_write_the_selected_game() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../.tmp")
        .join(format!("game-editor-{}", std::process::id()));
    let games = GameRules::discover(&root).unwrap();
    let sp = game_by_id(&games, "sp");
    let config = AppConfigData::load(&root.join("config.ini"), std::slice::from_ref(sp)).unwrap();
    let global = config.read_config_file().unwrap();
    let other = games[0].config_path().unwrap();
    let unchanged = fs::read(other).unwrap();
    let path = config.game.config_path().unwrap();
    assert_eq!(path, root.join("games/sp/game.ini"));
    let original = fs::read_to_string(path).unwrap();
    let save = |text: &str| save_game_config_file(&config, &original, text, |theme| theme == "SP");
    let edited = "\u{feff}[Game]\nversion=1\nname=白银之城\ntheme=SP\n; 注释\n[Paths]\nmods=D:/Mods\n[Categories]\nnames=甲,乙\n[Custom]\nkeep=1\n";
    for invalid in [
        edited.replace("version=1", "version=2"),
        edited.replace("theme=SP", "theme=unknown"),
        edited.replace("D:/Mods", "../Mods"),
        edited.replace("keep=1", "无效行"),
    ] {
        assert!(save(&invalid).is_err());
        assert_eq!(fs::read_to_string(path).unwrap(), original);
    }
    let saved = save(edited).unwrap();
    assert_eq!(saved.mods_directory, r"D:\Mods");
    assert_eq!(saved.categories, ["甲", "乙"]);
    assert_eq!(saved.reload().unwrap(), saved);
    assert!(save(&original).unwrap_err().is::<ConfigFileConflict>());
    assert_eq!(
        fs::read_to_string(path).unwrap(),
        edited.replace('\n', "\r\n")
    );
    assert_eq!(config.read_config_file().unwrap(), global);
    assert_eq!(fs::read(other).unwrap(), unchanged);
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
    assert_eq!(games.len(), GameRules::builtins().len());
    fs::remove_dir_all(root).unwrap();
}
