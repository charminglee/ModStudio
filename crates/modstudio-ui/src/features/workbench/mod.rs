//! 工作台按首次访问创建，保留资源、项目和骨骼编辑会话。

mod assets;
mod projects;
mod spine;

use crate::app::{
    Session,
    sidebar::{SidebarMotionState, render_sidebar},
};
use crate::integrations::webview::WebViewSlot;
use crate::motion::{
    MOTION_SLOW, MotionCurve, OneShotTransition, clamp_opacity, content_in_offset_y,
};
use assets::{AssetBrowserState, render_assets_toolbar, render_assets_view};
use gpui::component::input::InputEvent;
use gpui::{
    Context, EventEmitter, IntoElement, ParentElement as _, Render, Styled as _, Subscription,
    Task, Window, div, px,
};
use gpui_kit::component::StyledExt as _;
use modstudio_core::config::LayoutChange;
use modstudio_ui_kit::navigation::{NavigationIcon, NavigationItem};
use modstudio_ui_kit::theme::ThemeManager;
use projects::{ProjectsViewState, render_projects_toolbar, render_projects_view};
use spine::{SpineEditorState, render_spine_editor_view, render_spine_toolbar};
use std::time::{Duration, Instant};

pub(crate) enum WorkbenchEvent {
    Layout(LayoutChange),
    ModelChanged,
}

impl EventEmitter<WorkbenchEvent> for WorkbenchPage {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WorkbenchSubTab {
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

pub(crate) struct WorkbenchPage {
    pub(crate) tab: WorkbenchSubTab,
    pub(crate) assets: AssetBrowserState,
    projects: ProjectsViewState,
    spine: SpineEditorState,
    pub(crate) model_webview: WebViewSlot,
    visible: bool,
    frame_now: Instant,
    reduced_motion: bool,
    sidebar_motion: SidebarMotionState,
    sidebar_enter: OneShotTransition,
    content_enter: OneShotTransition,
    snapshots_read: Option<Task<()>>,
    _subscriptions: [Subscription; 2],
}

impl WorkbenchPage {
    pub(crate) fn new(tab: WorkbenchSubTab, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let assets = AssetBrowserState::new(window, cx);
        let search = cx.subscribe(&assets.search_input, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.refresh_query(cx);
                cx.notify();
            }
        });
        let find = cx.subscribe(
            &assets.code_find_input,
            |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.refresh_find(cx);
                }
            },
        );
        Self {
            tab,
            assets,
            projects: ProjectsViewState::default(),
            spine: SpineEditorState::new(window, cx),
            model_webview: WebViewSlot::Empty,
            visible: false,
            frame_now: Instant::now(),
            reduced_motion: cx.reduce_motion(),
            sidebar_motion: SidebarMotionState::new(),
            sidebar_enter: OneShotTransition::settled(),
            content_enter: OneShotTransition::settled(),
            snapshots_read: None,
            _subscriptions: [search, find],
        }
    }

    pub(crate) fn show(&mut self, cx: &mut Context<Self>) {
        self.visible = true;
        self.trigger_entry_motion(Instant::now(), cx.reduce_motion());
        self.sidebar_enter = self.content_enter;
        self.resume_tab(cx);
        cx.notify();
    }

    pub(crate) fn hide(&mut self) {
        self.visible = false;
        self.pause_tab();
    }

    fn pause_tab(&mut self) {
        self.snapshots_read = None;
        self.assets.pause_reads();
    }

    fn select_tab(&mut self, tab: WorkbenchSubTab, cx: &mut Context<Self>) {
        if self.tab == tab {
            return;
        }
        self.pause_tab();
        self.tab = tab;
        self.trigger_entry_motion(Instant::now(), cx.reduce_motion());
        self.resume_tab(cx);
        cx.emit(WorkbenchEvent::ModelChanged);
        cx.notify();
    }

    fn resume_tab(&mut self, cx: &mut Context<Self>) {
        if self.tab == WorkbenchSubTab::Spine {
            self.resume_spine(cx);
            return;
        }
        if !self.visible || self.tab != WorkbenchSubTab::Assets {
            return;
        }
        self.resume_reads(cx);
        let config = Session::config(cx).clone();
        let read = cx
            .background_executor()
            .spawn(async move { modstudio_workbench::assets::list_snapshots(&config) });
        self.snapshots_read = Some(cx.spawn(async move |page, cx| {
            let snapshots = read.await;
            let _ = page.update(cx, |page, cx| {
                let assets = &mut page.assets;
                if snapshots == assets.snapshots {
                    return;
                }
                let selected = assets.snapshots.get(assets.selected_snapshot_idx);
                let next = selected
                    .and_then(|name| snapshots.iter().position(|n| n == name))
                    .unwrap_or_default();
                let changed = selected != snapshots.get(next);
                assets.selected_snapshot_idx = next;
                assets.snapshots = snapshots;
                if changed && assets.total_count > 0 {
                    page.refresh_query(cx);
                }
                cx.notify();
            });
        }));
    }

    pub(crate) fn invalidate_index(&mut self, cx: &mut Context<Self>) {
        self.snapshots_read = None;
        self.assets.invalidate_index(cx);
        self.resume_tab(cx);
        cx.notify();
    }

    fn trigger_entry_motion(&mut self, now: Instant, reduced_motion: bool) {
        self.content_enter = if reduced_motion {
            OneShotTransition::settled()
        } else {
            OneShotTransition::start(now, MOTION_SLOW, MotionCurve::MotionOut)
        };
    }

    fn has_pending_motion(&self, now: Instant, reduced_motion: bool) -> bool {
        self.sidebar_motion.is_active(now, reduced_motion)
            || (self.tab == WorkbenchSubTab::Assets
                && self.assets.has_pending_motion(now, reduced_motion))
    }

    fn advance_motion(&mut self, now: Instant, reduced_motion: bool) -> bool {
        if !self.visible {
            return false;
        }
        let a = self.sidebar_motion.advance(now, reduced_motion)
            | self.sidebar_enter.advance(now, reduced_motion);
        let b = self.content_enter.advance(now, reduced_motion);
        let c =
            self.tab == WorkbenchSubTab::Assets && self.assets.advance_motion(now, reduced_motion);
        a || b || c
    }

    /// 供主壳判断当前是否应显示底层离线 3D `model-viewer` WebView2。
    pub(crate) fn should_show_model_webview(&self) -> bool {
        self.tab == WorkbenchSubTab::Assets && self.assets.is_showing_3d_model()
    }
}

