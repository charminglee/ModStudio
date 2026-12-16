use super::*;
use gpui::TestAppContext;

#[gpui::test]
fn scan_reconciles_batch_items_and_discards_stale_popups(cx: &mut TestAppContext) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    cx.update(|cx| {
        gpui::init(cx);
        Session::start(runtime.handle().clone(), cx);
    });
    let config = AppConfigData::default();
    let (page, cx) = cx.add_window_view(|w, c| LibraryPage::new(&config, w, c));
    cx.update(|_, cx| {
        page.update(cx, |page, _| {
            let scan = |names: &[&str]| {
                Ok(LibraryScan {
                    items: names
                        .iter()
                        .map(|name| ModInfo {
                            name: (*name).into(),
                            source_path: String::new(),
                            files: vec![],
                            size_bytes: 0,
                            imported_at: String::new(),
                            installed: false,
                            installation: None,
                            invalid: false,
                            sub_mods: None,
                        })
                        .collect(),
                    warnings: Vec::new(),
                })
            };
            page.apply_scan(&config, scan(&["保留", "过期"]));
            page.selected_batch.extend(["保留".into(), "过期".into()]);
            page.sync_batch_presence(Instant::now(), true);
            page.open_context_menu("过期".into(), 0., 0., Instant::now(), true);
            page.apply_scan(&config, scan(&["保留"]));
            assert!(!page.is_context_menu_open());
            assert_eq!(page.batch_bar_presence.value().unwrap().as_ref(), ["保留"]);
            page.toggle_batch_invalid_menu(Instant::now(), true);
            page.open_detail("保留".into(), Instant::now(), true);
            page.toggle_detail_more(Instant::now(), true);
            page.apply_scan(&config, Err(anyhow::anyhow!("模拟目录不可读")));
            assert!(page.backups_unavailable);
            assert!(page.selected_batch.is_empty());
            assert!(page.batch_bar_presence.value().is_none());
            assert!(!page.is_batch_invalid_menu_open());
            assert!(!page.is_detail_open());
            assert!(!page.is_detail_more_open());
        })
    });
}
