use std::fs;
use std::path::PathBuf;

use modstudio_core::config::{AppConfigData, AppConfigPatch, GameRules, update_config};
use modstudio_mods::repository::updates::set_association;
use modstudio_mods::repository::{RepoPaths, import_folder};
use modstudio_mods::scanner::scan_mod_library;

use super::*;

#[tokio::test]

async fn batch_skips_legacy_and_modified_mods_before_downloading() {

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap()
        .join(".tmp")
        .join(format!("batch-md5-{}", Uuid::new_v4()));

    let games = GameRules::discover(&root).unwrap();

    let config = AppConfigData::load(&root.join("config.ini"), &games).unwrap();

    let config = update_config(
        &config,
        AppConfigPatch {
            backups_directory: Some(root.join("备份").display().to_string()),
            mods_directory: Some(root.join("安装").display().to_string()),
            ..Default::default()
        },
    )
    .unwrap();

    let paths = RepoPaths::from_config(&config);

    let source = root.join("测试");

    fs::create_dir_all(&source).unwrap();

    fs::write(source.join("M.pak"), "old").unwrap();

    assert!(import_folder(&paths, &source, None).success);

    fs::create_dir_all(paths.backups_dir.join("旧模组")).unwrap();

    let profile = GameBananaMod {
        id: 1,
        ..Default::default()
    };

    let file = GameBananaFile {
        id: "1".into(),
        name: "M.zip".into(),
        ..Default::default()
    };

    let scan = || scan_mod_library(&paths.backups_dir, &paths.mods_dir).unwrap();

    for item in scan() {

        set_association(&paths, &item, Some(file.release(profile.id))).unwrap();
    }

    let items = scan();

    assert_eq!(items.len(), 2);

    fs::write(paths.backups_dir.join("测试/M.pak"), "mod").unwrap();

    for item in items {

        let name = item.name.clone();

        let id = Uuid::new_v4().to_string();

        let (progress, state) = watch::channel(CommunityDownloadTask {
            id: id.clone(),
            source: DownloadSource::GameBanana,
            mod_name: name.clone(),
            file_name: file.name.clone(),
            downloaded_bytes: 0,
            total_bytes: None,
            status: DownloadTaskStatus::Queued,
            message: String::new(),
        });

        let (status, message) = DownloadFile::gamebanana(&profile, &file)
            .download_and_import(
                config.clone(),
                id,
                name.clone(),
                DownloadAction::Update(item.into(), None),
                progress,
            )
            .await
            .unwrap();

        assert_eq!(status, DownloadTaskStatus::Skipped);

        assert_eq!(state.borrow().status, DownloadTaskStatus::Queued);

        assert!(message.contains(
            if name == "旧模组" {

                "缺少导入时"
            } else {

                "已修改"
            }
        ));
    }

    fs::remove_dir_all(root).unwrap();
}
