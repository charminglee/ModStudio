//! 应用主壳持有窗口、导航、跨页任务和当前会话的页面缓存。

mod header;
mod navigation;
mod overlays;
mod shell;

use crate::WINDOW_TITLE;
pub use navigation::AppPage;
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::os::windows::process::CommandExt as _;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::component::input::InputEvent;
use gpui::{
    App, Bounds, Context, FocusHandle, Pixels, Subscription, Task, Window, WindowVisibility,
};
use modstudio_core::background_client::{
    BackgroundClientEvent, BackgroundClientHandle, spawn_background_client,
};
use modstudio_core::cache::{CacheKind, clear_cache, measure_cache_sizes};
use modstudio_core::config::{AppConfigData, AppConfigPatch, load_config, update_config};
use modstudio_core::logger::AppLogger;
use modstudio_core::window_state::{SavedWindowState, save_window_state};
use overlays::Overlay;
use smart_background_protocol::ViewportSize;
use tracing::warn;

use crate::assets::BrandImages;
use crate::avatar_cache::AvatarCache;
use crate::background::BackgroundLayerState;
use crate::hosted_webview::HostedWebView;
use crate::mod_actions::{ActionBanner, BusyActivity};
use crate::motion::{
    InteractionMotionBank, InteractionSample, MOTION_EXIT, MOTION_FAST, MOTION_NORMAL, MOTION_SLOW,
    MOTION_TOAST, MOTION_TOOLTIP_IN, MOTION_TOOLTIP_OUT, MotionCurve, NavHighlightState,
    OneShotTransition, PresenceTransition, ScalarTransition,
};
use crate::views::community::CommunityState;
use crate::views::logs::LogViewState;
use crate::views::mod_library::ModLibraryState;
use crate::views::modals::{ActiveModal, ModalState};
use crate::views::settings::{SettingsSection, SettingsViewState};
use crate::views::workbench::{WorkbenchState, WorkbenchSubTab};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const TOAST_AUTO_DISMISS: Duration = Duration::from_millis(4200);
const FPS_PUBLISH_INTERVAL: Duration = Duration::from_millis(250);

/// 标题栏 6 键悬浮提示内容与右对齐定位。
#[derive(Debug, Clone, Copy, PartialEq)]
struct TitlebarTooltip {
    key: &'static str,
    text: &'static str,
    right_offset: f32,
}

/// 顶栏主导航容器与各按钮布局几何采集表（供 240ms 高亮滑块精确对位）。
#[derive(Default)]
struct NavBoundsCollector {
    container: Option<Bounds<Pixels>>,
    items: HashMap<&'static str, Bounds<Pixels>>,
}

impl NavBoundsCollector {
    fn relative_rect(&self, key: &'static str) -> Option<(f32, f32, f32, f32)> {
        let base = self.container?;
        let item = *self.items.get(key)?;
        let x = f32::from(item.origin.x) - f32::from(base.origin.x);
        let y = f32::from(item.origin.y) - f32::from(base.origin.y);
        let w = f32::from(item.size.width);
        let h = f32::from(item.size.height);
        if w > 0.5 && h > 0.5 {
            Some((x, y, w, h))
        } else {
            None
        }
    }
}

