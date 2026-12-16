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
