//! ModStudio 桌面主壳：1:1 复刻原版双层无边框顶栏（35px 品牌条＋6 键矢量按钮＋64px 六项主导航与城市天际线启动按钮）、
//! 策略 A 900ms 交叉淡化背景、墨黑背景遮罩、右下角 Toast 与全套业务工作区。

extern crate gpui_kit as gpui;

pub mod assets;
pub mod avatar_cache;
pub mod background;
pub mod graphics;
pub mod hosted_webview;
pub mod mod_actions;
pub mod theme;
pub mod views;

use std::collections::VecDeque;
use std::os::windows::process::CommandExt as _;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use gpui::component::StyledExt as _;
use gpui::component::TitleBar;
use gpui::component::tooltip::Tooltip;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    App, AppContext as _, Context, ExternalPaths, FocusHandle, Focusable, InteractiveElement as _,
    IntoElement, KeyDownEvent, MouseButton, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Task, TaskExt as _, Window, WindowBounds,
    WindowControlArea, WindowOptions, div, img, px, size,
};
use modstudio_core::background_client::{
    BackgroundClientEvent, BackgroundClientHandle, spawn_background_client,
};
use modstudio_core::config::{AppConfigData, AppConfigPatch, load_config, update_config};
use modstudio_core::logger::AppLogger;
use modstudio_core::window_state::{
    MIN_WINDOW_HEIGHT, MIN_WINDOW_WIDTH, SavedWindowState, load_window_state, save_window_state,
};
use smart_background_protocol::ViewportSize;
use tracing::warn;

use crate::assets::{BrandImages, ModStudioAssets, svg_icon};
use crate::avatar_cache::AvatarCache;
use crate::background::{BackgroundLayerState, prefers_reduced_motion};
use crate::graphics::{
    brand_barcode, brand_slash, launch_city_canvas, operation_progress_bar, toast_card_view,
};
use crate::hosted_webview::{HostedWebView, InterceptedDownload};
use crate::mod_actions::{ActionBanner, BusyActivity};
use crate::views::community::{CommunityState, render_ayakamods_page, render_gamebanana_page};
use crate::views::logs::{LogViewState, render_logs_view};
use crate::views::mod_library::{
    ModLibraryState, render_mod_detail_overlay, render_mod_library_view,
};
use crate::views::modals::{ActiveModal, ModalState, render_active_modal};
use crate::views::settings::{SettingsViewState, render_settings_view};
use crate::views::workbench::{WorkbenchState, WorkbenchSubTab, render_workbench_page};

/// 供 Win32 单实例锁唤醒定位使用的主窗口标题。
pub const WINDOW_TITLE: &str = "ModStudio - NTE 模组管理器";

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// 主导航 6 个平级视图（1:1 对齐原版 `AppView`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppPage {
    Mods,
    Workbench,
    GameBanana,
    AyakaMods,
    Logs,
    Settings,
}

/// ModStudio 应用根视图。
pub struct ModStudioApp {
    focus_handle: FocusHandle,
    pub(crate) runtime: tokio::runtime::Handle,
    pub(crate) config: AppConfigData,
    pub(crate) brand_images: BrandImages,
    pub(crate) avatars: AvatarCache,
    pub(crate) mod_lib: Box<ModLibraryState>,
    pub(crate) log_state: LogViewState,
    pub(crate) settings: Box<SettingsViewState>,
    pub(crate) community: Box<CommunityState>,
    pub(crate) workbench: Box<WorkbenchState>,
    pub(crate) modal: ModalState,
    pub(crate) busy_activity: Option<BusyActivity>,
    pub(crate) action_banner: Option<ActionBanner>,
    active_page: AppPage,
    chrome_hidden: bool,
    debug_overlay_enabled: bool,
    bg_connected: bool,
    bg_image_count: usize,
    bg_epoch: u64,
    pub(crate) bg_suspended: bool,
    pub(crate) bg_handle: Option<BackgroundClientHandle>,
    bg_service_process: Option<Child>,
    bg_service_launched_exe: Option<String>,
    bg_layer: BackgroundLayerState,
    fade_task: Option<Task<()>>,
    resize_debounce_task: Option<Task<()>>,
    last_window_state: SavedWindowState,
    last_viewport: (u32, u32),
    pub(crate) ayakamods_webview: Option<HostedWebView>,
    ayaka_download_tx: tokio::sync::mpsc::UnboundedSender<InterceptedDownload>,
    pending_ayaka_download: Option<InterceptedDownload>,
    pub(crate) model_webview: Option<HostedWebView>,
    pub(crate) webview_error: Option<String>,
    pub(crate) reduced_motion: bool,
    anim_started_at: Instant,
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
        let brand_images = BrandImages::load();
        let avatars = AvatarCache::new();
        let mut mod_lib = ModLibraryState::new(&config, window, cx);
        let log_state = LogViewState::new(window, cx);
        let settings = SettingsViewState::new(&config, window, cx);
        let community = CommunityState::new(window, cx);
        let mut workbench = WorkbenchState::new(window, cx);
        let modal = ModalState::new(window, cx);
        let reduced_motion = prefers_reduced_motion();
        let fps_force_env = std::env::var("NTEMM_FPS")
            .ok()
            .is_some_and(|v| matches!(v.trim(), "1" | "true" | "TRUE" | "yes"));

