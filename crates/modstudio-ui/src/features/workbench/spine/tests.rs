use super::*;
use gpui::{ScrollStrategy, TestAppContext, size};

#[gpui::test]
fn hidden_or_busy_editor_only_queues_the_latest_pose(cx: &mut TestAppContext) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    cx.update(|cx| {
        gpui::init(cx);
        Session::start(runtime.handle().clone(), cx);
    });
    let (view, cx) = cx.add_window_view(|w, cx| WorkbenchPage::new(WorkbenchSubTab::Spine, w, cx));
    cx.simulate_resize(size(px(940.), px(660.)));
    let json = SpineDocument::parse(vec![SpineFile {
        name: "pose.JSON".into(),
        bytes: br#"{"bones":[{"name":"root","length":80}]}"#.to_vec(),
    }])
    .unwrap();
    let source = json.json.clone().unwrap();
    cx.update(|_, cx| {
        view.update(cx, |page, cx| {
            page.spine.finish_job(Ok(SpineUpdate::Loaded(json)));
            page.resume_spine(cx);
            assert!(page.spine.render_pending);
            assert!(!page.spine.rendering);
            page.select_tab(WorkbenchSubTab::Projects, cx);
            page.show(cx);
            page.request_spine_frame(cx);
            assert!(!page.spine.rendering);
            page.spine.adapter_name = "NVIDIA GeForce 显卡型号".repeat(20);
            page.spine.rendering = true;
            page.select_tab(WorkbenchSubTab::Spine, cx);
            page.spine.zoom = 1.5;
            page.request_spine_frame(cx);
            page.spine.zoom = 2.;
            page.request_spine_frame(cx);
            assert!(page.spine.render_pending);
            page.spine.rendering = false;
            page.spine.render_pending = false;
            let bones = solve_spine_json_pose(&source, 0.);
            page.spine.solved_bones = vec![bones[0].clone(); 5000].into();
            page.spine.finish_job(
                SpineDocument::parse(vec![SpineFile {
                    name: "bad.json".into(),
                    bytes: b"{}".to_vec(),
                }])
                .map(SpineUpdate::Loaded),
            );
            assert!(page.spine.notice.as_ref().unwrap().contains("没有骨骼"));
            assert!(Arc::ptr_eq(
                page.spine.document.as_ref().unwrap().json.as_ref().unwrap(),
                &source
            ));
            assert_eq!(page.spine.zoom, 2.);
            cx.notify();
        })
    });
    cx.run_until_parked();
    let pane = cx.debug_bounds("workbench-spine").unwrap();
    let zoom = cx.debug_bounds("wb-spine-zin").unwrap();
    assert!(zoom.right() < pane.right(), "{zoom:?}，{pane:?}");
    assert!(cx.debug_bounds("wb-spine-bone-0").is_some());
    assert!(cx.debug_bounds("wb-spine-bone-4999").is_none());
    cx.update(|_, cx| {
        view.update(cx, |page, cx| {
            page.spine
                .scroll
                .scroll_to_item_strict(4999, ScrollStrategy::Bottom);
            page.hide();
            page.show(cx);
            assert!(!page.spine.rendering);
        })
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("wb-spine-bone-4999").is_some());
    assert!(cx.debug_bounds("wb-spine-bone-0").is_none());
    cx.update(|_, cx| {
        view.update(cx, |page, cx| {
            let binary = SpineDocument::parse(vec![SpineFile {
                name: "only.skel".into(),
                bytes: vec![0, 1, 2],
            }])
            .unwrap();
            assert!(binary.json.is_none());
            page.spine.finish_job(Ok(SpineUpdate::Loaded(binary)));
            page.resume_spine(cx);
            assert!(page.spine.solved_bones.is_empty());
            assert!(page.spine.frame.is_none());
            assert!(page.spine.renderer.is_none());
            assert!(!page.spine.rendering);
            assert!(!page.spine.render_pending);
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("spine-bones-pane").is_none());
}