/// ModStudio 应用根视图。
pub struct ModStudioApp {
    focus_handle: FocusHandle,
    overlay_focus: FocusHandle,
    return_focus: Option<FocusHandle>,
    top_overlay: Option<Overlay>,
    _subscriptions: Vec<Subscription>,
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
    pub(crate) active_page: AppPage,
    chrome_hidden: bool,
    window_visible: bool,
    window_active: bool,
    debug_overlay_enabled: bool,
    pub(crate) bg_connected: bool,
    bg_image_count: usize,
    bg_epoch: u64,
    pub(crate) bg_suspended: bool,
    pub(crate) bg_handle: Option<BackgroundClientHandle>,
    bg_service_process: Option<Child>,
    bg_service_launched_exe: Option<String>,
    bg_service_launch_gen: u64,
    bg_layer: BackgroundLayerState,
    resize_debounce_task: Option<Task<()>>,
    toast_dismiss_task: Option<Task<()>>,
    last_window_state: SavedWindowState,
    last_viewport: (u32, u32),
    pub(crate) ayakamods_webview: Option<HostedWebView>,
    pub(crate) model_webview: Option<HostedWebView>,
    webview_building: bool,
    file_dialog_open: bool,
    pub(crate) webview_error: Option<String>,
    last_webview_airspace: Option<(bool, bool)>,
    pub(crate) reduced_motion: bool,
    pub(crate) frame_now: Instant,
    pub(crate) interactions: InteractionMotionBank,
    anim_started_at: Instant,
    shell_enter: OneShotTransition,
    shell_opacity: ScalarTransition,
    mask_visibility: ScalarTransition,
    page_enter: OneShotTransition,
    header_nav_bounds: Rc<RefCell<NavBoundsCollector>>,
    header_nav_highlight: NavHighlightState,
    header_mod_actions: PresenceTransition<()>,
    header_mod_actions_width: ScalarTransition,
    titlebar_tooltip: PresenceTransition<TitlebarTooltip>,
    progress_presence: PresenceTransition<BusyActivity>,
    progress_percent_anim: ScalarTransition,
    toast_presence: PresenceTransition<ActionBanner>,
    toast_icon_enter: OneShotTransition,
    pub(crate) drag_overlay: PresenceTransition<()>,
    fps_force_env: bool,
    frame_times: VecDeque<Instant>,
    fps_last_publish: Instant,
    fps_display: Option<usize>,
}