        // 供自动化视觉回归使用的初始测试页面定位（无参数时始终默认模组库）。
        let mut initial_page = AppPage::Mods;
        if let Ok(smoke_page) = std::env::var("MODSTUDIO_SMOKE_PAGE") {
            match smoke_page.trim() {
                "mods-char" => {
                    if let Some(first) = config.categories.first() {
                        mod_lib.selected_category = first.clone();
                    }
                }
                "mods-detail" => {
                    if let Some(first) = config.categories.first() {
                        mod_lib.selected_category = first.clone();
                    }
                    if let Some(m) = mod_lib.mods.first() {
                        mod_lib.selected_mod_name = Some(m.name.clone());
                        mod_lib.detail_open = true;
                    }
                }
                "workbench-assets" => {
                    initial_page = AppPage::Workbench;
                    workbench.tab = WorkbenchSubTab::Assets;
                }
                "workbench-spine" => {
                    initial_page = AppPage::Workbench;
                    workbench.tab = WorkbenchSubTab::Spine;
                }
                "workbench-projects" => {
                    initial_page = AppPage::Workbench;
                    workbench.tab = WorkbenchSubTab::Projects;
                }
                "gamebanana" => initial_page = AppPage::GameBanana,
                "ayakamods" => initial_page = AppPage::AyakaMods,
                "logs" => initial_page = AppPage::Logs,
                "settings" => initial_page = AppPage::Settings,
                _ => {}
            }
        }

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

