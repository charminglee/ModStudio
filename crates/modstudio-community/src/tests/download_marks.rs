use super::*;

#[test]
fn concurrent_completions_keep_all_marks_and_preserve_unreadable_data() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let ready = std::sync::Barrier::new(8);
    thread::scope(|scope| {
        for id in 1..=8 {
            let ready = &ready;
            scope.spawn(move || {
                ready.wait();
                record_download_mark_in(root, id, &format!("file-{id}")).unwrap();
            });
        }
    });
    let marks = load_download_marks_in(root).unwrap();
    for id in 1..=8 {
        assert_eq!(marks[&id], format!("file-{id}"));
    }
    let path = marks_path(root);
    fs::write(&path, "{").unwrap();
    assert!(record_download_mark_in(root, 9, "file-9").is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "{");
}

#[test]
fn roundtrips_and_filters_invalid_download_marks() {
    let dir = tempfile::tempdir().expect("create temp dir");
    assert!(load_download_marks_in(dir.path()).unwrap().is_empty());

    let marks = record_download_mark_in(dir.path(), 654321, "file-99").expect("record mark");
    assert_eq!(marks.get(&654321).map(String::as_str), Some("file-99"));

    let loaded = load_download_marks_in(dir.path()).unwrap();
    assert_eq!(loaded, marks);

    fs::write(
        marks_path(dir.path()),
        r#"{"123":"f1","0":"bad","012":"leading-zero","abc":"bad","456":"","789":12}"#,
    )
    .expect("write raw json");
    let filtered = load_download_marks_in(dir.path()).unwrap();
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered.get(&123).map(String::as_str), Some("f1"));
}
