use super::*;

#[test]
fn validates_asset_relative_paths_strictly() {
    assert!(validate_asset_rel_path("Characters/Hero/SK_Hero.uasset").is_ok());
    assert!(validate_asset_rel_path("Maps/Test.umap").is_ok());
    assert!(validate_asset_rel_path("../escape.uasset").is_err());
    assert!(validate_asset_rel_path("bad space.uasset").is_err());
    assert!(validate_asset_rel_path("readme.txt").is_err());
}

#[test]
fn creates_and_reopens_project_manifest() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("MyModProject");
    let created = create_project(&dir, Arc::default()).unwrap();
    assert!(dir.join(PROJECT_MANIFEST_NAME).is_file());
    assert!(dir.join("Files").is_dir());

    let reopened = open_project(&dir, Arc::default()).unwrap();
    assert_eq!(reopened.directory, created.directory);
    assert!(reopened.assets.is_empty());
}
#[test]
fn importing_files_preserves_existing_data_and_rolls_back_publish_conflicts() {
    let tmp = tempfile::tempdir().unwrap();
    let mut project = create_project(&tmp.path().join("Project"), Arc::default()).unwrap();
    let src = tmp.path().join("a.txt");
    fs::write(&src, "原文").unwrap();
    let next = tmp.path().join("b.txt");
    fs::write(&next, "新增").unwrap();
    import_project_files(&mut project, std::slice::from_ref(&src)).unwrap();
    fs::write(&src, "替换").unwrap();
    for bad in [src.clone(), next.clone(), tmp.path().join("missing.txt")] {
        assert!(import_project_files(&mut project, &[next.clone(), bad]).is_err());
        assert_eq!(project.files, ["a.txt"]);
        let folder = project.directory.join("Files");
        assert_eq!(fs::read_to_string(folder.join("a.txt")).unwrap(), "原文");
        assert_eq!(fs::read_dir(folder).unwrap().count(), 1);
    }
    import_project_files(&mut project, &[next]).unwrap();
    assert_eq!(
        open_project(&project.directory, Arc::default())
            .unwrap()
            .files,
        ["a.txt", "b.txt"]
    );
}

#[test]
fn sharing_violation_retries_are_bounded() {
    let mut attempts = 0;
    let file = retry_workbench_io(|| {
        attempts += 1;
        if attempts > 1 {
            Ok("已读取")
        } else {
            Err(std::io::Error::from_raw_os_error(32))
        }
    })
    .unwrap();
    assert_eq!(file, "已读取");
    assert_eq!(attempts, 2);
    let err =
        retry_workbench_io(|| Err::<(), _>(std::io::Error::from_raw_os_error(33))).unwrap_err();
    assert_eq!(err.raw_os_error(), Some(33));
}
#[test]
fn failed_binding_restores_manifest_without_reformatting_it() {
    use std::os::windows::fs::OpenOptionsExt as _;
    let temp = tempfile::tempdir().unwrap();
    let mut project = create_project(&temp.path().join("Mod"), Arc::default()).unwrap();
    let manifest = project.directory.join(PROJECT_MANIFEST_NAME);
    let original = r#"{"version":1,"assets":[]}"#;
    fs::write(&manifest, original).unwrap();
    let locked = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(binding_path(&project.directory, &project.game))
        .unwrap();
    project.assets.push("Game/Test.uasset".into());
    assert!(save_project(&project).is_err());
    assert_eq!(fs::read_to_string(&manifest).unwrap(), original);
    drop(locked);
    save_project(&project).unwrap();
    assert_eq!(
        open_project(&project.directory, Arc::default())
            .unwrap()
            .assets,
        project.assets
    );
}
