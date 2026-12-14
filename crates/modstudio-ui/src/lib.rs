//! ModStudio Phase 1 桌面主壳：无边框 6 键标题栏、策略 A 900ms 交叉淡化背景、三栏模组库、实时日志与分组设置。

extern crate gpui_kit as gpui;

pub mod avatar_cache;
pub mod background;
pub mod hosted_webview;
pub mod mod_actions;
pub mod theme;
pub mod views;

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::component::button::{Button, ButtonVariants as _};
use gpui::component::tooltip::Tooltip;
use gpui::component::{Sizable as _, StyledExt as _, TitleBar};
use gpui::prelude::FluentBuilder as _;
use gpui::{
    App, AppContext as _, Context, ExternalPaths, FocusHandle, Focusable, InteractiveElement as _,
    IntoElement, KeyDownEvent, MouseButton, ParentElement as _, Render, RenderImage, SharedString,
    StatefulInteractiveElement as _, Styled as _, Task, TaskExt as _, Window, WindowBounds,
    WindowControlArea, WindowOptions, div, img, px, size,
};
use image::{Frame, RgbaImage};
use modstudio_core::background_client::{
    BackgroundClientEvent, BackgroundClientHandle, spawn_background_client,
};
use modstudio_core::config::{AppConfigData, AppConfigPatch, load_config, update_config};
use modstudio_core::logger::AppLogger;
use modstudio_core::window_state::{
    MIN_WINDOW_HEIGHT, MIN_WINDOW_WIDTH, SavedWindowState, load_window_state, save_window_state,
};
use modstudio_render::{SpineOffscreenRenderer, SpineVertex};
use smallvec::smallvec;
use smart_background_protocol::ViewportSize;
use tracing::warn;

use crate::avatar_cache::AvatarCache;
use crate::background::BackgroundLayerState;
use crate::hosted_webview::{HostedWebView, InterceptedDownload};
use crate::mod_actions::{ActionBanner, BusyActivity};
use crate::views::community::{CommunityState, CommunitySubTab, render_community_page};
use crate::views::logs::{LogViewState, render_logs_view};
use crate::views::mod_library::{ModLibraryState, render_mod_library_view, swap_category_order};
use crate::views::modals::{ActiveModal, ModalState, render_active_modal};
use crate::views::settings::{SettingsViewState, render_settings_view};

