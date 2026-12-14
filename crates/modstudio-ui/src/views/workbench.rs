//! 工作台总控视图：聚合原生游戏资源浏览器、UE 5.6 模组项目与 Spine 2D 编辑器三大子工作区。

use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::{Context, IntoElement, ParentElement as _, Styled as _, Window, div};

use crate::views::workbench_assets::{AssetBrowserState, render_assets_view};
use crate::views::workbench_projects::{ProjectsViewState, render_projects_view};
use crate::views::workbench_spine::{SpineEditorState, render_spine_editor_view};
use crate::{ModStudioApp, theme};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkbenchSubTab {
    Assets,
    Projects,
    Spine,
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

    let tab_btn = |id: &'static str,
                   label: &'static str,
                   target: WorkbenchSubTab,
                   cx: &mut Context<ModStudioApp>| {
        let b = Button::new(id).xsmall().label(label);
        let b = if active == target {
            b.primary()
        } else {
            b.secondary()
        };
        b.on_click(cx.listener(move |this, _, window, cx| {
            this.workbench.tab = target;
            this.ensure_active_webview(window, cx);
            this.sync_webview_airspace(cx);
            cx.notify();
        }))
    };

    let b_assets = tab_btn(
        "wb-sub-assets",
        "原生资源浏览器",
        WorkbenchSubTab::Assets,
        cx,
    );
    let b_proj = tab_btn(
        "wb-sub-projects",
        "模组项目（UE 5.6）",
        WorkbenchSubTab::Projects,
        cx,
    );
    let b_spine = tab_btn(
        "wb-sub-spine",
        "Spine 2D 编辑器",
        WorkbenchSubTab::Spine,
        cx,
    );

    let body = match active {
        WorkbenchSubTab::Assets => render_assets_view(app, cx).into_any_element(),
        WorkbenchSubTab::Projects => render_projects_view(app, cx).into_any_element(),
        WorkbenchSubTab::Spine => render_spine_editor_view(app, cx).into_any_element(),
    };

    div()
        .flex()
        .flex_col()
        .size_full()
        .bg(theme::surface_paper())
        .child(
            div()
                .px_4()
                .py_2()
                .bg(theme::surface_cream())
                .border_b_1()
                .border_color(theme::rule())
                .flex()
                .items_center()
                .gap_2()
                .child(b_assets)
                .child(b_proj)
                .child(b_spine),
        )
        .child(div().flex_1().min_h_0().size_full().child(body))
}
