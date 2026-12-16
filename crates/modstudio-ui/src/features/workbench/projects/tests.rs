use super::*;
use crate::features::workbench::WorkbenchSubTab;
use gpui::{ScrollStrategy, TestAppContext, size};

#[gpui::test]
fn project_lists_virtualize_and_keep_their_own_position_while_building(cx: &mut TestAppContext) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    cx.update(|cx| {
        gpui::init(cx);
        Session::start(runtime.handle().clone(), cx);
    });
    let (view, cx) =
        cx.add_window_view(|w, cx| WorkbenchPage::new(WorkbenchSubTab::Projects, w, cx));
    cx.simulate_resize(size(px(940.), px(660.)));
    let data = Arc::new(WorkbenchProject {
        directory: PathBuf::from("模拟工程"),
        assets: (0..3000)
            .map(|i| format!("Content/Example-{i}.uasset"))
            .collect(),
        files: (0..1500).map(|i| format!("素材-{i}.txt")).collect(),
        ..Default::default()
    });
    cx.update(|_, cx| {
        view.update(cx, |page, cx| {
            page.show(cx);
            page.projects.project = Some(data.clone());
        })
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("wb-rem-asset-0").is_some());
    assert!(cx.debug_bounds("wb-trash-file-0").is_some());
    assert!(cx.debug_bounds("wb-rem-asset-2999").is_none());
    cx.update(|_, cx| {
        view.update(cx, |page, cx| {
            page.projects
                .asset_scroll
                .scroll_to_item_strict(2999, ScrollStrategy::Bottom);
            page.projects.activity = Some(Activity::Building);
            page.projects.notice = Some("正在构建".into());
            page.run_project_action(
                ProjectAction::Remove(ProjectList::Files, "素材-0.txt".into()),
                cx,
            );
            assert!(matches!(page.projects.activity, Some(Activity::Building)));
            page.hide();
            page.show(cx);
        })
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("wb-rem-asset-2999").is_some());
    assert!(cx.debug_bounds("wb-trash-file-0").is_some());
    cx.update(|_, cx| {
        let project = view.read(cx).projects.project.as_ref().unwrap();
        assert!(Arc::ptr_eq(project, &data));
    });
}

#[test]
fn failed_project_edits_preserve_the_active_project() {
    let original = Arc::new(WorkbenchProject {
        assets: vec!["A.uasset".to_string()],
        ..Default::default()
    });
    let result = ProjectAction::Add(ProjectList::Assets, vec!["a.uasset".into()]).run(
        Some(original.clone()),
        Arc::default(),
        |_| {},
    );
    assert!(result.unwrap_err().to_string().contains("先绑定虚幻工程"));
    assert_eq!(original.assets, ["A.uasset"]);
}