/// 供 Win32 单实例锁唤醒定位使用的主窗口标题。
pub const WINDOW_TITLE: &str = "ModStudio - NTE 模组管理器";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppPage {
    Mods,
    Community,
    Workbench,
    Logs,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WorkbenchSubTab {
    ModelViewer,
    Spine2d,
}

struct SpinePreviewState {
    adapter_name: String,
    last_render_ms: f64,
    frame: Option<Arc<RenderImage>>,
    error: Option<String>,
}

/// ModStudio 应用根视图。
pub struct ModStudioApp {
    focus_handle: FocusHandle,
    pub(crate) runtime: tokio::runtime::Handle,
    pub(crate) config: AppConfigData,
    pub(crate) avatars: AvatarCache,
    pub(crate) mod_lib: Box<ModLibraryState>,
    pub(crate) log_state: LogViewState,
    pub(crate) settings: Box<SettingsViewState>,
    pub(crate) community: Box<CommunityState>,
    pub(crate) modal: ModalState,
    pub(crate) busy_activity: Option<BusyActivity>,
    pub(crate) action_banner: Option<ActionBanner>,
    active_page: AppPage,
    workbench_tab: WorkbenchSubTab,
    chrome_hidden: bool,
    debug_overlay_enabled: bool,
    bg_connected: bool,
    bg_image_count: usize,
    bg_epoch: u64,
    pub(crate) bg_suspended: bool,
    pub(crate) bg_handle: Option<BackgroundClientHandle>,
    bg_layer: BackgroundLayerState,
    fade_task: Option<Task<()>>,
    resize_debounce_task: Option<Task<()>>,
    last_window_state: SavedWindowState,
    last_viewport: (u32, u32),
    pub(crate) ayakamods_webview: Option<HostedWebView>,
    ayaka_download_tx: tokio::sync::mpsc::UnboundedSender<InterceptedDownload>,
    pending_ayaka_download: Option<InterceptedDownload>,
    model_webview: Option<HostedWebView>,
    pub(crate) webview_error: Option<String>,
    spine_state: SpinePreviewState,
    fps_force_env: bool,
    frame_times: VecDeque<Instant>,
}

impl ModStudioApp {
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        runtime: tokio::runtime::Handle,
        initial_window_state: SavedWindowState,
    ) -> Self {
        window.set_window_title(WINDOW_TITLE);

        let config = match load_config() {
            Ok(cfg) => {
                AppLogger::global().info(format!("已加载配置文件：{}", cfg.config_path.display()));
                cfg
            }
            Err(error) => {
                AppLogger::global().error(format!("加载配置文件失败，将使用默认配置：{error:#}"));
                AppConfigData::default()
            }
        };

        let focus_handle = cx.focus_handle();
        let avatars = AvatarCache::new();
        let mod_lib = ModLibraryState::new(&config, window, cx);
        let log_state = LogViewState::new();
        let settings = SettingsViewState::new(&config, window, cx);
        let modal = ModalState::new(window, cx);
        let spine_state = render_initial_spine_preview();
        let fps_force_env = std::env::var("NTEMM_FPS")
            .ok()
            .is_some_and(|v| matches!(v.trim(), "1" | "true" | "TRUE" | "yes"));

        // 订阅全局日志总线，实时刷新日志页面。
        let mut log_rx = AppLogger::global().subscribe();
        cx.spawn(async move |this, cx| {
            loop {
                match log_rx.recv().await {
                    Ok(entry) => {
                        let updated = this.update(cx, |view, cx| {
                            view.log_state.push(entry);
                            if view.active_page == AppPage::Logs {
                                cx.notify();
                            }
                        });
                        if updated.is_err() {
                            break;
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                }
            }
        })
        .detach();

        let init_w = initial_window_state.width.round().max(1.0) as u32;
        let init_h = initial_window_state.height.round().max(1.0) as u32;

        let (ayaka_download_tx, mut ayaka_download_rx) =
            tokio::sync::mpsc::unbounded_channel::<InterceptedDownload>();
        cx.spawn(async move |this, cx| {
            while let Some(download) = ayaka_download_rx.recv().await {
                let updated = this.update(cx, |view, cx| {
                    view.pending_ayaka_download = Some(download);
                    cx.notify();
                });
                if updated.is_err() {
                    break;
                }
            }
        })
        .detach();

        let mut app = Self {
            focus_handle,
            runtime,
            config,
            avatars,
            mod_lib: Box::new(mod_lib),
            log_state,
            settings: Box::new(settings),
            community: Box::new(CommunityState::default()),
            modal,
            busy_activity: None,
            action_banner: None,
            active_page: AppPage::Mods,
            workbench_tab: WorkbenchSubTab::ModelViewer,
            chrome_hidden: false,
            debug_overlay_enabled: false,
            bg_connected: false,
            bg_image_count: 0,
            bg_epoch: 0,
            bg_suspended: false,
            bg_handle: None,
            bg_layer: BackgroundLayerState::default(),
            fade_task: None,
            resize_debounce_task: None,
            last_window_state: initial_window_state,
            last_viewport: (init_w, init_h),
            ayakamods_webview: None,
            ayaka_download_tx,
            pending_ayaka_download: None,
            model_webview: None,
            webview_error: None,
            spine_state,
            fps_force_env,
            frame_times: VecDeque::with_capacity(128),
        };

        app.reconnect_background(cx);
        app
    }

    /// 按当前配置重新连接或关闭 SmartBackground 命名管道客户端。
    pub(crate) fn reconnect_background(&mut self, cx: &mut Context<Self>) {
        self.bg_epoch = self.bg_epoch.wrapping_add(1);
        let epoch = self.bg_epoch;
        self.bg_handle = None;
        self.bg_connected = false;
        self.bg_image_count = 0;

        if !self.config.bg_service_enabled {
            self.bg_layer.clear();
            self.fade_task = None;
            AppLogger::global().info("已关闭 SmartBackground 连接，主界面使用暖白底色");
            cx.notify();
            return;
        }

        let pipe = Some(self.config.bg_service_pipe.clone());
        let initial_viewport = ViewportSize {
            width: self.last_viewport.0.max(1),
            height: self.last_viewport.1.max(1),
        };
        let (handle, mut rx) = {
            let _guard = self.runtime.enter();
            spawn_background_client(pipe, initial_viewport)
        };
        if self.debug_overlay_enabled {
            handle.set_debug_overlay(true);
        }
        if self.bg_suspended {
            handle.set_suspended(true);
        }
        self.bg_handle = Some(handle);

        cx.spawn(async move |this, cx| {
            while let Some(event) = rx.recv().await {
                let updated = this.update(cx, |view, cx| {
                    if view.bg_epoch != epoch {
                        return;
                    }
                    view.apply_background_event(event, cx);
                    cx.notify();
                });
                if updated.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn apply_background_event(&mut self, event: BackgroundClientEvent, cx: &mut Context<Self>) {
        match event {
            BackgroundClientEvent::Connected {
                model_ready,
                image_count,
            } => {
                self.bg_connected = true;
                self.bg_image_count = image_count;
                AppLogger::global().info(format!(
                    "已连接 SmartBackground 服务（图库 {} 张，AI 引擎：{}）",
                    image_count,
                    if model_ready {
                        "已就绪"
                    } else {
                        "显著性降级"
                    }
                ));
            }
            BackgroundClientEvent::Disconnected => {
                self.bg_connected = false;
            }
            BackgroundClientEvent::Cleared => {
                self.bg_layer.clear();
                self.fade_task = None;
            }
            BackgroundClientEvent::Frame(frame) => {
                self.bg_connected = true;
                let animating = self.bg_layer.apply_frame(frame);
                if animating {
                    self.start_fade_ticker(cx);
                }
            }
        }
    }

    fn start_fade_ticker(&mut self, cx: &mut Context<Self>) {
        self.fade_task = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                let still_running = this
                    .update(cx, |view, cx| {
                        let active = view.bg_layer.tick_fade();
                        cx.notify();
                        active
                    })
                    .unwrap_or(false);
                if !still_running {
                    break;
                }
            }
        }));
    }

    pub(crate) fn apply_config_patch(
        &mut self,
        patch: AppConfigPatch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match update_config(patch) {
            Ok(next) => {
                self.config = next.clone();
                self.settings.sync_from_config(&next, window, cx);
            }
            Err(error) => {
                let message = format!("更新配置失败：{error:#}");
                self.settings.notice = Some(message.clone());
                AppLogger::global().error(message);
            }
        }
    }

    pub(crate) fn move_category(&mut self, from_idx: usize, to_idx: usize) {
        swap_category_order(&mut self.config, from_idx, to_idx);
    }

    fn sync_window_metrics(&mut self, window: &Window, cx: &mut Context<Self>) {
        let vp = window.viewport_size();
        let w = f32::from(vp.width).round().max(1.0) as u32;
        let h = f32::from(vp.height).round().max(1.0) as u32;
        let maximized = window.is_maximized();

        // 若此前手动最小化暂停了轮播，窗口再次渲染且可见时自动恢复。
        if self.bg_suspended && window.is_window_active() {
            self.bg_suspended = false;
            if let Some(handle) = &self.bg_handle {
                handle.set_suspended(false);
            }
        }

        let size_changed = (w, h) != self.last_viewport;
        let max_changed = maximized != self.last_window_state.maximized;
        if !size_changed && !max_changed {
            return;
        }

        self.last_viewport = (w, h);
        if !maximized {
            self.last_window_state.width = w as f32;
            self.last_window_state.height = h as f32;
        }
        self.last_window_state.maximized = maximized;

        let state_to_save = self.last_window_state;
        self.resize_debounce_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(120))
                .await;
            let _ = this.update(cx, |view, _| {
                if let Some(handle) = &view.bg_handle {
                    handle.update_viewport(w, h);
                }
                save_window_state(state_to_save);
            });
        }));
    }

    pub(crate) fn ensure_active_webview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.active_page == AppPage::Community
            && self.community.sub_tab == CommunitySubTab::AyakaMods
            && self.ayakamods_webview.is_none()
        {
            match HostedWebView::build_ayakamods(window, cx, self.ayaka_download_tx.clone()) {
                Ok(hosted) => {
                    self.ayakamods_webview = Some(hosted);
                    self.webview_error = None;
                }
                Err(error) => {
                    warn!("创建 AyakaMods WebView2 失败：{error:#}");
                    self.webview_error = Some(format!("{error:#}"));
                }
            }
        } else if self.active_page == AppPage::Workbench
            && self.workbench_tab == WorkbenchSubTab::ModelViewer
            && self.model_webview.is_none()
        {
            match HostedWebView::build_offline_model_viewer(window, cx) {
                Ok(hosted) => {
                    self.model_webview = Some(hosted);
                    self.webview_error = None;
                }
                Err(error) => {
                    warn!("创建离线 3D WebView2 失败：{error:#}");
                    self.webview_error = Some(format!("{error:#}"));
                }
            }
        }
    }

    pub(crate) fn sync_webview_airspace(&self, cx: &mut Context<Self>) {
        let modal_open = self.modal.active.is_some();
        let show_ayaka = !self.chrome_hidden
            && !modal_open
            && !self.community.drawer_open
            && self.active_page == AppPage::Community
            && self.community.sub_tab == CommunitySubTab::AyakaMods;
        let show_model = !self.chrome_hidden
            && !modal_open
            && self.active_page == AppPage::Workbench
            && self.workbench_tab == WorkbenchSubTab::ModelViewer;

        if let Some(hosted) = &self.ayakamods_webview {
            hosted.sync_visibility(show_ayaka, cx);
        }
        if let Some(hosted) = &self.model_webview {
            hosted.sync_visibility(show_model, cx);
        }
    }

    fn switch_page(&mut self, page: AppPage, window: &mut Window, cx: &mut Context<Self>) {
        self.active_page = page;
        if page == AppPage::Settings {
            self.settings.cache_sizes = modstudio_core::cache::measure_cache_sizes();
        } else if page == AppPage::Community
            && self.community.sub_tab == CommunitySubTab::GameBanana
            && !self.community.loaded_once
        {
            self.load_gamebanana_page(1, cx);
        }
        self.ensure_active_webview(window, cx);
        self.sync_webview_airspace(cx);
        cx.notify();
    }

    fn open_current_background_file(&self) {
        let Some(path) = self.bg_layer.current_path() else {
            return;
        };
        let _ = std::process::Command::new("explorer.exe")
            .arg(format!("/select,{}", path.display()))
            .spawn();
    }

    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event.keystroke.key.as_str() {
            "f9" => {
                self.chrome_hidden = !self.chrome_hidden;
                self.sync_webview_airspace(cx);
                cx.notify();
            }
            "f10" => {
                self.open_current_background_file();
            }
            "f11" => {
                window.toggle_fullscreen();
            }
            "f12" => {
                self.debug_overlay_enabled = !self.debug_overlay_enabled;
                if let Some(handle) = &self.bg_handle {
                    handle.set_debug_overlay(self.debug_overlay_enabled);
                }
                cx.notify();
            }
            "escape" if self.modal.active.is_some() => {
                self.modal.close();
                self.sync_webview_airspace(cx);
                cx.notify();
            }
            "down" if self.modal.active.is_none() => {
                if let Some(handle) = &self.bg_handle {
                    handle.next_background();
                }
            }
            _ => {}
        }
    }

    fn record_fps(&mut self) -> Option<usize> {
        if !self.config.fps_counter_enabled && !self.fps_force_env {
            return None;
        }
        let now = Instant::now();
        self.frame_times.push_back(now);
        while let Some(front) = self.frame_times.front() {
            if now.duration_since(*front) > Duration::from_secs(1) {
                self.frame_times.pop_front();
            } else {
                break;
            }
        }
        Some(self.frame_times.len())
    }

    /// 渲染无边框标题栏：左侧品牌与主导航，右侧严格保留 6 个配 Tooltip 的窗口控制按钮。
    fn render_title_bar(
        &self,
        window: &Window,
        fps: Option<usize>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let is_maximized = window.is_maximized();
        let chrome_hidden = self.chrome_hidden;
        let active_page = self.active_page;

        let nav_mods = render_page_nav("nav-mods", "模组库", AppPage::Mods, active_page, cx);
        let nav_comm = render_page_nav("nav-comm", "社区", AppPage::Community, active_page, cx);
        let nav_wb = render_page_nav("nav-wb", "工作台", AppPage::Workbench, active_page, cx);
        let nav_logs = render_page_nav("nav-logs", "日志", AppPage::Logs, active_page, cx);
        let nav_set = render_page_nav("nav-set", "设置", AppPage::Settings, active_page, cx);

        let bg_dot_text = if !self.config.bg_service_enabled {
            "背景已关".to_string()
        } else if self.bg_connected {
            format!("背景 {} 张", self.bg_image_count)
        } else {
            "纯底降级".to_string()
        };

        div()
            .flex()
            .items_center()
            .justify_between()
            .h(px(40.0))
            .w_full()
            .px_3()
            .bg(theme::surface_ink())
            .text_color(theme::paper())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .pr_2()
                            .text_sm()
                            .font_semibold()
                            .window_control_area(WindowControlArea::Drag)
                            .child("NTE 模组管理器"),
                    )
                    .child(nav_mods)
                    .child(nav_comm)
                    .child(nav_wb)
                    .child(nav_logs)
                    .child(nav_set),
            )
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .window_control_area(WindowControlArea::Drag),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .when_some(fps, |el, value| {
                        el.child(
                            div()
                                .px_2()
                                .py(px(2.0))
                                .rounded(px(4.0))
                                .bg(theme::surface_ink_hover())
                                .text_xs()
                                .text_color(theme::ink_muted())
                                .child(format!("{value} FPS")),
                        )
                    })
                    .child(
                        div()
                            .pr_2()
                            .text_xs()
                            .text_color(theme::ink_muted())
                            .child(bg_dot_text),
                    )
                    .child(title_control_button(
                        "win-toggle-chrome",
                        if chrome_hidden { "显" } else { "隐" },
                        if chrome_hidden {
                            "显示界面（F9）"
                        } else {
                            "隐藏界面（F9）"
                        },
                        cx.listener(|this, _, _, cx| {
                            this.chrome_hidden = !this.chrome_hidden;
                            this.sync_webview_airspace(cx);
                            cx.notify();
                        }),
                    ))
                    .child(title_control_button(
                        "win-open-bg",
                        "图",
                        "打开当前背景图文件（F10）",
                        cx.listener(|this, _, _, _| {
                            this.open_current_background_file();
                        }),
                    ))
                    .child(title_control_button(
                        "win-fullscreen",
                        "全",
                        "切换全屏（F11）",
                        cx.listener(|_, _, window, _| {
                            window.toggle_fullscreen();
                        }),
                    ))
                    .child(title_control_button(
                        "win-minimize",
                        "—",
                        "最小化",
                        cx.listener(|this, _, window, _| {
                            this.bg_suspended = true;
                            if let Some(handle) = &this.bg_handle {
                                handle.set_suspended(true);
                            }
                            window.minimize_window();
                        }),
                    ))
                    .child(title_control_button(
                        "win-maximize",
                        if is_maximized { "❐" } else { "□" },
                        if is_maximized { "还原" } else { "最大化" },
                        cx.listener(|_, _, window, _| {
                            window.zoom_window();
                        }),
                    ))
                    .child(title_control_button(
                        "win-close",
                        "×",
                        "关闭",
                        cx.listener(|this, _, window, _| {
                            save_window_state(this.last_window_state);
                            window.remove_window();
                        }),
                    )),
            )
    }

    fn render_workbench_view(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tab = self.workbench_tab;
        let btn_3d = {
            let b = Button::new("wb-tab-3d")
                .xsmall()
                .label("离线 3D 预览（WebView2）");
            let b = if tab == WorkbenchSubTab::ModelViewer {
                b.primary()
            } else {
                b.secondary()
            };
            b.on_click(cx.listener(|this, _, window, cx| {
                this.workbench_tab = WorkbenchSubTab::ModelViewer;
                this.ensure_active_webview(window, cx);
                this.sync_webview_airspace(cx);
                cx.notify();
            }))
        };
        let btn_2d = {
            let b = Button::new("wb-tab-2d")
                .xsmall()
                .label("Spine 2D 离屏画布（wgpu）");
            let b = if tab == WorkbenchSubTab::Spine2d {
                b.primary()
            } else {
                b.secondary()
            };
            b.on_click(cx.listener(|this, _, _, cx| {
                this.workbench_tab = WorkbenchSubTab::Spine2d;
                this.sync_webview_airspace(cx);
                cx.notify();
            }))
        };

        let body = match tab {
            WorkbenchSubTab::ModelViewer => {
                if let Some(hosted) = &self.model_webview {
                    div()
                        .size_full()
                        .child(hosted.entity().clone())
                        .into_any_element()
                } else {
                    div()
                        .p_6()
                        .text_xs()
                        .text_color(theme::muted_ink())
                        .child(
                            self.webview_error
                                .clone()
                                .unwrap_or_else(|| "正在初始化离线 3D WebView2……".to_string()),
                        )
                        .into_any_element()
                }
            }
            WorkbenchSubTab::Spine2d => {
                let info_line = match &self.spine_state.error {
                    Some(err) => format!("wgpu 离屏渲染初始化失败：{err}"),
                    None => format!(
                        "适配器：{} ｜ 最近单帧渲染＋BGRA 回读耗时：{:.2} 毫秒",
                        self.spine_state.adapter_name, self.spine_state.last_render_ms
                    ),
                };
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .p_4()
                    .size_full()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(div().text_xs().font_semibold().child(info_line))
                            .child(
                                Button::new("btn-rerender-spine")
                                    .primary()
                                    .xsmall()
                                    .label("重绘离屏帧")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.spine_state = render_initial_spine_preview();
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .rounded(px(8.0))
                            .bg(theme::surface_ink())
                            .flex()
                            .items_center()
                            .justify_center()
                            .overflow_hidden()
                            .when_some(self.spine_state.frame.clone(), |el, frame| {
                                el.child(img(frame).w(px(640.0)).h(px(360.0)))
                            }),
                    )
                    .into_any_element()
            }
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
                    .child(btn_3d)
                    .child(btn_2d),
            )
            .child(div().flex_1().min_h_0().size_full().child(body))
    }
}

