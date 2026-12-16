//! 工作台总控视图（严格对齐原版 `Workbench.tsx`：左侧墨黑 3 项侧栏＋240ms 高亮滑块＋右侧 28px 通栏标题与 360ms 内容入场）。

use std::time::{Duration, Instant};

use gpui_kit::component::StyledExt as _;
use gpui_kit::{Context, IntoElement, ParentElement as _, Styled as _, Window, div, px};
use modstudio_core::config::{AppConfigPatch, LayoutChange};
use modstudio_core::logger::AppLogger;

use crate::motion::{
    MOTION_SLOW, MotionCurve, OneShotTransition, clamp_opacity, content_in_offset_y,
};
use crate::views::sidebar::{SidebarMotionState, render_sidebar};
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
use modstudio_ui_kit::navigation::{NavigationIcon, NavigationItem};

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
    sidebar_motion: SidebarMotionState,
    content_enter: OneShotTransition,
}

impl WorkbenchState {
    pub fn new(window: &mut Window, cx: &mut Context<ModStudioApp>) -> Self {
        Self {
            tab: WorkbenchSubTab::Assets,
            assets: AssetBrowserState::new(window, cx),
            projects: ProjectsViewState::default(),
            spine: SpineEditorState::new(window, cx),
            sidebar_motion: SidebarMotionState::new(),
            content_enter: OneShotTransition::start(
                Instant::now(),
                MOTION_SLOW,
                MotionCurve::MotionOut,
            ),
        }
    }

    pub fn trigger_entry_motion(&mut self, now: Instant, reduced_motion: bool) {
        self.content_enter = if reduced_motion {
            OneShotTransition::settled()
        } else {
            OneShotTransition::start(now, MOTION_SLOW, MotionCurve::MotionOut)
        };
    }

    pub fn has_pending_motion(&self, now: Instant, reduced_motion: bool) -> bool {
        self.sidebar_motion.is_active(now, reduced_motion)
            || (self.tab == WorkbenchSubTab::Assets
                && self.assets.has_pending_motion(now, reduced_motion))
    }

    pub fn advance_motion(&mut self, now: Instant, reduced_motion: bool) -> bool {
        let a = self.sidebar_motion.advance(now, reduced_motion);
        let b = self.content_enter.advance(now, reduced_motion);
        let c =
            self.tab == WorkbenchSubTab::Assets && self.assets.advance_motion(now, reduced_motion);
        a || b || c
    }

    /// 供主壳判断当前是否应显示底层离线 3D `model-viewer` WebView2。
    pub fn should_show_model_webview(&self) -> bool {
        self.tab == WorkbenchSubTab::Assets && self.assets.is_showing_3d_model()
    }
}

impl ModStudioApp {
    pub(crate) fn save_split_layout(
        &mut self,
        change: LayoutChange,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        AppLogger::global().info("正在保存工作台分栏布局。");
        self.apply_config_patch(
            AppConfigPatch {
                split_layout: Some(change),
                ..Default::default()
            },
            window,
            cx,
        );
    }
}

pub fn render_workbench_page(
    app: &mut ModStudioApp,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<> {
    let active = app.workbench.tab;
    let now = app.frame_now;
    let reduced = app.reduced_motion;
    let sidebar_enter = app.page_enter_progress();
    let content_p = app
        .workbench
        .content_enter
        .sample(now, Duration::ZERO, reduced)
        .0;
    let content_alpha = clamp_opacity(content_p);
    let content_offset_y = if reduced {
        0.0
    } else {
        content_in_offset_y(content_p)
    };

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

    let sidebar_items: Vec<NavigationItem> = defs
        .into_iter()
        .map(|(id, label, icon_path, target)| {
            let on_select = cx.listener(move |this, _, window, cx| {
                if this.workbench.tab != target {
                    this.workbench.tab = target;
                    this.workbench
                        .trigger_entry_motion(Instant::now(), this.reduced_motion);
                    this.ensure_active_webview(window, cx);
                    this.sync_webview_airspace(cx);
                    cx.notify();
                }
            });
            NavigationItem::new(id, label)
                .icon(NavigationIcon::Svg(icon_path))
                .selected(active == target)
                .on_select(on_select)
        })
        .collect();

    let sidebar = render_sidebar(
        "workbench-sidebar-scroll",
        sidebar_items,
        Vec::new(),
        None,
        sidebar_enter,
        reduced,
        now,
        &mut app.workbench.sidebar_motion,
        cx,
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
                    .relative()
                    .top(px(content_offset_y))
                    .opacity(content_alpha)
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
                    .relative()
                    .top(px(content_offset_y))
                    .opacity(content_alpha)
                    .flex_1()
                    .min_h_0()
                    .size_full()
                    .px(px(28.0))
                    .py(px(24.0))
                    .child(content),
            ),
    )
}