impl ModStudioApp {
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        runtime: tokio::runtime::Handle,
        initial_window_state: SavedWindowState,
    ) -> Self {
        window.set_window_title(WINDOW_TITLE);
        gpui::base::apply_system_reduce_motion(cx);
        let reduced_motion = cx.reduce_motion();

        let config = if cfg!(test) {
            AppConfigData::default()
        } else {
            match load_config() {
                Ok(cfg) => {
                    AppLogger::global()
                        .info(format!("已加载配置文件：{}", cfg.config_path.display()));
                    cfg
                }
                Err(error) => {
                    AppLogger::global()
                        .error(format!("加载配置文件失败，将使用默认配置：{error:#}"));
                    AppConfigData::default()
                }
            }
        };

        let now = Instant::now();
        let focus_handle = cx.focus_handle();
        let brand_images = BrandImages::load();
        let avatars = AvatarCache::new();
        let mut mod_lib = ModLibraryState::new(&config, window, cx);
        let log_state = LogViewState::new(window, cx);
        let settings = SettingsViewState::new(&config, window, cx);
        let community = CommunityState::new(window, cx);
        let mut workbench = WorkbenchState::new(window, cx);
        let modal = ModalState::new(window, cx);
        let fps_force_env = std::env::var("NTEMM_FPS")
            .ok()
            .is_some_and(|v| matches!(v.trim(), "1" | "true" | "TRUE" | "yes"));

        // 供自动化视觉回归使用的初始测试页面定位（无参数时始终默认模组库）。
        let mut initial_page = AppPage::Mods;
        if !cfg!(test)
            && let Ok(smoke_page) = std::env::var("MODSTUDIO_SMOKE_PAGE")
        {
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
                    mod_lib.open_first_on_scan = true;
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

        // 订阅窗口可见性与激活状态，确保最小化／隐藏时零刷新且恢复时同步系统减少动态效果设置。
        let mut subscriptions = Vec::with_capacity(8);
        subscriptions.push(
            cx.observe_window_visibility(window, |this, visibility, _, cx| {
                let visible = matches!(visibility, WindowVisibility::Visible);
                if this.window_visible == visible {
                    return;
                }
                this.window_visible = visible;
                if !visible {
                    this.bg_suspended = true;
                    if let Some(handle) = &this.bg_handle {
                        handle.set_suspended(true);
                    }
                } else {
                    gpui::base::apply_system_reduce_motion(cx);
                    this.reduced_motion = cx.reduce_motion();
                    if this.bg_suspended {
                        this.bg_suspended = false;
                        if let Some(handle) = &this.bg_handle {
                            handle.set_suspended(false);
                        }
                    }
                    cx.notify();
                }
            }),
        );
        subscriptions.push(cx.observe_window_activation(window, |this, window, cx| {
            let active = window.is_window_active();
            this.window_active = active;
            if active {
                gpui::base::apply_system_reduce_motion(cx);
                this.reduced_motion = cx.reduce_motion();
                if this.bg_suspended {
                    this.bg_suspended = false;
                    if let Some(handle) = &this.bg_handle {
                        handle.set_suspended(false);
                    }
                }
                cx.notify();
            }
        }));

        let weak_app = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            let _ = weak_app.update(cx, |this, cx| {
                if this.active_page == AppPage::Settings {
                    this.flush_current_settings_section(window, cx);
                }
                save_window_state(this.last_window_state);
            });
            true
        });

        // 订阅各页面实时搜索框内容变化与焦点高亮（光标闪烁不触发重绘）。
        subscriptions.push(cx.subscribe(
            &mod_lib.search_input,
            |this, _, event: &InputEvent, cx| match event {
                InputEvent::Change => {
                    this.mod_lib.mark_filter_changed();
                    cx.notify();
                }
                InputEvent::Focus | InputEvent::Blur => {
                    this.interactions.set_focus(
                        "input-mod-search",
                        matches!(event, InputEvent::Focus),
                        Instant::now(),
                        this.reduced_motion,
                    );
                    cx.notify();
                }
                _ => {}
            },
        ));
        subscriptions.push(cx.subscribe(
            &log_state.search_input,
            |this, _, event: &InputEvent, cx| match event {
                InputEvent::Change => {
                    this.log_state.invalidate_cache();
                    cx.notify();
                }
                InputEvent::Focus | InputEvent::Blur => {
                    this.interactions.set_focus(
                        "input-log-search",
                        matches!(event, InputEvent::Focus),
                        Instant::now(),
                        this.reduced_motion,
                    );
                    cx.notify();
                }
                _ => {}
            },
        ));
        subscriptions.push(cx.subscribe(
            &community.search_input,
            |this, _, event: &InputEvent, cx| match event {
                InputEvent::Change => {
                    cx.notify();
                }
                InputEvent::Focus | InputEvent::Blur => {
                    this.interactions.set_focus(
                        "input-gb-search",
                        matches!(event, InputEvent::Focus),
                        Instant::now(),
                        this.reduced_motion,
                    );
                    cx.notify();
                }
                _ => {}
            },
        ));
        subscriptions.push(cx.subscribe(
            &workbench.assets.search_input,
            |this, _, event: &InputEvent, cx| match event {
                InputEvent::Change => {
                    this.wb_refresh_asset_query(cx);
                    cx.notify();
                }
                InputEvent::Focus | InputEvent::Blur => {
                    this.interactions.set_focus(
                        "input-wb-search",
                        matches!(event, InputEvent::Focus),
                        Instant::now(),
                        this.reduced_motion,
                    );
                    cx.notify();
                }
                _ => {}
            },
        ));
        subscriptions.push(cx.subscribe(
            &workbench.assets.code_find_input,
            |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            },
        ));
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

        let mut header_mod_actions = PresenceTransition::new(
            MOTION_FAST,
            MotionCurve::EaseOut,
            MOTION_FAST,
            MotionCurve::EaseIn,
        );
        let header_mod_actions_width = ScalarTransition::new(if initial_page == AppPage::Mods {
            1.0
        } else {
            0.0
        });
        if initial_page == AppPage::Mods {
            header_mod_actions.snap_present(());
        }

        let mut app = Self {
            focus_handle,
            overlay_focus: cx.focus_handle(),
            return_focus: None,
            top_overlay: None,
            _subscriptions: subscriptions,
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
            active_page: initial_page,
            chrome_hidden: false,
            window_visible: true,
            window_active: window.is_window_active(),
            debug_overlay_enabled: false,
            bg_connected: false,
            bg_image_count: 0,
            bg_epoch: 0,
            bg_suspended: false,
            bg_handle: None,
            bg_service_process: None,
            bg_service_launched_exe: None,
            bg_service_launch_gen: 0,
            bg_layer: BackgroundLayerState::default(),
            resize_debounce_task: None,
            toast_dismiss_task: None,
            last_window_state: initial_window_state,
            last_viewport: (init_w, init_h),
            ayakamods_webview: None,
            model_webview: None,
            webview_building: false,
            file_dialog_open: false,
            webview_error: None,
            last_webview_airspace: None,
            reduced_motion,
            frame_now: now,
            interactions: InteractionMotionBank::default(),
            anim_started_at: now,
            shell_enter: OneShotTransition::start(now, MOTION_SLOW, MotionCurve::EaseOut),
            shell_opacity: ScalarTransition::new(1.0),
            mask_visibility: ScalarTransition::new(1.0),
            page_enter: OneShotTransition::start(now, MOTION_SLOW, MotionCurve::MotionOut),
            header_nav_bounds: Rc::new(RefCell::new(NavBoundsCollector::default())),
            header_nav_highlight: NavHighlightState::new(),
            header_mod_actions,
            header_mod_actions_width,
            titlebar_tooltip: PresenceTransition::new(
                MOTION_TOOLTIP_IN,
                MotionCurve::MotionOut,
                MOTION_TOOLTIP_OUT,
                MotionCurve::EaseIn,
            ),
            progress_presence: PresenceTransition::new(
                MOTION_NORMAL,
                MotionCurve::MotionOut,
                MOTION_EXIT,
                MotionCurve::EaseIn,
            ),
            progress_percent_anim: ScalarTransition::new(0.0),
            toast_presence: PresenceTransition::new(
                MOTION_TOAST,
                MotionCurve::MotionOut,
                MOTION_NORMAL,
                MotionCurve::EaseIn,
            ),
            toast_icon_enter: OneShotTransition::settled(),
            drag_overlay: PresenceTransition::new(
                MOTION_FAST,
                MotionCurve::EaseOut,
                MOTION_EXIT,
                MotionCurve::EaseIn,
            ),
            fps_force_env,
            frame_times: VecDeque::with_capacity(128),
            fps_last_publish: now,
            fps_display: None,
        };

        if !cfg!(test) {
            app.start_services(window, cx);
        }
        app
    }

    fn start_services(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let initial_page = self.active_page;
        self.refresh_mod_library(None, cx);
        self.reconnect_background(cx);
        if initial_page == AppPage::GameBanana && std::env::var("MODSTUDIO_SMOKE_OFFLINE").is_err()
        {
            self.load_gamebanana_page(1, cx);
        }
        if initial_page == AppPage::AyakaMods {
            self.ensure_active_webview(window, cx);
        }
        if initial_page == AppPage::Settings {
            self.refresh_cache_sizes(cx);
        }
    }

    /// 采样指定交互控件的悬停／按压动画进度。
    pub(crate) fn interaction_sample(&self, key: &str) -> InteractionSample {
        self.interactions
            .sample(key, self.frame_now, self.reduced_motion)
    }

    /// 生成标准的悬停事件处理器，驱动 `InteractionMotionBank` 的 140ms/240ms 平滑过渡。
    pub(crate) fn bind_hover(
        cx: &mut Context<Self>,
        key: impl Into<String>,
    ) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
        let key = key.into();
        cx.listener(move |this, &hovered: &bool, _, cx| {
            this.interactions
                .set_hover(key.clone(), hovered, Instant::now(), this.reduced_motion);
            cx.notify();
        })
    }

    /// 生成标准的鼠标按下事件处理器，驱动 70ms `scale: 0.975` 按压反馈。
    pub(crate) fn bind_press_down(
        cx: &mut Context<Self>,
        key: impl Into<String>,
    ) -> impl Fn(&gpui::MouseDownEvent, &mut Window, &mut App) + 'static {
        let key = key.into();
        cx.listener(move |this, _: &gpui::MouseDownEvent, _, cx| {
            this.interactions
                .set_press(key.clone(), true, Instant::now(), this.reduced_motion);
            cx.notify();
        })
    }

    /// 生成标准的鼠标抬起事件处理器，驱动 140ms 按压弹回。
    pub(crate) fn bind_press_up(
        cx: &mut Context<Self>,
        key: impl Into<String>,
    ) -> impl Fn(&gpui::MouseUpEvent, &mut Window, &mut App) + 'static {
        let key = key.into();
        cx.listener(move |this, _: &gpui::MouseUpEvent, _, cx| {
            this.interactions
                .set_press(key.clone(), false, Instant::now(), this.reduced_motion);
            cx.notify();
        })
    }

    /// 异步刷新设置页展示的三类应用缓存占用体积。
    pub(crate) fn refresh_cache_sizes(&mut self, cx: &mut Context<Self>) {
        if self.modal.is_closing_locked() {
            return;
        }
        let request_id = self.settings.begin_cache_sizes_refresh();
        cx.notify();

        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let measured = runtime
                .spawn_blocking(measure_cache_sizes)
                .await
                .ok()
                .and_then(Result::ok);
            let _ = this.update(cx, |view, cx| {
                view.settings
                    .finish_cache_sizes_refresh(request_id, measured);
                cx.notify();
            });
        })
        .detach();
    }

    /// 打开清除缓存选择对话框（默认仅勾选图片缓存，并刷新各分项大小）。
    pub(crate) fn open_clear_cache_modal(&mut self, cx: &mut Context<Self>) {
        self.open_modal(
            ActiveModal::ClearCache {
                selection: vec![CacheKind::Image],
                clearing: false,
            },
            cx,
        );
        self.refresh_cache_sizes(cx);
    }

    /// 异步清理用户在清除缓存对话框中勾选的项目，完成后按原版语义关闭弹窗、弹出通知并刷新体积。
    pub(crate) fn start_clear_cache(&mut self, cx: &mut Context<Self>) {
        let selected = match self.modal.active_mut() {
            Some(ActiveModal::ClearCache {
                selection,
                clearing,
            }) => {
                if selection.is_empty() || *clearing {
                    return;
                }
                *clearing = true;
                selection.clone()
            }
            _ => return,
        };
        cx.notify();

        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let res = runtime.spawn_blocking(move || clear_cache(&selected)).await;
            let _ = this.update(cx, |view, cx| {
                if let Some(ActiveModal::ClearCache { clearing, .. }) = view.modal.active_mut() {
                    *clearing = false;
                }
                match res {
                    Ok(Ok(report)) => {
                        if report.cleared.contains(&CacheKind::Runtime) {
                            view.community.clear_download_marks();
                        }
                        if report.cleared.contains(&CacheKind::Image) {
                            view.community.clear_image_cache();
                        }
                        if report.cleared.contains(&CacheKind::Translation) {
                            view.community.clear_translation_cache();
                        }
                        if let Some(err_msg) = report.error_message() {
                            view.show_toast(false, format!("清除应用缓存失败：{err_msg}"), cx);
                            view.refresh_cache_sizes(cx);
                        } else {
                            view.close_modal(cx);
                            view.show_toast(true, "已清理选中的缓存项目", cx);
                        }
                    }
                    Ok(Err(error)) => {
                        view.show_toast(false, format!("清除应用缓存失败：{error:#}"), cx);
                        view.refresh_cache_sizes(cx);
                    }
                    Err(error) => {
                        view.show_toast(false, format!("清除应用缓存失败：{error}"), cx);
                        view.refresh_cache_sizes(cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn stop_managed_bg_service(&mut self) {
        self.bg_service_launch_gen = self.bg_service_launch_gen.wrapping_add(1);
        if let Some(mut child) = self.bg_service_process.take() {
            let _ = std::thread::Builder::new()
                .name("modstudio-bg-stop".to_string())
                .spawn(move || {
                    let _ = child.kill();
                    let _ = child.wait();
                });
        }
        self.bg_service_launched_exe = None;
    }

    fn ensure_bg_service_started(&mut self, exe: &str, cx: &mut Context<Self>) {
        if self.bg_service_launched_exe.as_deref() == Some(exe) {
            match self.bg_service_process.as_mut() {
                Some(child) => match child.try_wait() {
                    Ok(None) => return,
                    Ok(Some(_)) | Err(_) => {
                        self.bg_service_process = None;
                        self.bg_service_launched_exe = None;
                    }
                },
                None => return,
            }
        } else {
            self.stop_managed_bg_service();
        }

        let exe_path = Path::new(exe);
        if !exe_path.is_file() {
            AppLogger::global().warning(format!(
                "配置的 SmartBackground 程序不存在，无法自动启动：{exe}"
            ));
            return;
        }

        self.bg_service_launch_gen = self.bg_service_launch_gen.wrapping_add(1);
        let launch_gen = self.bg_service_launch_gen;
        self.bg_service_launched_exe = Some(exe.to_string());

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

        let exe_owned = exe.to_string();
        let runtime = self.runtime.clone();
        // 将 `CreateProcessW` 移至后台阻塞池，避免在 `AppCell` 借用期内被系统钩子或消息泵重入。
        cx.spawn(async move |this, cx| {
            let result = runtime.spawn_blocking(move || cmd.spawn()).await;
            let mut spawned_child = match result {
                Ok(Ok(child)) => Some(child),
                Ok(Err(error)) => {
                    AppLogger::global().warning(format!(
                        "自动启动 SmartBackground 背景服务失败（{exe_owned}）：{error}"
                    ));
                    None
                }
                Err(error) => {
                    AppLogger::global().warning(format!(
                        "自动启动 SmartBackground 背景服务任务异常（{exe_owned}）：{error}"
                    ));
                    None
                }
            };

            let updated = this.update(cx, |view, _| {
                if view.bg_service_launch_gen != launch_gen {
                    return;
                }
                if let Some(child) = spawned_child.take() {
                    AppLogger::global()
                        .info(format!("已自动启动 SmartBackground 背景服务：{exe_owned}"));
                    view.bg_service_process = Some(child);
                } else {
                    view.bg_service_launched_exe = None;
                }
            });
            if (updated.is_err() || spawned_child.is_some())
                && let Some(mut stale) = spawned_child
            {
                let _ = std::thread::Builder::new()
                    .name("modstudio-bg-stop".to_string())
                    .spawn(move || {
                        let _ = stale.kill();
                        let _ = stale.wait();
                    });
            }
        })
        .detach();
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
            AppLogger::global().info("未配置 SmartBackground 服务路径，主界面使用暖白底色");
            cx.notify();
            return;
        }

        self.ensure_bg_service_started(&exe, cx);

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
                    view.apply_background_event(event);
                    cx.notify();
                });
                if updated.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn apply_background_event(&mut self, event: BackgroundClientEvent) {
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
            }
            BackgroundClientEvent::Frame(frame) => {
                self.bg_connected = true;
                let _ = self
                    .bg_layer
                    .apply_frame(frame, Instant::now(), self.reduced_motion);
            }
        }
    }

    pub(crate) fn apply_config_patch(
        &mut self,
        patch: AppConfigPatch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let saving_layout = patch.split_layout.is_some();
        match update_config(patch) {
            Ok(next) => {
                if saving_layout {
                    AppLogger::global().info("工作台分栏布局已保存。");
                }
                self.apply_saved_config(next, window, cx);
            }
            Err(error) => {
                self.settings.sync_from_config(&self.config, window, cx);
                let message = format!("更新配置失败：{error:#}");
                AppLogger::global().error(&message);
                self.show_toast(false, message, cx);
            }
        }
    }

    pub(crate) fn apply_saved_config(
        &mut self,
        next: AppConfigData,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let before = std::mem::replace(&mut self.config, next);
        self.settings.sync_from_config(&self.config, window, cx);
        let game_changed = before.game_directory != self.config.game_directory
            || before.mods_directory != self.config.mods_directory;
        if game_changed || before.backups_directory != self.config.backups_directory {
            self.reset_mod_library(cx);
        }
        if game_changed
            || before.workbench_mapping != self.config.workbench_mapping
            || before.workbench_aes_key != self.config.workbench_aes_key
        {
            self.workbench.assets.invalidate_index();
            self.sync_webview_airspace(cx);
        }
        if before.bg_service_exe != self.config.bg_service_exe {
            self.reconnect_background(cx);
        }
        cx.notify();
    }

    pub(crate) fn ensure_active_webview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.webview_building || self.webview_error.is_some() {
            return;
        }

        let target = if self.active_page == AppPage::AyakaMods
            && self.ayakamods_webview.is_none()
            && std::env::var("MODSTUDIO_SMOKE_OFFLINE").is_err()
        {
            Some(true)
        } else if self.active_page == AppPage::Workbench
            && self.workbench.should_show_model_webview()
            && self.model_webview.is_none()
        {
            Some(false)
        } else {
            None
        };

        let Some(is_ayaka) = target else {
            return;
        };

        let label = if is_ayaka { "AyakaMods" } else { "离线 3D" };
        let prepared = if is_ayaka {
            HostedWebView::prepare_ayakamods(window, self.community.ayaka_download_tx.clone())
        } else {
            HostedWebView::prepare_offline_model_viewer(window)
        };

        let pending = match prepared {
            Ok(pending) => pending,
            Err(error) => {
                warn!("准备 {label} WebView2 失败：{error:#}");
                AppLogger::global().error(format!("准备 {label} WebView2 失败：{error:#}"));
                self.webview_error = Some(format!("{error:#}"));
                return;
            }
        };

        self.webview_building = true;
        let weak_app = cx.weak_entity();
        // 延迟到下一个前景任务轮次（此时 GPUI 不持有任何 `AppCell`／`Window` 借用）再执行
        // `wry::WebViewBuilder::build_as_child`，避免 WebView2 同步消息泵重入 GPUI 触发双重借用崩溃。
        window
            .spawn(cx, async move |cx| {
                let build_result = pending.build_raw();
                let _ = cx.update(|window, cx| {
                    let _ = weak_app.update(cx, |view, cx| {
                        view.webview_building = false;
                        match build_result {
                            Ok(built) => {
                                let hosted = built.attach(window, cx);
                                if is_ayaka {
                                    view.ayakamods_webview = Some(hosted);
                                } else {
                                    if let Some((name, bytes)) =
                                        view.workbench.assets.pending_glb.take()
                                    {
                                        hosted.load_glb_bytes(&name, bytes, cx);
                                    }
                                    view.model_webview = Some(hosted);
                                }
                                view.webview_error = None;
                                view.last_webview_airspace = None;
                                view.sync_webview_airspace(cx);
                                cx.notify();
                                // 若初始化期间切换到另一个需要 WebView2 的页面，顺延初始化该页面。
                                view.ensure_active_webview(window, cx);
                            }
                            Err(error) => {
                                warn!("创建 {label} WebView2 失败：{error:#}");
                                AppLogger::global()
                                    .error(format!("创建 {label} WebView2 失败：{error:#}"));
                                view.webview_error = Some(format!("{error:#}"));
                                cx.notify();
                            }
                        }
                    });
                });
            })
            .detach();
    }

    pub(crate) fn sync_webview_airspace(&mut self, cx: &mut Context<Self>) {
        let modal_blocking = self.modal.is_mounted();
        let drawer_blocking = self.community.is_drawer_mounted();
        let drag_blocking = self.drag_overlay.is_mounted();
        let show_ayaka = !self.chrome_hidden
            && !modal_blocking
            && !drawer_blocking
            && !drag_blocking
            && self.active_page == AppPage::AyakaMods;
        let show_model = !self.chrome_hidden
            && !modal_blocking
            && !drag_blocking
            && self.active_page == AppPage::Workbench
            && self.workbench.should_show_model_webview();

        if self.last_webview_airspace == Some((show_ayaka, show_model)) {
            return;
        }
        self.last_webview_airspace = Some((show_ayaka, show_model));

        if let Some(hosted) = &self.ayakamods_webview {
            hosted.sync_visibility(show_ayaka, cx);
        }
        if let Some(hosted) = &self.model_webview {
            hosted.sync_visibility(show_model, cx);
        }
    }

    /// 在独立 STA 线程中异步弹出系统文件／目录选择器，避免 Win32 模态消息循环重入 GPUI `AppCell`。
    pub(crate) fn run_file_dialog<T, Fut, F>(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        dialog_future: Fut,
        on_picked: F,
    ) where
        T: 'static,
        Fut: std::future::Future<Output = Option<T>> + 'static,
        F: FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    {
        if self.file_dialog_open {
            return;
        }
        self.file_dialog_open = true;
        let weak_app = cx.weak_entity();
        window
            .spawn(cx, async move |cx| {
                let picked = dialog_future.await;
                let _ = cx.update(|window, cx| {
                    let _ = weak_app.update(cx, |view, cx| {
                        view.file_dialog_open = false;
                        if let Some(value) = picked {
                            on_picked(view, value, window, cx);
                        }
                    });
                });
            })
            .detach();
    }
}