impl Focusable for ModStudioApp {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for ModStudioApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(dl) = self.pending_ayaka_download.take() {
            let stem = std::path::Path::new(&dl.suggested_file_name)
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| dl.suggested_file_name.clone());
            let clean_name = modstudio_mods::repository::sanitize_directory_name(&stem);
            let auto_install = self.config.gamebanana_install_after_download;
            self.modal.open_with_text(
                ActiveModal::CommunityDownload {
                    source: modstudio_community::DownloadSource::AyakaMods,
                    file_name: dl.suggested_file_name,
                    download_url: dl.url,
                    size_bytes: None,
                    auto_install,
                },
                clean_name,
                window,
                cx,
            );
        }
        self.sync_window_metrics(window, cx);
        self.sync_webview_airspace(cx);

        let fps = self.record_fps();
        let vp = window.viewport_size();
        let vw = f32::from(vp.width);
        let vh = f32::from(vp.height);
        let bg_element = self.bg_layer.render(vw, vh);
        let mask_opacity = (self.config.background_mask_opacity as f32 / 100.0).clamp(0.0, 1.0);

        let title_bar = self.render_title_bar(window, fps, cx);
        let active_modal = render_active_modal(self, cx);
        let busy_bar = self.busy_activity.clone().map(|act| {
            let pct_label = act.percent.map(|p| format!("（{p}%）")).unwrap_or_default();
            div()
                .px_4()
                .py_1()
                .bg(theme::warning_soft())
                .border_b_1()
                .border_color(theme::rule())
                .text_xs()
                .text_color(theme::warning())
                .child(format!("{}{pct_label}", act.message))
        });
        let result_banner = self.action_banner.clone().map(|banner| {
            let close_banner = Button::new("banner-close")
                .secondary()
                .xsmall()
                .label("关闭")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.action_banner = None;
                    cx.notify();
                }));
            div()
                .px_4()
                .py_1()
                .bg(if banner.success {
                    theme::success_soft()
                } else {
                    theme::peach()
                })
                .border_b_1()
                .border_color(theme::rule())
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .text_xs()
                        .text_color(if banner.success {
                            theme::success()
                        } else {
                            theme::vermilion()
                        })
                        .child(banner.message),
                )
                .child(close_banner)
        });
        let content_area = match self.active_page {
            AppPage::Mods => render_mod_library_view(self, cx).into_any_element(),
            AppPage::Community => render_community_page(self, cx).into_any_element(),
            AppPage::Workbench => self.render_workbench_view(cx).into_any_element(),
            AppPage::Logs => render_logs_view(self, cx).into_any_element(),
            AppPage::Settings => render_settings_view(self, cx).into_any_element(),
        };

        div()
            .relative()
            .size_full()
            .bg(theme::paper())
            .text_color(theme::ink())
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                this.enqueue_imports(paths.paths().to_vec(), window, cx);
            }))
            // 底层：策略 A 双槽 900ms 交叉淡化背景图与可选 F12 调试线框。
            .child(bg_element)
            // 隐藏界面时双击背景任意位置即可恢复界面。
            .when(self.chrome_hidden, |root| {
                root.child(
                    div()
                        .id("hidden-chrome-restore-surface")
                        .absolute()
                        .inset_0()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, event: &gpui::MouseDownEvent, _, cx| {
                                if event.click_count >= 2 {
                                    this.chrome_hidden = false;
                                    this.sync_webview_airspace(cx);
                                    cx.notify();
                                }
                            }),
                        ),
                )
            })
            // 暖白半透明背景遮罩。
            .when(!self.chrome_hidden, |root| {
                root.child(
                    div()
                        .absolute()
                        .inset_0()
                        .bg(theme::background_mask(mask_opacity)),
                )
            })
            // 顶层无边框应用框架与业务内容。
            .when(!self.chrome_hidden, |root| {
                root.child(
                    div()
                        .relative()
                        .flex()
                        .flex_col()
                        .size_full()
                        .child(title_bar)
                        .when_some(busy_bar, |shell, bar| shell.child(bar))
                        .when_some(result_banner, |shell, bar| shell.child(bar))
                        .child(div().flex_1().min_h_0().w_full().child(content_area)),
                )
            })
            .when_some(active_modal, |root, modal_el| root.child(modal_el))
    }
}

