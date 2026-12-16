use super::*;
use crate::features::workbench::WorkbenchSubTab;
use gpui::{Modifiers, TestAppContext, VisualTestContext, size};

fn entry(archive: &str, path: &str) -> AssetEntry {
    AssetEntry {
        archive: archive.into(),
        path: path.into(),
        size: 2048,
        encrypted: false,
        order: 0,
        asset_class: Some("Texture2D".into()),
    }
}

fn open(
    cx: &mut TestAppContext,
) -> (
    tokio::runtime::Runtime,
    Entity<WorkbenchPage>,
    &mut VisualTestContext,
) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    cx.update(|cx| {
        gpui::init(cx);
        Session::start(runtime.handle().clone(), cx);
    });
    let (page, cx) =
        cx.add_window_view(|window, cx| WorkbenchPage::new(WorkbenchSubTab::Assets, window, cx));
    cx.simulate_resize(size(px(1280.), px(800.)));
    cx.update(|_, cx| page.update(cx, |page, cx| page.show(cx)));
    cx.run_until_parked();
    (runtime, page, cx)
}

#[gpui::test]
fn export_selection_survives_directory_changes_and_distinguishes_archives(cx: &mut TestAppContext) {
    let (_runtime, view, cx) = open(cx);
    let entries = [
        entry("a.pak", "A/T.uasset"),
        entry("b.pak", "A/T.uasset"),
        entry("a.pak", "B/T.uasset"),
    ];
    let checks = [
        "wb-chk-a.pak::A/T.uasset",
        "wb-chk-b.pak::A/T.uasset",
        "wb-chk-a.pak::B/T.uasset",
    ];
    for (idx, item) in entries.iter().enumerate() {
        cx.update(|_, cx| {
            view.update(cx, |page, cx| {
                page.assets.total_count = 3;
                page.assets.current_dir = item.path[..1].to_string();
                page.assets.directory_view.rows = vec![item.clone()];
                cx.notify();
            })
        });
        cx.run_until_parked();
        let bounds = cx.debug_bounds(checks[idx]).unwrap();
        cx.simulate_click(bounds.center(), Modifiers::default());
        cx.update(|_, cx| {
            let assets = &view.read(cx).assets;
            assert!(assets.active_entry.is_none());
            assert_eq!(assets.selected.len(), idx + 1);
            for other in &entries[..=idx] {
                assert_eq!(assets.selected.get(&entry_key(other)), Some(other));
            }
        });
    }
    assert!(cx.debug_bounds("wb-idx-export").is_some());
    let last = cx.debug_bounds(checks[2]).unwrap();
    cx.simulate_click(last.center(), Modifiers::default());
    cx.update(|_, cx| {
        view.update(cx, |page, cx| {
            assert_eq!(page.assets.selected.len(), 2);
            page.invalidate_index(cx);
            assert!(page.assets.selected.is_empty());
        })
    });
}

