use super::*;

#[test]
fn concurrent_views_keep_the_latest_revision_per_mod_and_game() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("nte");
    assert!(load_view_marks(&root).unwrap().is_empty());
    thread::scope(|scope| {
        let root = &root;
        for (id, revision) in [(1, 10), (2, 0), (1, 20), (3, 30)] {
            scope.spawn(move || record_view(root, id, revision).unwrap());
        }
    });
    record_view(&root, 1, 10).unwrap();
    assert_eq!(
        load_view_marks(&root).unwrap(),
        HashMap::from([(1, 20), (2, 0), (3, 30)])
    );
    assert!(load_view_marks(&dir.path().join("sp")).unwrap().is_empty());
}

#[test]
fn unreadable_history_is_preserved() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(FILE_NAME);
    fs::write(&path, "{").unwrap();
    assert!(record_view(dir.path(), 1, 10).is_err());
    assert_eq!(fs::read_to_string(path).unwrap(), "{");
}