/// 顶栏页面切换按钮（不挂载悬浮提示）。
fn render_page_nav(
    id: &'static str,
    label: &'static str,
    target: AppPage,
    active: AppPage,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<> {
    let is_active = target == active;
    div()
        .id(id)
        .px_3()
        .py_1()
        .rounded(px(5.0))
        .cursor_pointer()
        .text_xs()
        .font_semibold()
        .bg(if is_active {
            theme::vermilion()
        } else {
            gpui::transparent_black()
        })
        .text_color(if is_active {
            theme::paper()
        } else {
            theme::ink_muted()
        })
        .hover(move |style| {
            if is_active {
                style
            } else {
                style
                    .bg(theme::surface_ink_hover())
                    .text_color(theme::paper())
            }
        })
        .on_click(cx.listener(move |this, _, window, cx| {
            this.switch_page(target, window, cx);
        }))
        .child(label)
}

/// 标题栏专用控制按钮：仅窗口标题栏 6 键允许挂载 Tooltip。
fn title_control_button(
    id: &'static str,
    label: &'static str,
    tooltip: &'static str,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let tip = SharedString::from(tooltip);
    div()
        .id(id)
        .w(px(30.0))
        .h(px(26.0))
        .rounded(px(4.0))
        .flex()
        .items_center()
        .justify_center()
        .text_xs()
        .text_color(theme::paper())
        .hover(|style| style.bg(theme::vermilion()))
        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
        .on_click(on_click)
        .child(label)
}

fn render_initial_spine_preview() -> SpinePreviewState {
    match SpineOffscreenRenderer::new() {
        Ok(renderer) => {
            let started = Instant::now();
            let vertices = [
                SpineVertex {
                    pos: [0.0, 0.72],
                    color: [0.808, 0.243, 0.208, 1.0],
                },
                SpineVertex {
                    pos: [-0.68, -0.62],
                    color: [0.953, 0.937, 0.902, 1.0],
                },
                SpineVertex {
                    pos: [0.68, -0.62],
                    color: [0.808, 0.243, 0.208, 1.0],
                },
            ];
            match renderer.render_triangles(640, 360, &vertices) {
                Ok(offscreen) => {
                    let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
                    let frame = RgbaImage::from_raw(
                        offscreen.width,
                        offscreen.height,
                        offscreen.bgra_pixels,
                    )
                    .map(|buf| Arc::new(RenderImage::new(smallvec![Frame::new(buf)])));
                    SpinePreviewState {
                        adapter_name: renderer.adapter_name().to_string(),
                        last_render_ms: elapsed_ms,
                        frame,
                        error: None,
                    }
                }
                Err(error) => SpinePreviewState {
                    adapter_name: renderer.adapter_name().to_string(),
                    last_render_ms: 0.0,
                    frame: None,
                    error: Some(format!("{error:#}")),
                },
            }
        }
        Err(error) => SpinePreviewState {
            adapter_name: "不可用".to_string(),
            last_render_ms: 0.0,
            frame: None,
            error: Some(format!("{error:#}")),
        },
    }
}

/// 启动 ModStudio 桌面主窗口（自动恢复持久化尺寸与最大化态）。
pub fn run_app(runtime: tokio::runtime::Handle) {
    let saved_state = load_window_state();

    gpui::application()
        .with_assets(gpui::assets::Assets)
        .run(move |cx| {
            gpui::init(cx);
            let bounds = if saved_state.maximized {
                WindowBounds::Maximized(gpui::Bounds::centered(
                    None,
                    size(px(saved_state.width), px(saved_state.height)),
                    cx,
                ))
            } else {
                WindowBounds::centered(
                    None,
                    size(px(saved_state.width), px(saved_state.height)),
                    cx,
                )
            };
            let options = WindowOptions {
                window_bounds: Some(bounds),
                window_min_size: Some(size(px(MIN_WINDOW_WIDTH), px(MIN_WINDOW_HEIGHT))),
                ..TitleBar::window_options()
            };
            let runtime_handle = runtime.clone();
            gpui::open_window(options, cx, move |window, cx| {
                cx.new(|cx| ModStudioApp::new(window, cx, runtime_handle, saved_state))
            })
            .detach_and_log_err(cx);

            if let Ok(secs) = std::env::var("MODSTUDIO_SMOKE_EXIT_SECS")
                && let Ok(seconds) = secs.parse::<u64>()
            {
                cx.spawn(async move |cx| {
                    cx.background_executor()
                        .timer(Duration::from_secs(seconds))
                        .await;
                    cx.update(|cx| cx.quit());
                })
                .detach();
            }
        });
}