        // 轻量 UI 动效驱动器（城市天际线 40s 卷动、角色 6s 呼吸边框、点击波纹、抽屉滑入、扫光进度条）。
        // 最小化或系统关闭动画时自动停推，确保最小化 CPU 趋近 0%。
        if !reduced_motion {
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(33))
                        .await;
                    let keep_alive = this
                        .update(cx, |view, cx| {
                            if view.bg_suspended || view.chrome_hidden {
                                return;
                            }
                            let _ = view.mod_lib.has_running_motion();
                            cx.notify();
                        })
                        .is_ok();
                    if !keep_alive {
                        break;
                    }
                }
            })
            .detach();
        }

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
            brand_images,
            avatars,
            mod_lib: Box::new(mod_lib),
            log_state,
            settings: Box::new(settings),
            community: Box::new(community),
            workbench: Box::new(workbench),
            modal,
            busy_activity: None,
            action_banner: None,
            active_page: initial_page,
            chrome_hidden: false,
            debug_overlay_enabled: false,
            bg_connected: false,
            bg_image_count: 0,
            bg_epoch: 0,
            bg_suspended: false,
            bg_handle: None,
            bg_service_process: None,
            bg_service_launched_exe: None,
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
            reduced_motion,
            anim_started_at: Instant::now(),
            fps_force_env,
            frame_times: VecDeque::with_capacity(128),
        };

        app.reconnect_background(cx);
        if initial_page == AppPage::GameBanana && std::env::var("MODSTUDIO_SMOKE_OFFLINE").is_err()
        {
            app.load_gamebanana_page(1, cx);
        }
        app
    }

    /// 城市天际线 40 秒循环卷动相位 `[0.0, 1.0)`。
    pub(crate) fn launch_city_phase(&self) -> f32 {
        if self.reduced_motion {
            return 0.0;
        }
        (self.anim_started_at.elapsed().as_secs_f32() / 40.0).rem_euclid(1.0)
    }

    /// 角色 4 色边框 6 秒呼吸循环相位 `[0.0, 1.0)`。
    pub(crate) fn character_color_phase(&self) -> f32 {
        if self.reduced_motion {
            return 0.0;
        }
        (self.anim_started_at.elapsed().as_secs_f32() / 6.0).rem_euclid(1.0)
    }

    /// 顶栏不定进度条 1.4 秒扫光相位 `[0.0, 1.0)`。
    fn progress_sweep_phase(&self) -> f32 {
        if self.reduced_motion {
            return 0.0;
        }
        (self.anim_started_at.elapsed().as_secs_f32() / 1.4).rem_euclid(1.0)
    }

    fn stop_managed_bg_service(&mut self) {
        if let Some(mut child) = self.bg_service_process.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.bg_service_launched_exe = None;
    }

    fn ensure_bg_service_started(&mut self, exe: &str) {
        if self.bg_service_launched_exe.as_deref() != Some(exe) {
            self.stop_managed_bg_service();
        } else if let Some(child) = self.bg_service_process.as_mut() {
            match child.try_wait() {
                Ok(None) => return,
                Ok(Some(_)) | Err(_) => {
                    self.bg_service_process = None;
                    self.bg_service_launched_exe = None;
                }
            }
        }

        let exe_path = Path::new(exe);
        if !exe_path.is_file() {
            AppLogger::global().warning(format!(
                "配置的 SmartBackground 程序不存在，无法自动启动：{exe}"
            ));
            return;
        }

        let mut cmd = Command::new(exe_path);
        cmd.arg("--parent-pid")
            .arg(std::process::id().to_string())
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if let Some(parent) = exe_path.parent().filter(|p| !p.as_os_str().is_empty()) {
            cmd.current_dir(parent);
        }

        match cmd.spawn() {
            Ok(child) => {
                AppLogger::global().info(format!("已自动启动 SmartBackground 背景服务：{exe}"));
                self.bg_service_process = Some(child);
                self.bg_service_launched_exe = Some(exe.to_string());
            }
            Err(error) => {
                AppLogger::global().warning(format!(
                    "自动启动 SmartBackground 背景服务失败（{exe}）：{error}"
                ));
            }
        }
    }

    /// 按当前配置启动或停止 SmartBackground 背景服务，并重新连接命名管道客户端。
    pub(crate) fn reconnect_background(&mut self, cx: &mut Context<Self>) {
        self.bg_epoch = self.bg_epoch.wrapping_add(1);
        let epoch = self.bg_epoch;
        self.bg_handle = None;
        self.bg_connected = false;
        self.bg_image_count = 0;

        let exe = self.config.bg_service_exe.trim().to_string();
        if exe.is_empty() {
            self.stop_managed_bg_service();
            self.bg_layer.clear();
            self.fade_task = None;
            AppLogger::global().info("未配置 SmartBackground 服务路径，主界面使用暖白底色");
            cx.notify();
            return;
        }

        self.ensure_bg_service_started(&exe);

        let initial_viewport = ViewportSize {
            width: self.last_viewport.0.max(1),
            height: self.last_viewport.1.max(1),
        };
        let (handle, mut rx) = {
            let _guard = self.runtime.enter();
            spawn_background_client(None, initial_viewport)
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

    fn sync_window_metrics(&mut self, window: &Window, cx: &mut Context<Self>) {
        let vp = window.viewport_size();
        let w = f32::from(vp.width).round().max(1.0) as u32;
        let h = f32::from(vp.height).round().max(1.0) as u32;
        let maximized = window.is_maximized();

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
        if self.active_page == AppPage::AyakaMods
            && self.ayakamods_webview.is_none()
            && std::env::var("MODSTUDIO_SMOKE_OFFLINE").is_err()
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
            && self.workbench.should_show_model_webview()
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
            && self.active_page == AppPage::AyakaMods;
        let show_model = !self.chrome_hidden
            && !modal_open
            && self.active_page == AppPage::Workbench
            && self.workbench.should_show_model_webview();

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
        } else if page == AppPage::Workbench {
            self.workbench.assets.snapshots =
                modstudio_workbench::assets::list_snapshots(&self.config);
        } else if page == AppPage::GameBanana && !self.community.loaded_once {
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
            "escape" if self.mod_lib.detail_open => {
                self.mod_lib.detail_open = false;
                self.mod_lib.detail_more_open = false;
                cx.notify();
            }
            "escape" if self.community.drawer_open => {
                self.community.drawer_open = false;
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

    /// 1:1 复刻原版双层无边框顶栏（`app-header`）：
    /// - 第 1 层 `brand-strip`（35px）：`NTEMM` 斜体字标 ＋ 朱红斜杠 ＋ `异环模组管理器` ＋ 80×20 条形码 ＋ 右侧 6 键矢量图标（每键 46×35，严格仅此 6 键挂 Tooltip）；
    /// - 第 2 层 `global-toolbar`（64px）：6 个平级带图标主导航 ＋ 两根竖分隔线 ＋ 模组库专属导入/打包按钮 ＋ 带 40 秒城市天际线剪影的 `启动游戏` 按钮。
    fn render_app_header(
        &self,
        window: &Window,
        has_fps: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let is_fullscreen = window.is_fullscreen();
        let active_page = self.active_page;
        let busy = self.busy_activity.is_some();
        let has_game_path = !self.config.game_directory.trim().is_empty();

        // 顶层 35px 品牌条（全屏隐藏；右侧预留 276px 供顶层悬浮 6 键窗口控制栏占位）
        let brand_strip = (!is_fullscreen).then(|| {
            let left_pad = if has_fps { px(72.0) } else { px(20.0) };
            div()
                .h(px(35.0))
                .w_full()
                .border_b_1()
                .border_color(theme::brand_strip_border())
                .flex()
                .items_center()
                .child(
                    div()
                        .flex_1()
                        .h_full()
                        .pl(left_pad)
                        .flex()
                        .items_center()
                        .window_control_area(WindowControlArea::Drag)
                        .child(
                            div()
                                .text_size(px(27.0))
                                .line_height(px(27.0))
                                .font_black()
                                .italic()
                                .text_color(theme::paper())
                                .child("NTEMM"),
                        )
                        .child(brand_slash())
                        .child(
                            div()
                                .ml(px(6.0))
                                .text_size(px(14.0))
                                .font_extrabold()
                                .text_color(theme::paper())
                                .child("异环模组管理器"),
                        )
                        .child(brand_barcode())
                        .child(div().flex_1().h_full()),
                )
                .child(div().w(px(276.0)).h(px(35.0)).flex_shrink_0())
        });

        let nav_mods = render_toolbar_nav_svg(
            "nav-mods",
            "icons/package.svg",
            "模组库",
            AppPage::Mods,
            active_page,
            cx,
        );
        let nav_wb = render_toolbar_nav_svg(
            "nav-wb",
            "icons/wrench.svg",
            "工作台",
            AppPage::Workbench,
            active_page,
            cx,
        );
        let nav_gb = render_toolbar_nav_img(
            "nav-gb",
            self.brand_images.gamebanana_icon.clone(),
            "GameBanana",
            AppPage::GameBanana,
            active_page,
            cx,
        );
        let nav_ayaka = render_toolbar_nav_img(
            "nav-ayaka",
            self.brand_images.ayakamods_icon.clone(),
            "AyakaMods",
            AppPage::AyakaMods,
            active_page,
            cx,
        );
        let nav_logs = render_toolbar_nav_svg(
            "nav-logs",
            "icons/file-text.svg",
            "运行日志",
            AppPage::Logs,
            active_page,
            cx,
        );
        let nav_set = render_toolbar_nav_svg(
            "nav-set",
            "icons/settings.svg",
            "设置",
            AppPage::Settings,
            active_page,
            cx,
        );

        let mod_actions_group = (active_page == AppPage::Mods).then(|| {
            div()
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(
                    div()
                        .id("hdr-import-mod")
                        .h(px(38.0))
                        .px(px(16.0))
                        .rounded(px(6.0))
                        .bg(theme::vermilion())
                        .border_1()
                        .border_color(theme::border_control())
                        .cursor_pointer()
                        .hover(|s| s.bg(theme::vermilion_hover()))
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .text_size(px(14.0))
                        .font_semibold()
                        .text_color(theme::cream())
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.pick_and_enqueue_archives(window, cx);
                        }))
                        .child(svg_icon("icons/import.svg", 16.0, theme::cream()))
                        .child("导入"),
                )
                .child(
                    div()
                        .id("hdr-package-mod")
                        .h(px(38.0))
                        .px(px(16.0))
                        .rounded(px(6.0))
                        .bg(theme::cream())
                        .border_1()
                        .border_color(theme::border_control())
                        .cursor_pointer()
                        .hover(|s| s.bg(theme::sand_pill()))
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .text_size(px(14.0))
                        .font_semibold()
                        .text_color(theme::ink())
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.pick_and_open_package_import(window, cx);
                        }))
                        .child(svg_icon("icons/package.svg", 16.0, theme::ink()))
                        .child("打包"),
                )
                .child(toolbar_divider())
        });

        let city_phase = self.launch_city_phase();
        let launch_disabled = busy || !has_game_path;
        let launch_btn = div()
            .id("hdr-launch-game")
            .relative()
            .overflow_hidden()
            .h(px(38.0))
            .px(px(19.0))
            .rounded(px(6.0))
            .bg(theme::cream())
            .border_1()
            .border_color(theme::paper())
            .opacity(if launch_disabled { 0.55 } else { 1.0 })
            .when(!launch_disabled, |b| {
                b.cursor_pointer()
                    .hover(|s| s.bg(theme::sand_pill()))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.launch_game(window, cx);
                    }))
            })
            .flex()
            .items_center()
            .justify_center()
            .gap(px(9.0))
            .child(launch_city_canvas(city_phase))
            .child(
                div()
                    .relative()
                    .child(svg_icon("icons/play.svg", 17.0, theme::ink())),
            )
            .child(
                div()
                    .relative()
                    .text_size(px(14.0))
                    .font_extrabold()
                    .text_color(theme::ink())
                    .child("启动游戏"),
            );

        // 第 2 层 64px 主工具栏
        let global_toolbar = div()
            .h(px(64.0))
            .w_full()
            .px(px(16.0))
            .border_b_1()
            .border_color(theme::paper())
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(nav_mods)
                    .child(nav_wb)
                    .child(toolbar_divider())
                    .child(nav_gb)
                    .child(nav_ayaka)
                    .child(toolbar_divider())
                    .child(nav_logs)
                    .child(nav_set),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .when_some(mod_actions_group, |r, g| r.child(g))
                    .child(launch_btn),
            );

        div()
            .flex_shrink_0()
            .w_full()
            .bg(theme::surface_ink())
            .text_color(theme::paper())
            .flex()
            .flex_col()
            .when_some(brand_strip, |hdr, strip| hdr.child(strip))
            .child(global_toolbar)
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
        if let Some((name, bytes)) = self.workbench.assets.pending_glb.take() {
            self.ensure_active_webview(window, cx);
            if let Some(hosted) = &self.model_webview {
                hosted.load_glb_bytes(&name, bytes, cx);
            }
        }
        self.sync_window_metrics(window, cx);
        self.sync_webview_airspace(cx);

        let fps = self.record_fps();
        let vp = window.viewport_size();
        let vw = f32::from(vp.width);
        let vh = f32::from(vp.height);
        let bg_element = self.bg_layer.render(vw, vh);
        let mask_opacity = (self.config.background_mask_opacity as f32 / 100.0).clamp(0.0, 1.0);

        let app_header = self.render_app_header(window, fps.is_some(), cx);
        let mod_detail_drawer = if !self.chrome_hidden && self.active_page == AppPage::Mods {
            render_mod_detail_overlay(self, cx)
        } else {
            None
        };
        let window_controls_overlay = (!window.is_fullscreen()).then(|| {
            let is_maximized = window.is_maximized();
            let chrome_hidden = self.chrome_hidden;
            div()
                .absolute()
                .top_0()
                .right_0()
                .w(px(276.0))
                .h(px(35.0))
                .flex()
                .items_center()
                .child(window_control_btn(
                    "win-toggle-chrome",
                    if chrome_hidden {
                        "custom/win-eye.svg"
                    } else {
                        "custom/win-eye-off.svg"
                    },
                    if chrome_hidden {
                        "显示界面（F9）"
                    } else {
                        "隐藏界面（F9）"
                    },
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.chrome_hidden = !this.chrome_hidden;
                        this.sync_webview_airspace(cx);
                        cx.notify();
                    }),
                ))
                .child(window_control_btn(
                    "win-open-bg",
                    "custom/win-image.svg",
                    "打开当前背景图文件（F10）",
                    false,
                    cx.listener(|this, _, _, _| {
                        this.open_current_background_file();
                    }),
                ))
                .child(window_control_btn(
                    "win-fullscreen",
                    "custom/win-fullscreen.svg",
                    "切换全屏（F11）",
                    false,
                    cx.listener(|_, _, window, _| {
                        window.toggle_fullscreen();
                    }),
                ))
                .child(window_control_btn(
                    "win-minimize",
                    "custom/win-minimize.svg",
                    "最小化",
                    false,
                    cx.listener(|this, _, window, _| {
                        this.bg_suspended = true;
                        if let Some(handle) = &this.bg_handle {
                            handle.set_suspended(true);
                        }
                        window.minimize_window();
                    }),
                ))
                .child(window_control_btn(
                    "win-maximize",
                    if is_maximized {
                        "custom/win-restore.svg"
                    } else {
                        "custom/win-maximize.svg"
                    },
                    if is_maximized { "还原" } else { "最大化" },
                    false,
                    cx.listener(|_, _, window, _| {
                        window.zoom_window();
                    }),
                ))
                .child(window_control_btn(
                    "win-close",
                    "custom/win-close.svg",
                    "关闭",
                    true,
                    cx.listener(|this, _, window, _| {
                        save_window_state(this.last_window_state);
                        window.remove_window();
                    }),
                ))
        });
        let active_modal = render_active_modal(self, cx);

        let sweep = self.progress_sweep_phase();
        let progress_overlay = self
            .busy_activity
            .clone()
            .map(|act| operation_progress_bar(act.message, act.percent, sweep));

        let toast_overlay = self.action_banner.clone().map(|banner| {
            let (icon_path, accent) = if banner.success {
                ("icons/circle-check.svg", theme::vermilion())
            } else {
                ("icons/circle-x.svg", theme::vermilion())
            };
            div()
                .id("toast-dismiss")
                .absolute()
                .right(px(20.0))
                .bottom(px(20.0))
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.action_banner = None;
                    cx.notify();
                }))
                .child(toast_card_view(
                    banner.success,
                    banner.message,
                    icon_path,
                    accent,
                ))
        });

        let content_area = match self.active_page {
            AppPage::Mods => render_mod_library_view(self, cx).into_any_element(),
            AppPage::Workbench => render_workbench_page(self, cx).into_any_element(),
            AppPage::GameBanana => render_gamebanana_page(self, cx).into_any_element(),
            AppPage::AyakaMods => render_ayakamods_page(self, cx).into_any_element(),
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
            // 原版墨黑半透明背景遮罩（与页面 --surface-paper 叠加呈现标志性暖灰纸质感）。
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
                        .child(app_header)
                        .child(
                            div()
                                .relative()
                                .flex_1()
                                .min_h_0()
                                .w_full()
                                .child(content_area)
                                .when_some(progress_overlay, |body, bar| {
                                    body.child(
                                        div().absolute().top_0().left_0().right_0().child(bar),
                                    )
                                }),
                        ),
                )
            })
            // 左上角 FPS 计数器（开启时即使隐藏界面也保持可见）。
            .when_some(fps, |root, value| {
                root.child(
                    div()
                        .absolute()
                        .top(px(2.0))
                        .left(px(4.0))
                        .w(px(60.0))
                        .px(px(8.0))
                        .py(px(4.0))
                        .rounded(px(4.0))
                        .bg(theme::cream())
                        .text_color(theme::ink())
                        .border_1()
                        .border_color(theme::ink())
                        .text_size(px(11.0))
                        .text_center()
                        .child(format!("{value} FPS")),
                )
            })
            .when_some(mod_detail_drawer, |root, drawer| root.child(drawer))
            .when_some(window_controls_overlay, |root, controls| {
                root.child(controls)
            })
            .when_some(toast_overlay, |root, toast| root.child(toast))
            .when_some(active_modal, |root, modal_el| root.child(modal_el))
    }
}

