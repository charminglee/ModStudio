//! 工作台总控视图（严格对齐原版 `Workbench.tsx`：左侧墨黑 3 项侧栏 ＋ 右侧 28px 通栏标题与工具栏）。

use gpui_kit::component::StyledExt as _;
use gpui_kit::{Context, IntoElement, ParentElement as _, Styled as _, Window, div, px};

use crate::views::sidebar::{SidebarEntry, SidebarIcon, render_sidebar};
use crate::views::workbench_assets::{
    AssetBrowserState, render_assets_toolbar, render_assets_view,
};
use crate::views::workbench_projects::{
    ProjectsViewState, render_projects_toolbar, render_projects_view,
};
use crate::views::workbench_spine::{
    SpineEditorState, render_spine_editor_view, render_spine_toolbar,
};
use crate::{ModStudioApp, theme};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkbenchSubTab {
    Assets,
    Spine,
    Projects,
}

impl WorkbenchSubTab {
    fn title(self) -> &'static str {
        match self {
            Self::Assets => "原生资源",
            Self::Spine => "Spine 编辑器",
            Self::Projects => "模组项目",
        }
    }
}

pub struct WorkbenchState {
    pub tab: WorkbenchSubTab,
    pub assets: AssetBrowserState,
    pub projects: ProjectsViewState,
    pub spine: SpineEditorState,
}

impl WorkbenchState {
    pub fn new(window: &mut Window, cx: &mut Context<ModStudioApp>) -> Self {
        Self {
            tab: WorkbenchSubTab::Assets,
            assets: AssetBrowserState::new(window, cx),
            projects: ProjectsViewState::default(),
            spine: SpineEditorState::new(window, cx),
        }
    }

    /// 供主壳判断当前是否应显示底层离线 3D `model-viewer` WebView2。
    pub fn should_show_model_webview(&self) -> bool {
        self.tab == WorkbenchSubTab::Assets && self.assets.is_showing_3d_model()
    }
}

pub fn render_workbench_page(
    app: &mut ModStudioApp,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<> {
    let active = app.workbench.tab;

    // 顺序与图标 1:1 复刻原版 workbench.tsx：原生资源 → Spine 编辑器 → 模组项目
    let defs = [
        (
            "wb-nav-assets",
            "原生资源",
            "icons/package-open.svg",
            WorkbenchSubTab::Assets,
        ),
        (
            "wb-nav-spine",
            "Spine 编辑器",
            "icons/layers.svg",
            WorkbenchSubTab::Spine,
        ),
        (
            "wb-nav-projects",
            "模组项目",
            "icons/folder-open.svg",
            WorkbenchSubTab::Projects,
        ),
    ];

    let sidebar_items: Vec<SidebarEntry> = defs
        .into_iter()
        .map(|(id, label, icon_path, target)| SidebarEntry {
            id: id.into(),
            label: label.into(),
            icon: SidebarIcon::Svg(icon_path),
            count: None,
            active: active == target,
            palette: None,
            wave: None,
            on_click: Box::new(cx.listener(move |this, _, window, cx| {
                this.workbench.tab = target;
                this.ensure_active_webview(window, cx);
                this.sync_webview_airspace(cx);
                cx.notify();
            })),
        })
        .collect();

    let sidebar = render_sidebar(
        "workbench-sidebar-scroll",
        sidebar_items,
        Vec::new(),
        None,
        0.0,
    );

    let heading_toolbar = match active {
        WorkbenchSubTab::Assets => render_assets_toolbar(app, cx).into_any_element(),
        WorkbenchSubTab::Spine => render_spine_toolbar(app, cx).into_any_element(),
        WorkbenchSubTab::Projects => render_projects_toolbar(app, cx).into_any_element(),
    };

    let content = match active {
        WorkbenchSubTab::Assets => render_assets_view(app, cx).into_any_element(),
        WorkbenchSubTab::Spine => render_spine_editor_view(app, cx).into_any_element(),
        WorkbenchSubTab::Projects => render_projects_view(app, cx).into_any_element(),
    };

    div().flex().size_full().min_h_0().child(sidebar).child(
        div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .bg(theme::surface_paper())
            .child(
                div()
                    .flex_shrink_0()
                    .px(px(28.0))
                    .pt(px(25.0))
                    .pb(px(20.0))
                    .border_b_1()
                    .border_color(theme::rule())
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(18.0))
                    .child(
                        div()
                            .text_size(px(28.0))
                            .font_black()
                            .text_color(theme::ink())
                            .flex_shrink_0()
                            .child(active.title()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .justify_end()
                            .child(heading_toolbar),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .size_full()
                    .px(px(28.0))
                    .py(px(24.0))
                    .child(content),
            ),
    )
}