#[gpui::test]
fn virtual_tree_retains_position_and_only_resumes_the_latest_query(cx: &mut TestAppContext) {
    let timer = cx.background_executor.clone();
    let (_runtime, view, cx) = open(cx);
    cx.update(|_, cx| {
        view.update(cx, |page, cx| {
            let st = &mut page.assets;
            let mut index = AssetIndexCache::default();
            index.effective = (0..5000)
                .map(|i| entry("files.pak", &format!("D/file{i:04}.uasset")))
                .collect();
            st.total_count = index.effective.len();
            st.directory_view.rows = index.effective.clone();
            st.only_ht_content = false;
            st.current_dir = "D".into();
            st.index_cache = Arc::new(index);
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("wb-tree-row-0").is_some());
    assert!(cx.debug_bounds("wb-tree-row-4999").is_none());
    cx.update(|_, cx| {
        view.update(cx, |page, cx| {
            page.assets
                .tree_scroll
                .scroll_to_item_strict(4999, gpui::ScrollStrategy::Bottom);
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("wb-tree-row-4999").is_some());
    cx.update(|_, cx| {
        view.update(cx, |page, cx| {
            page.select_tab(WorkbenchSubTab::Projects, cx);
        })
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("wb-tree-row-4999").is_none());
    cx.update(|_, cx| view.update(cx, |page, cx| page.select_tab(WorkbenchSubTab::Assets, cx)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("wb-tree-row-4999").is_some());
    cx.update(|w, cx| {
        view.update(cx, |page, cx| {
            page.assets.current_dir = "empty".into();
            page.refresh_query(cx);
            page.hide();
            page.assets.current_dir = "D".into();
            page.assets
                .search_input
                .update(cx, |input, cx| input.set_value("file0987", w, cx));
            page.refresh_query(cx);
            assert!(page.assets.query_task.is_none());
        })
    });
    timer.advance_clock(Duration::from_millis(200));
    cx.update(|_, cx| {
        view.update(cx, |page, cx| {
            assert_eq!(page.assets.directory_view.rows.len(), 5000);
            page.show(cx);
        })
    });
    cx.run_until_parked();
    timer.advance_clock(Duration::from_millis(61));
    cx.run_until_parked();
    cx.update(|_, cx| {
        let state = &view.read(cx).assets;
        assert_eq!(state.directory_view.rows.len(), 1);
        assert_eq!(state.directory_view.rows[0].path, "D/file0987.uasset");
        assert!(!state.query_dirty);
    });
}

#[gpui::test]
fn late_previews_cannot_restore_a_different_model(cx: &mut TestAppContext) {
    let (_runtime, view, cx) = open(cx);
    cx.update(|_, cx| {
        view.update(cx, |page, cx| {
            let model = || RenderedAssetPreview::Model {
                name: "A".into(),
                pending: Some(vec![1, 2]),
            };
            page.assets.preview = model();
            assert_eq!(
                page.assets.take_pending_glb(),
                Some(("A".into(), vec![1, 2]))
            );
            assert!(page.assets.take_pending_glb().is_none());
            page.assets.preview = model();
            page.assets.preview_running = true;
            page.preview_entry(entry("x", "B"), AssetPreviewMode::Auto, cx);
            page.preview_entry(entry("y", "C"), AssetPreviewMode::Json, cx);
            assert!(page.assets.take_pending_glb().is_none());
            assert!(!page.should_show_model_webview());
            page.hide();
            page.finish_preview(Ok(model()), cx);
            assert_eq!(page.assets.active_entry.as_ref().unwrap().path, "C");
            assert_eq!(page.assets.preview_mode, AssetPreviewMode::Json);
            assert!(page.assets.preview_pending);
            assert!(!page.assets.preview_running);
            assert!(page.assets.take_pending_glb().is_none());
            page.invalidate_index(cx);
            page.finish_preview(Ok(model()), cx);
            assert!(page.assets.active_entry.is_none());
            assert!(page.assets.take_pending_glb().is_none());
        })
    });
}

#[gpui::test]
fn code_find_scrolls_past_the_old_limit_preserves_case_and_wraps(cx: &mut TestAppContext) {
    use gpui::Focusable as _;
    let timer = cx.background_executor.clone();
    let (_runtime, view, cx) = open(cx);
    let mut lines = vec!["    \"计数\": 123,"; 2001];
    lines[12] = "    \"示例一\": \"Target\",";
    lines[2000] = "    \"示例二\": \"target\"";
    let code = RenderedAssetPreview::try_from(AssetPreview {
        name: "示例.json".into(),
        format: AssetPreviewFormat::Json,
        bytes: lines.join("\n").into_bytes(),
    })
    .unwrap();
    cx.update(|w, cx| {
        view.update(cx, |page, cx| {
            page.assets.active_entry = Some(entry("x", "D/示例.uasset"));
            page.assets.preview = RenderedAssetPreview::Loading;
            page.finish_preview(Ok(code), cx);
            w.focus(&page.assets.code_find_input.focus_handle(cx), cx);
        })
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("wb-code-line-0").is_some());
    assert!(cx.debug_bounds("wb-code-line-2000").is_none());
    cx.simulate_input("target");
    cx.run_until_parked();
    let flush = |cx: &mut VisualTestContext| {
        timer.advance_clock(Duration::from_millis(65));
        cx.run_until_parked();
    };
    let click = |id, cx: &mut VisualTestContext| {
        let bounds = cx.debug_bounds(id).unwrap();
        cx.simulate_click(bounds.center(), Modifiers::default());
        cx.run_until_parked();
    };
    flush(cx);
    click("wb-find-next", cx);
    assert!(cx.debug_bounds("wb-code-line-2000").is_some());
    click("wb-find-next", cx);
    assert!(cx.debug_bounds("wb-code-line-12").is_some());
    click("wb-find-prev", cx);
    assert!(cx.debug_bounds("wb-code-line-2000").is_some());
    click("wb-find-case", cx);
    cx.update(|_, cx| view.update(cx, |page, cx| page.select_tab(WorkbenchSubTab::Spine, cx)));
    flush(cx);
    cx.update(|_, cx| {
        view.update(cx, |page, cx| {
            assert!(page.assets.find.pending);
            page.select_tab(WorkbenchSubTab::Assets, cx);
        })
    });
    cx.run_until_parked();
    flush(cx);
    click("wb-find-next", cx);
    assert!(cx.debug_bounds("wb-code-line-2000").is_some());
    assert!(cx.debug_bounds("wb-code-line-12").is_none());
}

#[gpui::test]
fn model_retry_keeps_the_pending_glb_until_the_host_is_ready(cx: &mut TestAppContext) {
    let (_runtime, view, cx) = open(cx);
    cx.update(|_, cx| {
        view.update(cx, |page, cx| {
            page.assets.preview = RenderedAssetPreview::Model {
                name: "模型".into(),
                pending: Some(vec![2, 3, 5]),
            };
            page.model_webview = WebViewSlot::Failed("缺少预览资源".into());
            cx.notify();
        })
    });
    cx.run_until_parked();
    let button = cx.debug_bounds("wb-retry-model").unwrap();
    cx.simulate_click(button.center(), Modifiers::default());
    cx.run_until_parked();
    cx.update(|_, cx| {
        view.update(cx, |page, _| {
            assert!(matches!(page.model_webview, WebViewSlot::Empty));
            assert_eq!(
                page.assets.take_pending_glb(),
                Some(("模型".into(), vec![2, 3, 5]))
            );
        })
    });
    assert!(cx.debug_bounds("wb-retry-model").is_none());
}
