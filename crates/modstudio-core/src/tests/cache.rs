use super::*;
use std::time::{SystemTime, UNIX_EPOCH};

fn unique_temp_root(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!(
        "modstudio-cache-test-{tag}-{}-{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).expect("create temp test dir");
    dir
}

#[test]
fn validates_translation_cache_file_names() {
    let hex64 = "0123456789abcdef".repeat(4);
    assert!(is_translation_cache_file_name(&format!("{hex64}.json")));
    assert!(is_translation_cache_file_name(&format!(
        "{hex64}.json.12345678-1234-5678-9abc-def012345678.tmp"
    )));
    assert!(!is_translation_cache_file_name(&format!(
        "{}.json",
        hex64.to_ascii_uppercase()
    )));
    assert!(!is_translation_cache_file_name("short.json"));
    assert!(!is_translation_cache_file_name("notes.txt"));
    assert!(!is_translation_cache_file_name(&format!(
        "{hex64}.json.bad.tmp"
    )));
}

#[test]
fn measures_and_clears_selected_kinds_only() {
    let root = unique_temp_root("selective");
    let cache_root = root.join("cache");
    let data_root = root.join("data");
    fs::create_dir_all(cache_root.join("gamebanana-translations")).unwrap();
    fs::create_dir_all(cache_root.join("gamebanana-images")).unwrap();
    fs::create_dir_all(cache_root.join("assets")).unwrap();
    fs::create_dir_all(data_root.join("webview2")).unwrap();

    let runtime_file = data_root.join("gamebanana-download-marks.json");
    fs::write(&runtime_file, b"{\"1\":\"2\"}").unwrap();

    let hex64 = "a".repeat(64);
    let trans_file = cache_root
        .join("gamebanana-translations")
        .join(format!("{hex64}.json"));
    let unrelated_trans = cache_root
        .join("gamebanana-translations")
        .join("keep-me.txt");
    fs::write(&trans_file, vec![b't'; 128]).unwrap();
    fs::write(&unrelated_trans, vec![b'x'; 64]).unwrap();

    let img_file = cache_root.join("gamebanana-images").join("preview.jpg");
    fs::write(&img_file, vec![b'i'; 256]).unwrap();

    let snapshot_file = cache_root.join("assets").join("keep.snapshot.json");
    let webview_file = data_root.join("webview2").join("Cookies");
    fs::write(&snapshot_file, vec![b's'; 512]).unwrap();
    fs::write(&webview_file, vec![b'w'; 512]).unwrap();

    let sizes = measure_cache_sizes_in(&cache_root, &data_root).unwrap();
    assert_eq!(sizes.runtime_bytes, 9);
    assert_eq!(sizes.translation_bytes, 128);
    assert_eq!(sizes.image_bytes, 256);

    let report = clear_cache_in(
        &[CacheKind::Image, CacheKind::Image],
        &cache_root,
        &data_root,
    )
    .unwrap();
    assert_eq!(report.cleared, vec![CacheKind::Image]);
    assert!(report.failures.is_empty());
    assert!(!img_file.exists());
    assert!(runtime_file.exists());
    assert!(trans_file.exists());

    let report = clear_cache_in(
        &[CacheKind::Runtime, CacheKind::Translation],
        &cache_root,
        &data_root,
    )
    .unwrap();
    assert_eq!(
        report.cleared,
        vec![CacheKind::Runtime, CacheKind::Translation]
    );
    assert!(report.failures.is_empty());
    assert!(!runtime_file.exists());
    assert!(!trans_file.exists());
    assert!(unrelated_trans.exists());
    assert!(snapshot_file.exists());
    assert!(webview_file.exists());

    let after = measure_cache_sizes_in(&cache_root, &data_root).unwrap();
    assert_eq!(after, CacheSizes::default());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn rejects_empty_selection_and_continues_on_partial_failure() {
    let root = unique_temp_root("partial");
    let cache_root = root.join("cache");
    let data_root = root.join("data");
    fs::create_dir_all(&cache_root).unwrap();
    fs::create_dir_all(&data_root).unwrap();

    assert!(clear_cache_in(&[], &cache_root, &data_root).is_err());

    // 让翻译缓存路径成为普通文件以模拟异常目录状态，同时图片缓存正常可清理。
    fs::write(cache_root.join("gamebanana-translations"), b"not-a-dir").unwrap();
    fs::create_dir_all(cache_root.join("gamebanana-images")).unwrap();
    let img_file = cache_root.join("gamebanana-images").join("a.png");
    fs::write(&img_file, b"png").unwrap();

    assert!(measure_cache_sizes_in(&cache_root, &data_root).is_err());

    let report = clear_cache_in(
        &[CacheKind::Translation, CacheKind::Image],
        &cache_root,
        &data_root,
    )
    .unwrap();
    assert_eq!(report.cleared, vec![CacheKind::Image]);
    assert_eq!(report.failures.len(), 1);
    assert!(report.failures[0].starts_with("翻译缓存："));
    assert!(!img_file.exists());

    let _ = fs::remove_dir_all(&root);
}