impl Render for WorkbenchPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = Instant::now();
        self.frame_now = now;
        self.reduced_motion = cx.reduce_motion();
        let active = self.advance_motion(now, self.reduced_motion);
        let body = render_workbench_page(self, cx);
        if self.visible && (active || self.has_pending_motion(now, self.reduced_motion)) {
            window.request_animation_frame();
        }
        body
    }
}

fn render_workbench_page(
    app: &mut WorkbenchPage,
    cx: &mut Context<WorkbenchPage>,
) -> impl IntoElement + use<> {
    let colors = ThemeManager::current(cx).colors;
    let active = app.tab;
    let now = app.frame_now;
    let reduced = app.reduced_motion;
    let sidebar_enter = app.sidebar_enter.sample(now, Duration::ZERO, reduced).0;
    let content_p = app.content_enter.sample(now, Duration::ZERO, reduced).0;
    let content_alpha = clamp_opacity(content_p);
    let content_offset_y = if reduced {
        0.0
    } else {
        content_in_offset_y(content_p)
    };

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
            let on_select = cx.listener(move |this, _, _, cx| this.select_tab(target, cx));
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
        &mut app.sidebar_motion,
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
            .bg(colors.page)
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
                    .border_color(colors.rule)
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(18.0))
                    .child(
                        div()
                            .text_size(px(28.0))
                            .font_black()
                            .text_color(colors.text)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui::test]
    fn inactive_tabs_and_hidden_pages_do_not_drive_motion(cx: &mut gpui::TestAppContext) {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        cx.update(|cx| {
            gpui::init(cx);
            Session::start(runtime.handle().clone(), cx);
        });
        let (page, cx) = cx.add_window_view(|window, cx| {
            WorkbenchPage::new(WorkbenchSubTab::Projects, window, cx)
        });
        cx.update(|_, cx| {
            page.update(cx, |page, cx| {
                assert!(page.spine.renderer.is_none());
                page.show(cx);
                let now = Instant::now() + Duration::from_secs(5);
                assert!(!page.advance_motion(now, false));
                page.assets.trigger_preview_enter(now, false);
                assert!(!page.advance_motion(now, false));
                page.tab = WorkbenchSubTab::Assets;
                assert!(page.advance_motion(now, false));
                page.hide();
                assert!(!page.advance_motion(now, false));
                page.show(cx);
                assert!(!page.advance_motion(now + Duration::from_secs(1), false));
                assert!(page.spine.renderer.is_none());
            })
        });
    }
}