fn toolbar_divider() -> impl IntoElement + use<> {
    div()
        .w(px(1.0))
        .h(px(38.0))
        .mx(px(2.0))
        .bg(theme::rgb_with_alpha(0xd4ccbf, 0.6))
        .flex_shrink_0()
}

/// 主工具栏带 Lucide SVG 图标的导航按钮（不挂悬浮提示）。
fn render_toolbar_nav_svg(
    id: &'static str,
    icon_path: &'static str,
    label: &'static str,
    target: AppPage,
    active: AppPage,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<> {
    let is_active = target == active;
    div()
        .id(id)
        .h(px(40.0))
        .px(px(17.0))
        .rounded(px(6.0))
        .cursor_pointer()
        .bg(if is_active {
            theme::vermilion()
        } else {
            gpui::transparent_black()
        })
        .hover(move |style| {
            if is_active {
                style
            } else {
                style.bg(theme::nav_hover())
            }
        })
        .flex()
        .items_center()
        .justify_center()
        .gap(px(9.0))
        .text_size(px(17.0))
        .font_extrabold()
        .text_color(theme::paper())
        .on_click(cx.listener(move |this, _, window, cx| {
            this.switch_page(target, window, cx);
        }))
        .child(svg_icon(icon_path, 19.0, theme::paper()))
        .child(label)
}

/// 主工具栏带社区彩色 PNG 图标的导航按钮（GameBanana / AyakaMods，不挂悬浮提示）。
fn render_toolbar_nav_img(
    id: &'static str,
    image: Option<std::sync::Arc<gpui::RenderImage>>,
    label: &'static str,
    target: AppPage,
    active: AppPage,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<> {
    let is_active = target == active;
    div()
        .id(id)
        .h(px(40.0))
        .px(px(17.0))
        .rounded(px(6.0))
        .cursor_pointer()
        .bg(if is_active {
            theme::vermilion()
        } else {
            gpui::transparent_black()
        })
        .hover(move |style| {
            if is_active {
                style
            } else {
                style.bg(theme::nav_hover())
            }
        })
        .flex()
        .items_center()
        .justify_center()
        .gap(px(9.0))
        .text_size(px(17.0))
        .font_extrabold()
        .text_color(theme::paper())
        .on_click(cx.listener(move |this, _, window, cx| {
            this.switch_page(target, window, cx);
        }))
        .when_some(image, |btn, ico| {
            btn.child(img(ico).w(px(19.0)).h(px(19.0)))
        })
        .child(label)
}

/// 标题栏专用 6 键矢量控制按钮（46×35px，14×14 原版 SVG，严格仅此 6 键允许挂载 Tooltip）。
fn window_control_btn(
    id: &'static str,
    svg_path: &'static str,
    tooltip: &'static str,
    is_close: bool,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let tip = SharedString::from(tooltip);
    div()
        .id(id)
        .w(px(46.0))
        .h(px(35.0))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(move |style| {
            if is_close {
                style.bg(theme::vermilion())
            } else {
                style.bg(theme::window_control_hover())
            }
        })
        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
        .on_click(on_click)
        .child(svg_icon(svg_path, 14.0, theme::paper()))
}

/// 启动 ModStudio 桌面主窗口（自动恢复持久化尺寸与最大化态，并加载原版 NTEMM 主题色板）。
pub fn run_app(runtime: tokio::runtime::Handle) {
    let mut saved_state = load_window_state();
    // 自动化视觉回归时允许锁定 1280×800 与原版截图等尺寸对照。
    if std::env::var("MODSTUDIO_SMOKE_SIZE_1280").is_ok() {
        saved_state.width = 1280.0;
        saved_state.height = 800.0;
        saved_state.maximized = false;
    }

    gpui::application()
        .with_assets(ModStudioAssets)
        .run(move |cx| {
            gpui::init(cx);
            theme::apply_ntemm_theme(cx);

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
