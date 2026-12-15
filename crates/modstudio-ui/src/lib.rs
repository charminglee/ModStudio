//! ModStudio 桌面主壳：1:1 复刻原版双层无边框顶栏（35px 品牌条＋6 键矢量按钮＋64px 六项主导航与城市天际线启动按钮）、
//! 策略 A 900ms 交叉淡化背景、墨黑背景遮罩、右下角 Toast 与全套业务工作区。
//!
//! 渲染与动效调度完全采用按需 vsync 帧驱动（无动画时零重绘、零空转），并将城市天际线与加载旋转图标交由
//! GPUI Scene 级 `TimedTransformation` 零布局开销推进。

extern crate gpui_kit as gpui;

#[cfg(test)]
mod overlay_tests;

pub mod assets;
pub mod avatar_cache;
pub mod background;
pub mod graphics;
pub mod hosted_webview;
pub mod mod_actions;
pub mod motion;
pub mod theme;
pub mod views;

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::os::windows::process::CommandExt as _;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::component::StyledExt as _;
use gpui::component::TitleBar;
use gpui::component::input::InputEvent;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    App, AppContext as _, Bounds, Context, DragMoveEvent, ExternalPaths, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton, ParentElement as _, Pixels,
    Render, StatefulInteractiveElement as _, Styled as _, Subscription, Task, TaskExt as _,
    Transformation, Window, WindowBounds, WindowControlArea, WindowOptions, WindowVisibility,
    canvas, div, img, px, size,
};
use modstudio_core::background_client::{
    BackgroundClientEvent, BackgroundClientHandle, spawn_background_client,
};
use modstudio_core::cache::{CacheKind, clear_cache, measure_cache_sizes};
use modstudio_core::config::{AppConfigData, AppConfigPatch, load_config, update_config};
use modstudio_core::logger::AppLogger;
use modstudio_core::window_state::{
    MIN_WINDOW_HEIGHT, MIN_WINDOW_WIDTH, SavedWindowState, load_window_state, save_window_state,
};
use smallvec::SmallVec;
use smart_background_protocol::ViewportSize;
use tracing::warn;

use crate::assets::{BrandImages, ModStudioAssets, svg_icon, svg_icon_transformed};
use crate::avatar_cache::AvatarCache;
use crate::background::BackgroundLayerState;
use crate::graphics::{
    brand_barcode, brand_slash, launch_city_svg, operation_progress_bar, titlebar_tooltip_bubble,
    toast_card_view,
};
use crate::hosted_webview::{HostedWebView, InterceptedDownload};
use crate::mod_actions::{ActionBanner, BusyActivity};
use crate::motion::{
    InteractionMotionBank, InteractionSample, MOTION_EXIT, MOTION_FAST, MOTION_NORMAL, MOTION_SLOW,
    MOTION_TOAST, MOTION_TOAST_ICON, MOTION_TOOLTIP_IN, MOTION_TOOLTIP_OUT, MotionCurve,
    NavHighlightState, OneShotTransition, PresenceTransition, ScalarTransition, clamp_opacity,
};
use crate::views::community::{
    CommunityState, render_ayakamods_page, render_download_drawer, render_gamebanana_page,
};
use crate::views::logs::{LogViewState, render_logs_view};
use crate::views::mod_library::{
    ModLibraryState, render_batch_menu_overlay, render_mod_context_menu_overlay,
    render_mod_detail_overlay, render_mod_library_view, render_more_menu_overlay,
};
use crate::views::modals::{ActiveModal, ModalState, render_active_modal};
use crate::views::settings::{
    SettingsSection, SettingsViewState, render_group_picker, render_settings_view,
};
use crate::views::workbench::{WorkbenchState, WorkbenchSubTab, render_workbench_page};

/// 供 Win32 单实例锁唤醒定位使用的主窗口标题。
pub const WINDOW_TITLE: &str = "Mod Studio";

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const AMBIENT_GLOW_INTERVAL: Duration = Duration::from_millis(66);
const TOAST_AUTO_DISMISS: Duration = Duration::from_millis(4200);
const FPS_PUBLISH_INTERVAL: Duration = Duration::from_millis(250);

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

impl AppPage {
    const fn nav_key(self) -> &'static str {
        match self {
            Self::Mods => "nav-mods",
            Self::Workbench => "nav-wb",
            Self::GameBanana => "nav-gb",
            Self::AyakaMods => "nav-ayaka",
            Self::Logs => "nav-logs",
            Self::Settings => "nav-set",
        }
    }
}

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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Overlay {
    ModDetail,
    MoreMenu,
    BatchMenu,
    ContextMenu,
    GroupPicker,
    Downloads,
    Drag,
    Modal,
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
    active_page: AppPage,
    chrome_hidden: bool,
    window_visible: bool,
    window_active: bool,
    debug_overlay_enabled: bool,
    bg_connected: bool,
    bg_image_count: usize,
    bg_epoch: u64,
    pub(crate) bg_suspended: bool,
    pub(crate) bg_handle: Option<BackgroundClientHandle>,
    bg_service_process: Option<Child>,
    bg_service_launched_exe: Option<String>,
    bg_service_launch_gen: u64,
    bg_layer: BackgroundLayerState,
    resize_debounce_task: Option<Task<()>>,
    ambient_glow_task: Option<Task<()>>,
    toast_dismiss_task: Option<Task<()>>,
    last_window_state: SavedWindowState,
    last_viewport: (u32, u32),
    pub(crate) ayakamods_webview: Option<HostedWebView>,
    ayaka_download_tx: tokio::sync::mpsc::UnboundedSender<InterceptedDownload>,
    pending_ayaka_downloads: VecDeque<InterceptedDownload>,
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
    mask_opacity_anim: ScalarTransition,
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
    drag_overlay: PresenceTransition<()>,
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
                    this.ambient_glow_task = None;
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
            } else {
                this.ambient_glow_task = None;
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
        subscriptions.push(
            cx.subscribe(&modal.text_input, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Focus | InputEvent::Blur) {
                    this.interactions.set_focus(
                        "input-modal-text",
                        matches!(event, InputEvent::Focus),
                        Instant::now(),
                        this.reduced_motion,
                    );
                    cx.notify();
                }
            }),
        );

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
                    view.pending_ayaka_downloads.push_back(download);
                    cx.notify();
                });
                if updated.is_err() {
                    break;
                }
            }
        })
        .detach();

        let initial_mask_opacity = (config.background_mask_opacity as f32 / 100.0).clamp(0.0, 1.0);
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
            ambient_glow_task: None,
            toast_dismiss_task: None,
            last_window_state: initial_window_state,
            last_viewport: (init_w, init_h),
            ayakamods_webview: None,
            ayaka_download_tx,
            pending_ayaka_downloads: VecDeque::new(),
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
            mask_opacity_anim: ScalarTransition::new(initial_mask_opacity),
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

    /// 角色 4 色边框 6 秒呼吸循环相位 `[0.0, 1.0)`。
    pub(crate) fn character_color_phase(&self) -> f32 {
        if self.reduced_motion {
            return 0.0;
        }
        (self
            .frame_now
            .saturating_duration_since(self.anim_started_at)
            .as_secs_f32()
            / 6.0)
            .rem_euclid(1.0)
    }

    /// 顶栏不定进度条 1.4 秒扫光相位 `[0.0, 1.0)`。
    fn progress_sweep_phase(&self) -> f32 {
        if self.reduced_motion {
            return 0.0;
        }
        (self
            .frame_now
            .saturating_duration_since(self.anim_started_at)
            .as_secs_f32()
            / 1.4)
            .rem_euclid(1.0)
    }

    /// 主页面切入进度（`0.0..=1.0`，用于 360ms 内容区与侧栏入场动效）。
    pub(crate) fn page_enter_progress(&self) -> f32 {
        self.page_enter
            .sample(self.frame_now, Duration::ZERO, self.reduced_motion)
            .0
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

    /// 显示右下角 Toast 通知（360ms 滑入＋280ms 图标弹入，4.2s 后自动柔和退场）。
    pub(crate) fn show_toast(
        &mut self,
        success: bool,
        message: impl Into<String>,
        cx: &mut Context<Self>,
    ) {
        let now = Instant::now();
        let banner = ActionBanner {
            success,
            message: message.into(),
        };
        self.toast_presence.reopen(banner, now, self.reduced_motion);
        self.toast_icon_enter =
            OneShotTransition::start(now, MOTION_TOAST_ICON, MotionCurve::MotionSettle);
        self.toast_dismiss_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(TOAST_AUTO_DISMISS).await;
            let _ = this.update(cx, |view, cx| {
                view.dismiss_toast(cx);
            });
        }));
        cx.notify();
    }

    /// 柔和关闭当前 Toast 通知。
    pub(crate) fn dismiss_toast(&mut self, cx: &mut Context<Self>) {
        self.toast_dismiss_task = None;
        self.toast_presence
            .close(Instant::now(), self.reduced_motion);
        cx.notify();
    }

    /// 更新顶栏后台操作进度条状态（带 240ms 入场／160ms 退场与确定进度平滑宽度）。
    pub(crate) fn set_busy_activity(
        &mut self,
        activity: Option<BusyActivity>,
        cx: &mut Context<Self>,
    ) {
        let now = Instant::now();
        match activity {
            Some(act) => {
                if let Some(pct) = act.percent {
                    let target = pct.min(100) as f32;
                    if self
                        .busy_activity
                        .as_ref()
                        .and_then(|b| b.percent)
                        .is_none()
                    {
                        self.progress_percent_anim.snap(target);
                    } else {
                        self.progress_percent_anim.set_target(
                            target,
                            MOTION_FAST,
                            MotionCurve::Linear,
                            now,
                            self.reduced_motion,
                        );
                    }
                }
                self.busy_activity = Some(act.clone());
                self.progress_presence.open(act, now, self.reduced_motion);
            }
            None => {
                self.busy_activity = None;
                self.progress_presence.close(now, self.reduced_motion);
            }
        }
        cx.notify();
    }

    /// 打开无需预设文本的模态对话框（触发 280ms 弹入动画）。
    pub(crate) fn open_modal(&mut self, modal: ActiveModal, cx: &mut Context<Self>) {
        self.modal.open(modal, Instant::now(), self.reduced_motion);
        self.sync_webview_airspace(cx);
        cx.notify();
    }

    /// 打开带预设输入文本的模态对话框（触发 280ms 弹入动画）。
    pub(crate) fn open_modal_with_text(
        &mut self,
        modal: ActiveModal,
        initial_text: impl Into<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.modal.open_with_text(
            modal,
            initial_text,
            Instant::now(),
            self.reduced_motion,
            window,
            cx,
        );
        self.sync_webview_airspace(cx);
        cx.notify();
    }

    /// 关闭当前模态对话框（播放 160ms 退场动画并同步 WebView 遮罩）。
    pub(crate) fn close_modal(&mut self, cx: &mut Context<Self>) {
        if self.modal.is_closing_locked() {
            return;
        }
        let was_clear_cache = self.modal.is_clear_cache_open();
        self.modal.close(Instant::now(), self.reduced_motion);
        self.sync_webview_airspace(cx);
        if was_clear_cache
            && self.active_page == AppPage::Settings
            && self.settings.section == SettingsSection::General
        {
            self.refresh_cache_sizes(cx);
        }
        cx.notify();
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

    /// 切换 F9 界面显隐（240ms 外壳平滑淡入／淡出＋360ms 背景遮罩过渡）。
    pub(crate) fn set_chrome_hidden(&mut self, hidden: bool, cx: &mut Context<Self>) {
        if self.chrome_hidden == hidden {
            return;
        }
        let now = Instant::now();
        self.chrome_hidden = hidden;
        self.shell_opacity.set_target(
            if hidden { 0.0 } else { 1.0 },
            MOTION_NORMAL,
            MotionCurve::Ease,
            now,
            self.reduced_motion,
        );
        let mask_target = if hidden {
            0.0
        } else {
            (self.config.background_mask_opacity as f32 / 100.0).clamp(0.0, 1.0)
        };
        self.mask_opacity_anim.set_target(
            mask_target,
            MOTION_SLOW,
            MotionCurve::Ease,
            now,
            self.reduced_motion,
        );
        self.sync_webview_airspace(cx);
        cx.notify();
    }

    /// 平滑更新背景遮罩不透明度（对应原版 `.background-mask { transition: opacity 360ms ease }`）。
    pub(crate) fn sync_mask_opacity_target(&mut self, now: Instant) {
        let target = if self.chrome_hidden {
            0.0
        } else {
            (self.config.background_mask_opacity as f32 / 100.0).clamp(0.0, 1.0)
        };
        if (self.mask_opacity_anim.target() - target).abs() > 1e-4 {
            self.mask_opacity_anim.set_target(
                target,
                MOTION_SLOW,
                MotionCurve::Ease,
                now,
                self.reduced_motion,
            );
        }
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
        match update_config(patch) {
            Ok(next) => self.apply_saved_config(next, window, cx),
            Err(error) => {
                self.settings.sync_from_config(&self.config, window, cx);
                let message = format!("更新配置失败：{error:#}");
                AppLogger::global().error(&message);
                self.show_toast(false, message, cx);
            }
        }
    }

    fn apply_saved_config(
        &mut self,
        next: AppConfigData,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let before = std::mem::replace(&mut self.config, next);
        self.settings.sync_from_config(&self.config, window, cx);
        self.sync_mask_opacity_target(Instant::now());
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

    fn sync_window_metrics(&mut self, window: &Window, cx: &mut Context<Self>) {
        let vp = window.viewport_size();
        let w = f32::from(vp.width).round().max(1.0) as u32;
        let h = f32::from(vp.height).round().max(1.0) as u32;
        let maximized = window.is_maximized();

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
            HostedWebView::prepare_ayakamods(window, self.ayaka_download_tx.clone())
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

    fn switch_page(&mut self, page: AppPage, window: &mut Window, cx: &mut Context<Self>) {
        if self.active_page == page {
            return;
        }
        if self.active_page == AppPage::Settings {
            self.flush_current_settings_section(window, cx);
        }
        let now = Instant::now();
        self.active_page = page;
        self.page_enter = OneShotTransition::start(now, MOTION_SLOW, MotionCurve::MotionOut);
        if page == AppPage::Mods {
            self.header_mod_actions.open((), now, self.reduced_motion);
            self.header_mod_actions_width.set_target(
                1.0,
                MOTION_FAST,
                MotionCurve::MotionOut,
                now,
                self.reduced_motion,
            );
            self.mod_lib.trigger_entry_motion(now, self.reduced_motion);
        } else {
            self.header_mod_actions.close(now, self.reduced_motion);
            self.header_mod_actions_width.set_target(
                0.0,
                MOTION_FAST,
                MotionCurve::MotionOut,
                now,
                self.reduced_motion,
            );
            self.mod_lib.close_context_menu(now, self.reduced_motion);
            self.mod_lib
                .close_batch_invalid_menu(now, self.reduced_motion);
        }
        if page == AppPage::Settings {
            if self.settings.section == SettingsSection::General {
                self.refresh_cache_sizes(cx);
            } else if self.settings.section == SettingsSection::Advanced {
                self.settings.refresh_ini_text(window, cx);
            }
            self.settings.trigger_entry_motion(now, self.reduced_motion);
        } else if page == AppPage::Workbench {
            self.workbench.assets.snapshots =
                modstudio_workbench::assets::list_snapshots(&self.config);
            self.workbench
                .trigger_entry_motion(now, self.reduced_motion);
        } else if page == AppPage::GameBanana && !self.community.loaded_once {
            self.load_gamebanana_page(1, cx);
        }
        if (page == AppPage::AyakaMods && self.ayakamods_webview.is_none())
            || (page == AppPage::Workbench && self.model_webview.is_none())
        {
            self.webview_error = None;
        }
        self.ensure_active_webview(window, cx);
        self.sync_webview_airspace(cx);
        cx.notify();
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

    fn release_presses(&mut self, _: &gpui::MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self
            .interactions
            .release_all_press(Instant::now(), self.reduced_motion)
        {
            cx.notify();
        }
    }

    fn handle_file_drop(
        &mut self,
        paths: &ExternalPaths,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.top_overlay.is_some_and(|layer| layer != Overlay::Drag) {
            return;
        }
        if self.drag_overlay.is_open() {
            self.drag_overlay.close(Instant::now(), self.reduced_motion);
            self.sync_webview_airspace(cx);
            cx.notify();
        }
        self.enqueue_imports(paths.paths().to_vec(), window, cx);
    }

    fn open_current_background_file(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.bg_layer.current_path().cloned() else {
            self.show_toast(false, "当前没有可打开的背景图。", cx);
            return;
        };
        if !path.is_file() {
            let msg = format!("当前背景图文件不存在：{}", path.display());
            AppLogger::global().warning(msg.clone());
            self.show_toast(false, msg, cx);
            return;
        }
        open_path_detached(path);
    }

    fn sync_overlay_focus(
        &mut self,
        top: Option<Overlay>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.top_overlay.is_none() && top.is_some() {
            self.return_focus = window.focused(cx);
            window.release_pointer();
        }
        if let Some(layer) = top {
            if self.top_overlay != top || !self.overlay_focus.contains_focused(window, cx) {
                if layer == Overlay::Modal && self.modal.is_open() && self.modal.has_text_input() {
                    window.focus(&self.modal.text_input.focus_handle(cx), cx);
                } else {
                    window.focus(&self.overlay_focus, cx);
                }
            }
        } else if self.top_overlay.is_some() {
            window.focus(
                self.return_focus
                    .take()
                    .as_ref()
                    .unwrap_or(&self.focus_handle),
                cx,
            );
        }
        self.top_overlay = top;
    }

    fn dismiss_overlay(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        let reduced = self.reduced_motion;
        match self.top_overlay {
            Some(Overlay::Modal) => self.close_modal(cx),
            Some(Overlay::Downloads) => {
                self.community.close_drawer(now, reduced);
                self.sync_webview_airspace(cx);
            }
            Some(Overlay::GroupPicker) => self.settings.group_picker_open = false,
            Some(Overlay::ContextMenu) => self.mod_lib.close_context_menu(now, reduced),
            Some(Overlay::BatchMenu) => self.mod_lib.close_batch_invalid_menu(now, reduced),
            Some(Overlay::MoreMenu) => self.mod_lib.close_detail_more(now, reduced),
            Some(Overlay::ModDetail) => self.mod_lib.close_detail(now, reduced),
            _ => return,
        }
        cx.notify();
    }

    fn capture_overlay_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event.keystroke.key.as_str() {
            "escape" => self.dismiss_overlay(cx),
            "tab" => {
                let mut first = None;
                loop {
                    if event.keystroke.modifiers.shift {
                        window.focus_prev(cx);
                    } else {
                        window.focus_next(cx);
                    }
                    if self.overlay_focus.contains_focused(window, cx) {
                        break;
                    }
                    let focus = window.focused(cx);
                    if focus.is_none() || first == focus {
                        window.focus(&self.overlay_focus, cx);
                        break;
                    }
                    if first.is_none() {
                        first = focus;
                    }
                }
            }
            _ => return,
        }
        window.prevent_default();
        cx.stop_propagation();
    }

    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event.keystroke.key.as_str() {
            "f9" => {
                self.set_chrome_hidden(!self.chrome_hidden, cx);
            }
            "f10" => {
                self.open_current_background_file(cx);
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
            "down" => {
                if let Some(handle) = &self.bg_handle {
                    handle.next_background();
                }
            }
            _ => {}
        }
    }

    fn fps_counter_active(&self) -> bool {
        self.config.fps_counter_enabled || self.fps_force_env
    }

    fn record_fps(&mut self, now: Instant) -> Option<usize> {
        if !self.fps_counter_active() {
            self.frame_times.clear();
            self.fps_display = None;
            return None;
        }
        self.frame_times.push_back(now);
        while let Some(front) = self.frame_times.front() {
            if now.saturating_duration_since(*front) > Duration::from_secs(1) {
                self.frame_times.pop_front();
            } else {
                break;
            }
        }
        if self.fps_display.is_none()
            || now.saturating_duration_since(self.fps_last_publish) >= FPS_PUBLISH_INTERVAL
        {
            self.fps_last_publish = now;
            self.fps_display = Some(self.frame_times.len());
        }
        self.fps_display
    }

    /// 推进全部瞬态／交互过渡动画，返回是否需要下一帧 vsync 刷新（全部完成后自动返回 `false` 停止调度）。
    fn advance_fast_motion(&mut self, now: Instant) -> bool {
        let reduced = self.reduced_motion;
        let mut active = false;
        active |= self.bg_layer.tick_fade(now, reduced);
        active |= self.shell_enter.advance(now, reduced);
        active |= self.shell_opacity.advance(now, reduced);
        active |= self.mask_opacity_anim.advance(now, reduced);
        active |= self.page_enter.advance(now, reduced);
        active |= self.interactions.advance(now, reduced);
        active |= self.header_nav_highlight.advance(now, reduced);
        active |= self.header_mod_actions.advance(now, reduced);
        active |= self.header_mod_actions_width.advance(now, reduced);
        active |= self.titlebar_tooltip.advance(now, reduced);
        active |= self.progress_presence.advance(now, reduced);
        active |= self.progress_percent_anim.advance(now, reduced);
        active |= self.toast_presence.advance(now, reduced);
        active |= self.toast_icon_enter.advance(now, reduced);
        active |= self.drag_overlay.advance(now, reduced);
        active |= self.modal.advance_motion(now, reduced);
        active |= self.mod_lib.advance_motion(now, reduced);
        active |= self.community.advance_motion(now, reduced);
        active |= self.settings.advance_motion(now, reduced);
        active |= self.workbench.advance_motion(now, reduced);
        active |= self.log_state.advance_motion(now, reduced);

        // 不定进度条扫光仅在实际显示且非减少动态效果时推进。
        if !reduced
            && self.window_visible
            && !self.chrome_hidden
            && self
                .progress_presence
                .value()
                .is_some_and(|act| act.percent.is_none())
        {
            active = true;
        }
        active
    }

    /// 是否需要低频驱动模组库当前选中角色的 6 秒呼吸边框。
    fn needs_ambient_character_glow(&self) -> bool {
        !self.reduced_motion
            && self.window_visible
            && self.window_active
            && !self.chrome_hidden
            && self.active_page == AppPage::Mods
            && self.mod_lib.has_selected_character_palette()
    }

    /// 按需启停角色 6 秒呼吸边框的低频调度器；无可见角色边框、切页、失焦或有高速帧驱动时自动取消。
    fn sync_ambient_glow_ticker(&mut self, has_fast_motion: bool, cx: &mut Context<Self>) {
        if has_fast_motion || self.fps_counter_active() || !self.needs_ambient_character_glow() {
            self.ambient_glow_task = None;
            return;
        }
        if self.ambient_glow_task.is_some() {
            return;
        }
        self.ambient_glow_task = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(AMBIENT_GLOW_INTERVAL).await;
                let keep_going = this
                    .update(cx, |view, cx| {
                        if !view.needs_ambient_character_glow() {
                            view.ambient_glow_task = None;
                            return false;
                        }
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
        }));
    }

    /// 1:1 复刻原版双层无边框顶栏（`app-header`）：
    /// - 第 1 层 `brand-strip`（35px）：`Mod Studio` 字标 ＋ 朱红斜杠 ＋ 80×20 条形码 ＋ 右侧 6 键矢量图标；
    /// - 第 2 层 `global-toolbar`（64px）：6 个平级带图标主导航（含 240ms 朱红高亮滑块）＋ 模组库专属导入／打包按钮（140ms 收展淡入淡出）＋ 零重绘城市天际线 `启动游戏` 按钮。
    fn render_app_header(
        &mut self,
        window: &Window,
        has_fps: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let is_fullscreen = window.is_fullscreen();
        let active_page = self.active_page;
        let busy = self.busy_activity.is_some();
        let has_game_path = !self.config.game_directory.trim().is_empty();
        let now = self.frame_now;
        let reduced = self.reduced_motion;

        // 将测得的顶栏导航按钮几何同步到 240ms 滑块状态机。
        let active_rect = self
            .header_nav_bounds
            .borrow()
            .relative_rect(active_page.nav_key());
        self.header_nav_highlight.sync_target(
            Some(active_page.nav_key()),
            active_rect,
            now,
            reduced,
        );
        let nav_highlight_rect = self.header_nav_highlight.sample(now, reduced);
        let has_highlight_slider = nav_highlight_rect.is_some();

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
                                .mr(px(4.0))
                                .text_size(px(18.0))
                                .line_height(px(18.0))
                                .font_black()
                                .text_color(theme::paper())
                                .child("Mod Studio"),
                        )
                        .child(brand_slash())
                        .child(brand_barcode())
                        .child(div().flex_1().h_full()),
                )
                .child(div().w(px(276.0)).h(px(35.0)).flex_shrink_0())
        });

        let nav_bounds = Rc::clone(&self.header_nav_bounds);
        let nav_mods = render_toolbar_nav_svg(
            "nav-mods",
            "icons/package.svg",
            "模组库",
            AppPage::Mods,
            active_page,
            has_highlight_slider,
            self.interaction_sample("nav-mods"),
            reduced,
            Rc::clone(&nav_bounds),
            cx,
        );
        let nav_wb = render_toolbar_nav_svg(
            "nav-wb",
            "icons/wrench.svg",
            "工作台",
            AppPage::Workbench,
            active_page,
            has_highlight_slider,
            self.interaction_sample("nav-wb"),
            reduced,
            Rc::clone(&nav_bounds),
            cx,
        );
        let nav_gb = render_toolbar_nav_img(
            "nav-gb",
            self.brand_images.gamebanana_icon.clone(),
            "GameBanana",
            AppPage::GameBanana,
            active_page,
            has_highlight_slider,
            self.interaction_sample("nav-gb"),
            reduced,
            Rc::clone(&nav_bounds),
            cx,
        );
        let nav_ayaka = render_toolbar_nav_img(
            "nav-ayaka",
            self.brand_images.ayakamods_icon.clone(),
            "AyakaMods",
            AppPage::AyakaMods,
            active_page,
            has_highlight_slider,
            self.interaction_sample("nav-ayaka"),
            reduced,
            Rc::clone(&nav_bounds),
            cx,
        );
        let nav_logs = render_toolbar_nav_svg(
            "nav-logs",
            "icons/file-text.svg",
            "运行日志",
            AppPage::Logs,
            active_page,
            has_highlight_slider,
            self.interaction_sample("nav-logs"),
            reduced,
            Rc::clone(&nav_bounds),
            cx,
        );
        let nav_set = render_toolbar_nav_svg(
            "nav-set",
            "icons/settings.svg",
            "设置",
            AppPage::Settings,
            active_page,
            has_highlight_slider,
            self.interaction_sample("nav-set"),
            reduced,
            Rc::clone(&nav_bounds),
            cx,
        );

        let import_sample = self.interaction_sample("hdr-import-mod");
        let package_sample = self.interaction_sample("hdr-package-mod");
        let actions_width_t = self
            .header_mod_actions_width
            .value(now, reduced)
            .clamp(0.0, 1.0);
        let mod_actions_group = self.header_mod_actions.sample(now, reduced).map(|frame| {
            let alpha = clamp_opacity(frame.progress);
            let interactive = !frame.exiting;
            let container_w = 204.0 * actions_width_t;
            let import_bg = theme::lerp_hsla(
                theme::vermilion(),
                theme::vermilion_hover(),
                import_sample.hover_fast,
            );
            let import_inset = import_sample.press_inset(reduced);
            let import_scale = import_sample.press_scale(reduced);
            let pkg_bg = theme::lerp_hsla(
                theme::cream(),
                theme::sand_pill(),
                package_sample.hover_fast,
            );
            let pkg_inset = package_sample.press_inset(reduced);
            let pkg_scale = package_sample.press_scale(reduced);

            div()
                .w(px(container_w))
                .overflow_hidden()
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_end()
                .child(
                    div()
                        .opacity(alpha)
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .child(
                            div()
                                .id("hdr-import-mod")
                                .relative()
                                .h(px(38.0))
                                .w(px(88.0))
                                .when(interactive, |b| {
                                    b.cursor_pointer()
                                        .on_hover(Self::bind_hover(cx, "hdr-import-mod"))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            Self::bind_press_down(cx, "hdr-import-mod"),
                                        )
                                        .on_mouse_up(
                                            MouseButton::Left,
                                            Self::bind_press_up(cx, "hdr-import-mod"),
                                        )
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.pick_and_enqueue_archives(window, cx);
                                        }))
                                })
                                .child(
                                    div()
                                        .absolute()
                                        .inset(px(import_inset))
                                        .rounded(px(6.0))
                                        .bg(import_bg)
                                        .border_1()
                                        .border_color(theme::border_control())
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .gap(px(8.0))
                                        .text_size(px(14.0))
                                        .font_semibold()
                                        .text_color(theme::cream())
                                        .child(svg_icon_transformed(
                                            "icons/import.svg",
                                            16.0,
                                            theme::cream(),
                                            Transformation::scale(size(import_scale, import_scale)),
                                        ))
                                        .child("导入"),
                                ),
                        )
                        .child(
                            div()
                                .id("hdr-package-mod")
                                .relative()
                                .h(px(38.0))
                                .w(px(88.0))
                                .when(interactive, |b| {
                                    b.cursor_pointer()
                                        .on_hover(Self::bind_hover(cx, "hdr-package-mod"))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            Self::bind_press_down(cx, "hdr-package-mod"),
                                        )
                                        .on_mouse_up(
                                            MouseButton::Left,
                                            Self::bind_press_up(cx, "hdr-package-mod"),
                                        )
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.pick_and_open_package_import(window, cx);
                                        }))
                                })
                                .child(
                                    div()
                                        .absolute()
                                        .inset(px(pkg_inset))
                                        .rounded(px(6.0))
                                        .bg(pkg_bg)
                                        .border_1()
                                        .border_color(theme::border_control())
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .gap(px(8.0))
                                        .text_size(px(14.0))
                                        .font_semibold()
                                        .text_color(theme::ink())
                                        .child(svg_icon_transformed(
                                            "icons/package.svg",
                                            16.0,
                                            theme::ink(),
                                            Transformation::scale(size(pkg_scale, pkg_scale)),
                                        ))
                                        .child("打包"),
                                ),
                        )
                        .child(toolbar_divider()),
                )
        });

        let animate_city =
            self.window_visible && self.window_active && !self.chrome_hidden && !reduced;
        let launch_disabled = busy || !has_game_path;
        let launch_sample = self.interaction_sample("hdr-launch-game");
        let launch_bg = theme::lerp_hsla(
            theme::cream(),
            theme::sand_pill(),
            if launch_disabled {
                0.0
            } else {
                launch_sample.hover_fast
            },
        );
        let launch_inset = if launch_disabled {
            0.0
        } else {
            launch_sample.press_inset(reduced)
        };
        let launch_scale = if launch_disabled {
            1.0
        } else {
            launch_sample.press_scale(reduced)
        };
        let launch_btn = div()
            .id("hdr-launch-game")
            .relative()
            .h(px(38.0))
            .w(px(122.0))
            .flex_shrink_0()
            .opacity(if launch_disabled { 0.55 } else { 1.0 })
            .when(!launch_disabled, |b| {
                b.cursor_pointer()
                    .on_hover(Self::bind_hover(cx, "hdr-launch-game"))
                    .on_mouse_down(
                        MouseButton::Left,
                        Self::bind_press_down(cx, "hdr-launch-game"),
                    )
                    .on_mouse_up(
                        MouseButton::Left,
                        Self::bind_press_up(cx, "hdr-launch-game"),
                    )
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.launch_game(window, cx);
                    }))
            })
            .child(
                div()
                    .absolute()
                    .inset(px(launch_inset))
                    .overflow_hidden()
                    .rounded(px(6.0))
                    .bg(launch_bg)
                    .border_1()
                    .border_color(theme::paper())
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(9.0))
                    .child(launch_city_svg(animate_city))
                    .child(div().relative().child(svg_icon_transformed(
                        "icons/play.svg",
                        17.0,
                        theme::ink(),
                        Transformation::scale(size(launch_scale, launch_scale)),
                    )))
                    .child(
                        div()
                            .relative()
                            .text_size(px(14.0))
                            .font_extrabold()
                            .text_color(theme::ink())
                            .child("启动游戏"),
                    ),
            );

        // 第 2 层 64px 主工具栏
        let container_collector = Rc::clone(&self.header_nav_bounds);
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
                    .relative()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        canvas(
                            |_, _, _| (),
                            move |bounds: Bounds<Pixels>, _, _, _| {
                                container_collector.borrow_mut().container = Some(bounds);
                            },
                        )
                        .absolute()
                        .inset_0(),
                    )
                    .when_some(nav_highlight_rect, |nav, (x, y, w, h)| {
                        nav.child(
                            div()
                                .absolute()
                                .left(px(x))
                                .top(px(y))
                                .w(px(w))
                                .h(px(h))
                                .rounded(px(6.0))
                                .bg(theme::vermilion()),
                        )
                    })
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
        let now = Instant::now();
        self.frame_now = now;
        self.reduced_motion = cx.reduce_motion();

        if self.workbench.assets.pending_glb.is_some() {
            if let Some(hosted) = &self.model_webview {
                if let Some((name, bytes)) = self.workbench.assets.pending_glb.take() {
                    hosted.load_glb_bytes(&name, bytes, cx);
                }
            } else {
                self.ensure_active_webview(window, cx);
            }
        }
        self.sync_window_metrics(window, cx);
        self.sync_mask_opacity_target(now);

        // 推进本帧全部短期／交互过渡动画，并在动画完成时释放退场快照。
        let mut need_fast_frame = self.advance_fast_motion(now);
        if !self.modal.is_mounted()
            && !self.drag_overlay.is_mounted()
            && let Some(dl) = self.pending_ayaka_downloads.pop_front()
        {
            let stem = std::path::Path::new(&dl.suggested_file_name)
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| dl.suggested_file_name.clone());
            let clean_name = modstudio_mods::repository::sanitize_directory_name(&stem);
            let auto_install = self.config.gamebanana_install_after_download;
            self.open_modal_with_text(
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
        self.sync_webview_airspace(cx);

        let fps = self.record_fps(now);

        let vp = window.viewport_size();
        let vw = f32::from(vp.width);
        let vh = f32::from(vp.height);
        let bg_element = self.bg_layer.render(vw, vh, now, self.reduced_motion);
        let mask_opacity = self.mask_opacity_anim.value(now, self.reduced_motion);
        let shell_enter_alpha = self
            .shell_enter
            .sample(now, Duration::ZERO, self.reduced_motion)
            .0;
        let shell_vis_alpha = self.shell_opacity.value(now, self.reduced_motion);
        let shell_opacity = clamp_opacity(shell_enter_alpha * shell_vis_alpha);
        let show_shell = !self.chrome_hidden || shell_vis_alpha > 0.01;

        let app_header = show_shell.then(|| self.render_app_header(window, fps.is_some(), cx));
        let window_controls_overlay = (!window.is_fullscreen()).then(|| {
            let is_maximized = window.is_maximized();
            let chrome_hidden = self.chrome_hidden;
            let reduced = self.reduced_motion;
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
                    220.0,
                    false,
                    self.interaction_sample("win-toggle-chrome"),
                    reduced,
                    cx.listener(|this, _, _, cx| {
                        this.set_chrome_hidden(!this.chrome_hidden, cx);
                    }),
                    cx,
                ))
                .child(window_control_btn(
                    "win-open-bg",
                    "custom/win-image.svg",
                    "打开当前背景图文件（F10）",
                    166.0,
                    false,
                    self.interaction_sample("win-open-bg"),
                    reduced,
                    cx.listener(|this, _, _, cx| {
                        this.open_current_background_file(cx);
                    }),
                    cx,
                ))
                .child(window_control_btn(
                    "win-fullscreen",
                    "custom/win-fullscreen.svg",
                    "切换全屏（F11）",
                    130.0,
                    false,
                    self.interaction_sample("win-fullscreen"),
                    reduced,
                    cx.listener(|_, _, window, _| {
                        window.toggle_fullscreen();
                    }),
                    cx,
                ))
                .child(window_control_btn(
                    "win-minimize",
                    "custom/win-minimize.svg",
                    "最小化",
                    94.0,
                    false,
                    self.interaction_sample("win-minimize"),
                    reduced,
                    cx.listener(|this, _, window, _| {
                        this.bg_suspended = true;
                        this.ambient_glow_task = None;
                        if let Some(handle) = &this.bg_handle {
                            handle.set_suspended(true);
                        }
                        window.minimize_window();
                    }),
                    cx,
                ))
                .child(window_control_btn(
                    "win-maximize",
                    if is_maximized {
                        "custom/win-restore.svg"
                    } else {
                        "custom/win-maximize.svg"
                    },
                    if is_maximized { "还原" } else { "最大化" },
                    48.0,
                    false,
                    self.interaction_sample("win-maximize"),
                    reduced,
                    cx.listener(|_, _, window, _| {
                        window.zoom_window();
                    }),
                    cx,
                ))
                .child(window_control_btn(
                    "win-close",
                    "custom/win-close.svg",
                    "关闭",
                    8.0,
                    true,
                    self.interaction_sample("win-close"),
                    reduced,
                    cx.listener(|this, _, window, cx| {
                        if this.active_page == AppPage::Settings {
                            this.flush_current_settings_section(window, cx);
                        }
                        save_window_state(this.last_window_state);
                        window.remove_window();
                    }),
                    cx,
                ))
        });
        let titlebar_tooltip_overlay = (!window.is_fullscreen())
            .then(|| self.titlebar_tooltip.sample(now, self.reduced_motion))
            .flatten()
            .map(|frame| {
                titlebar_tooltip_bubble(
                    frame.value.text,
                    frame.value.right_offset,
                    frame.progress,
                    frame.exiting,
                    self.reduced_motion,
                )
            });

        let sweep = self.progress_sweep_phase();
        let smooth_pct = self
            .progress_presence
            .value()
            .and_then(|act| act.percent)
            .map(|_| self.progress_percent_anim.value(now, self.reduced_motion));
        let progress_overlay =
            self.progress_presence
                .sample(now, self.reduced_motion)
                .map(|frame| {
                    operation_progress_bar(
                        frame.value.message.clone(),
                        frame.value.percent,
                        smooth_pct,
                        sweep,
                        frame.progress,
                        self.reduced_motion,
                    )
                });

        let toast_icon_progress = self
            .toast_icon_enter
            .sample(now, Duration::ZERO, self.reduced_motion)
            .0;
        let toast_overlay = self
            .toast_presence
            .sample(now, self.reduced_motion)
            .map(|frame| {
                let banner = frame.value;
                let (icon_path, accent) = if banner.success {
                    ("icons/circle-check.svg", theme::vermilion())
                } else {
                    ("icons/circle-x.svg", theme::vermilion())
                };
                div()
                    .id("toast-dismiss")
                    .occlude()
                    .absolute()
                    .right(px(20.0))
                    .bottom(px(20.0))
                    .when(!frame.exiting, |el| {
                        el.cursor_pointer().on_click(cx.listener(|this, _, _, cx| {
                            this.dismiss_toast(cx);
                        }))
                    })
                    .child(toast_card_view(
                        banner.success,
                        banner.message.clone(),
                        icon_path,
                        accent,
                        frame.progress,
                        toast_icon_progress,
                        self.reduced_motion,
                    ))
            });

        let drag_overlay = self
            .drag_overlay
            .sample(now, self.reduced_motion)
            .map(|frame| {
                let backdrop_alpha = clamp_opacity(frame.progress);
                let card_offset = if self.reduced_motion {
                    0.0
                } else {
                    (1.0 - frame.progress) * 10.0
                };
                div()
                    .absolute()
                    .inset_0()
                    .on_drop(cx.listener(Self::handle_file_drop))
                    .bg(theme::rgb_with_alpha(0x11100e, 0.72 * backdrop_alpha))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .relative()
                            .top(px(card_offset))
                            .opacity(backdrop_alpha)
                            .px(px(40.0))
                            .py(px(30.0))
                            .rounded(px(12.0))
                            .bg(theme::dark_panel())
                            .border_2()
                            .border_color(theme::vermilion())
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(10.0))
                            .child(svg_icon("icons/package.svg", 42.0, theme::vermilion()))
                            .child(
                                div()
                                    .text_size(px(20.0))
                                    .font_extrabold()
                                    .text_color(theme::paper())
                                    .child("松开以导入模组"),
                            )
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .text_color(theme::ink_muted())
                                    .child("支持 ZIP、RAR、7Z 压缩包或模组文件夹"),
                            ),
                    )
            });

        let content_area = show_shell.then(|| match self.active_page {
            AppPage::Mods => render_mod_library_view(self, cx).into_any_element(),
            AppPage::Workbench => render_workbench_page(self, cx).into_any_element(),
            AppPage::GameBanana => render_gamebanana_page(self, cx).into_any_element(),
            AppPage::AyakaMods => render_ayakamods_page(self, cx).into_any_element(),
            AppPage::Logs => render_logs_view(self, cx).into_any_element(),
            AppPage::Settings => render_settings_view(self, window, cx).into_any_element(),
        });

        // 以实际挂载的绘制顺序决定输入归属。退场快照也独占命中区域，直到完全卸载。
        let mut layers = SmallVec::<[(Overlay, gpui::AnyElement); 4]>::new();
        if !self.chrome_hidden && self.active_page == AppPage::Mods {
            if let Some(detail) = render_mod_detail_overlay(self, cx) {
                layers.push((Overlay::ModDetail, detail.into_any_element()));
            }
            if let Some(menu) = render_more_menu_overlay(self, cx) {
                layers.push((Overlay::MoreMenu, menu.into_any_element()));
            }
            if let Some(menu) = render_batch_menu_overlay(self, cx) {
                layers.push((Overlay::BatchMenu, menu.into_any_element()));
            }
            if let Some(menu) = render_mod_context_menu_overlay(self, cx) {
                layers.push((Overlay::ContextMenu, menu.into_any_element()));
            }
        }
        if !self.chrome_hidden
            && matches!(self.active_page, AppPage::GameBanana | AppPage::AyakaMods)
            && let Some(drawer) = render_download_drawer(self, cx)
        {
            layers.push((Overlay::Downloads, drawer.into_any_element()));
        }
        if !self.chrome_hidden
            && self.active_page == AppPage::Settings
            && self.settings.section == SettingsSection::Preferences
            && self.settings.group_picker_open
        {
            layers.push((
                Overlay::GroupPicker,
                render_group_picker(self, cx).into_any_element(),
            ));
        }
        if let Some(drag) = drag_overlay {
            layers.push((Overlay::Drag, drag.into_any_element()));
        }
        if let Some(modal) = render_active_modal(self, cx) {
            layers.push((Overlay::Modal, modal.into_any_element()));
        }
        let top = layers.last().map(|(kind, _)| *kind);
        self.sync_overlay_focus(top, window, cx);
        let exiting = match top {
            Some(Overlay::ModDetail) => !self.mod_lib.is_detail_open(),
            Some(Overlay::MoreMenu) => !self.mod_lib.is_detail_more_open(),
            Some(Overlay::BatchMenu) => !self.mod_lib.is_batch_invalid_menu_open(),
            Some(Overlay::ContextMenu) => !self.mod_lib.is_context_menu_open(),
            Some(Overlay::Downloads) => !self.community.is_drawer_open(),
            Some(Overlay::Modal) => !self.modal.is_open(),
            Some(Overlay::Drag) => !self.drag_overlay.is_open(),
            Some(Overlay::GroupPicker) | None => false,
        };
        let overlays = layers
            .into_iter()
            .map(|(kind, content)| {
                div()
                    .id(("overlay", kind as usize))
                    .absolute()
                    .inset_0()
                    .occlude()
                    .when(Some(kind) == top, |layer| {
                        layer.track_focus(&self.overlay_focus).tab_group()
                    })
                    .when(
                        matches!(
                            kind,
                            Overlay::MoreMenu
                                | Overlay::BatchMenu
                                | Overlay::ContextMenu
                                | Overlay::GroupPicker
                        ),
                        |layer| {
                            layer
                                .on_click(cx.listener(|this, _, _, cx| this.dismiss_overlay(cx)))
                                .on_aux_click(
                                    cx.listener(|this, _, _, cx| this.dismiss_overlay(cx)),
                                )
                        },
                    )
                    .child(content)
            })
            .collect::<SmallVec<[_; 4]>>();

        // 汇总本帧视图构建期间新启动的过渡（例如顶栏／侧栏滑块、同分类筛选 FLIP 补间、交互悬停／按压）。
        need_fast_frame |= self.interactions.is_active(now, self.reduced_motion);
        need_fast_frame |= self
            .header_nav_highlight
            .is_active(now, self.reduced_motion);
        need_fast_frame |= self
            .header_mod_actions_width
            .is_active(now, self.reduced_motion);
        need_fast_frame |= self.titlebar_tooltip.is_animating(now, self.reduced_motion);
        need_fast_frame |= self.mod_lib.has_pending_motion(now, self.reduced_motion);
        need_fast_frame |= self.settings.has_pending_motion(now, self.reduced_motion);
        need_fast_frame |= self.workbench.has_pending_motion(now, self.reduced_motion);
        self.sync_ambient_glow_ticker(need_fast_frame, cx);
        if self.window_visible && (need_fast_frame || self.fps_counter_active()) {
            window.request_animation_frame();
        }

        div()
            .relative()
            .size_full()
            .bg(theme::paper())
            .text_color(theme::ink())
            .track_focus(&self.focus_handle)
            .when(exiting, |root| {
                root.capture_key_down(|_, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                })
            })
            .when(top.is_some() && !exiting, |root| {
                root.capture_key_down(cx.listener(Self::capture_overlay_key))
            })
            .when(top.is_none(), |root| {
                root.on_key_down(cx.listener(Self::handle_key_down))
            })
            .on_mouse_up(MouseButton::Left, cx.listener(Self::release_presses))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::release_presses))
            .on_drag_move(
                cx.listener(|this, _: &DragMoveEvent<ExternalPaths>, _, cx| {
                    if this.busy_activity.is_none()
                        && this.top_overlay.is_none()
                        && !this.drag_overlay.is_open()
                    {
                        this.drag_overlay
                            .open((), Instant::now(), this.reduced_motion);
                        this.sync_webview_airspace(cx);
                        cx.notify();
                    }
                }),
            )
            .on_file_drop_exit(cx.listener(|this, _, _, cx| {
                if this.drag_overlay.is_open() {
                    this.drag_overlay.close(Instant::now(), this.reduced_motion);
                    this.sync_webview_airspace(cx);
                    cx.notify();
                }
            }))
            .on_drop(cx.listener(Self::handle_file_drop))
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
                                    this.set_chrome_hidden(false, cx);
                                }
                            }),
                        ),
                )
            })
            // 原版墨黑半透明背景遮罩（360ms 平滑过渡不透明度）。
            .when(mask_opacity > 0.002, |root| {
                root.child(
                    div()
                        .absolute()
                        .inset_0()
                        .bg(theme::background_mask(mask_opacity)),
                )
            })
            // 顶层无边框应用框架与业务内容（支持启动淡入与 F9 240ms 平滑显隐）。
            .when(show_shell, |root| {
                root.child(
                    div()
                        .relative()
                        .opacity(shell_opacity)
                        .flex()
                        .flex_col()
                        .size_full()
                        .when_some(app_header, |shell, hdr| shell.child(hdr))
                        .child(
                            div()
                                .relative()
                                .flex_1()
                                .min_h_0()
                                .w_full()
                                .when_some(content_area, |body, area| body.child(area))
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
            .when_some(window_controls_overlay, |root, controls| {
                root.child(controls)
            })
            .when_some(titlebar_tooltip_overlay, |root, tip| root.child(tip))
            .children(overlays)
            .when(exiting, |root| {
                root.child(div().absolute().inset_0().occlude())
            })
            .when_some(toast_overlay, |root, toast| root.child(toast))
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

/// 主工具栏带 Lucide SVG 图标的导航按钮（140ms 平滑悬停淡入＋70ms 按压微缩回弹，不挂悬浮提示）。
#[allow(clippy::too_many_arguments)]
fn render_toolbar_nav_svg(
    id: &'static str,
    icon_path: &'static str,
    label: &'static str,
    target: AppPage,
    active: AppPage,
    has_highlight_slider: bool,
    sample: InteractionSample,
    reduced_motion: bool,
    bounds_collector: Rc<RefCell<NavBoundsCollector>>,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<> {
    let is_active = target == active;
    let hover_bg = if is_active {
        if has_highlight_slider {
            gpui::transparent_black()
        } else {
            theme::vermilion()
        }
    } else {
        theme::lerp_hsla(
            gpui::transparent_black(),
            theme::nav_hover(),
            sample.hover_fast,
        )
    };
    let press_inset = sample.press_inset(reduced_motion);
    let icon_scale = sample.press_scale(reduced_motion);
    let press_shift_y = if reduced_motion {
        0.0
    } else {
        sample.press * 0.6
    };

    div()
        .id(id)
        .relative()
        .h(px(40.0))
        .px(px(17.0))
        .rounded(px(6.0))
        .cursor_pointer()
        .on_hover(ModStudioApp::bind_hover(cx, id))
        .on_mouse_down(MouseButton::Left, ModStudioApp::bind_press_down(cx, id))
        .on_mouse_up(MouseButton::Left, ModStudioApp::bind_press_up(cx, id))
        .on_click(cx.listener(move |this, _, window, cx| {
            this.switch_page(target, window, cx);
        }))
        .flex()
        .items_center()
        .justify_center()
        .child(
            canvas(
                |_, _, _| (),
                move |bounds: Bounds<Pixels>, _, _, _| {
                    bounds_collector.borrow_mut().items.insert(id, bounds);
                },
            )
            .absolute()
            .inset_0(),
        )
        .child(
            div()
                .absolute()
                .inset(px(press_inset))
                .rounded(px(6.0))
                .bg(hover_bg),
        )
        .child(
            div()
                .relative()
                .top(px(press_shift_y))
                .flex()
                .items_center()
                .justify_center()
                .gap(px(9.0))
                .text_size(px(17.0))
                .font_extrabold()
                .text_color(theme::paper())
                .child(svg_icon_transformed(
                    icon_path,
                    19.0,
                    theme::paper(),
                    Transformation::scale(size(icon_scale, icon_scale)),
                ))
                .child(label),
        )
}

/// 主工具栏带社区彩色 PNG 图标的导航按钮（GameBanana / AyakaMods，140ms 平滑悬停淡入＋70ms 按压微缩回弹）。
#[allow(clippy::too_many_arguments)]
fn render_toolbar_nav_img(
    id: &'static str,
    image: Option<std::sync::Arc<gpui::RenderImage>>,
    label: &'static str,
    target: AppPage,
    active: AppPage,
    has_highlight_slider: bool,
    sample: InteractionSample,
    reduced_motion: bool,
    bounds_collector: Rc<RefCell<NavBoundsCollector>>,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<> {
    let is_active = target == active;
    let hover_bg = if is_active {
        if has_highlight_slider {
            gpui::transparent_black()
        } else {
            theme::vermilion()
        }
    } else {
        theme::lerp_hsla(
            gpui::transparent_black(),
            theme::nav_hover(),
            sample.hover_fast,
        )
    };
    let press_inset = sample.press_inset(reduced_motion);
    let icon_size = 19.0 * sample.press_scale(reduced_motion);
    let press_shift_y = if reduced_motion {
        0.0
    } else {
        sample.press * 0.6
    };

    div()
        .id(id)
        .relative()
        .h(px(40.0))
        .px(px(17.0))
        .rounded(px(6.0))
        .cursor_pointer()
        .on_hover(ModStudioApp::bind_hover(cx, id))
        .on_mouse_down(MouseButton::Left, ModStudioApp::bind_press_down(cx, id))
        .on_mouse_up(MouseButton::Left, ModStudioApp::bind_press_up(cx, id))
        .on_click(cx.listener(move |this, _, window, cx| {
            this.switch_page(target, window, cx);
        }))
        .flex()
        .items_center()
        .justify_center()
        .child(
            canvas(
                |_, _, _| (),
                move |bounds: Bounds<Pixels>, _, _, _| {
                    bounds_collector.borrow_mut().items.insert(id, bounds);
                },
            )
            .absolute()
            .inset_0(),
        )
        .child(
            div()
                .absolute()
                .inset(px(press_inset))
                .rounded(px(6.0))
                .bg(hover_bg),
        )
        .child(
            div()
                .relative()
                .top(px(press_shift_y))
                .flex()
                .items_center()
                .justify_center()
                .gap(px(9.0))
                .text_size(px(17.0))
                .font_extrabold()
                .text_color(theme::paper())
                .when_some(image, |btn, ico| {
                    btn.child(
                        div()
                            .w(px(19.0))
                            .h(px(19.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(img(ico).w(px(icon_size)).h(px(icon_size))),
                    )
                })
                .child(label),
        )
}

/// 标题栏专用 6 键矢量控制按钮（46×35px，14×14 原版 SVG，140ms 平滑悬停变色＋自定义动画悬浮提示）。
#[allow(clippy::too_many_arguments)]
fn window_control_btn(
    id: &'static str,
    svg_path: &'static str,
    tooltip: &'static str,
    tooltip_right_offset: f32,
    is_close: bool,
    sample: InteractionSample,
    reduced_motion: bool,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement {
    let target_bg = if is_close {
        theme::vermilion()
    } else {
        theme::window_control_hover()
    };
    let bg = theme::lerp_hsla(gpui::transparent_black(), target_bg, sample.hover_fast);
    let icon_scale = sample.press_scale(reduced_motion);

    div()
        .id(id)
        .w(px(46.0))
        .h(px(35.0))
        .bg(bg)
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .on_hover(cx.listener(move |this, &hovered: &bool, _, cx| {
            let now = Instant::now();
            this.interactions
                .set_hover(id, hovered, now, this.reduced_motion);
            if hovered {
                this.titlebar_tooltip.open(
                    TitlebarTooltip {
                        key: id,
                        text: tooltip,
                        right_offset: tooltip_right_offset,
                    },
                    now,
                    this.reduced_motion,
                );
            } else if this.titlebar_tooltip.value().is_some_and(|t| t.key == id) {
                this.titlebar_tooltip.close(now, this.reduced_motion);
            }
            cx.notify();
        }))
        .on_mouse_down(MouseButton::Left, ModStudioApp::bind_press_down(cx, id))
        .on_mouse_up(MouseButton::Left, ModStudioApp::bind_press_up(cx, id))
        .on_click(on_click)
        .child(svg_icon_transformed(
            svg_path,
            14.0,
            theme::paper(),
            Transformation::scale(size(icon_scale, icon_scale)),
        ))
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
            gpui::base::apply_system_reduce_motion(cx);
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

/// 将本地路径规范化为 Windows Shell 可识别的标准反斜杠路径（移除 `\\?\` 前缀并统一 `/`）。
fn normalize_windows_shell_path(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let mut normalized = raw.replace('/', "\\");
    if let Some(unc) = normalized.strip_prefix(r"\\?\UNC\") {
        normalized = format!(r"\\{unc}");
    } else if let Some(rest) = normalized.strip_prefix(r"\\?\") {
        normalized = rest.to_string();
    }

    let is_unc = normalized.starts_with(r"\\");
    let body = if is_unc {
        normalized.trim_start_matches('\\')
    } else {
        normalized.as_str()
    };
    let mut collapsed = String::with_capacity(normalized.len());
    if is_unc {
        collapsed.push_str(r"\\");
    }
    let mut prev_sep = false;
    for ch in body.chars() {
        if ch == '\\' {
            if !prev_sep {
                collapsed.push('\\');
                prev_sep = true;
            }
        } else {
            collapsed.push(ch);
            prev_sep = false;
        }
    }
    collapsed
}

/// 在独立后台线程通过 Win32 `ShellExecuteW` 以系统默认关联程序打开本地文件或目录，
/// 避免在 GPUI `AppCell` 借用期阻塞或重入消息循环，同时避免 `explorer.exe` 因正斜杠／空格回退到「文档」目录。
pub(crate) fn open_path_detached(path: impl Into<std::path::PathBuf>) {
    let path = path.into();
    if path.as_os_str().is_empty() {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("modstudio-shell-open".to_string())
        .spawn(move || {
            use windows::Win32::System::Com::{
                COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
            };
            use windows::Win32::UI::Shell::ShellExecuteW;
            use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
            use windows::core::{PCWSTR, w};

            let abs = std::path::absolute(&path).unwrap_or(path);
            let normalized = normalize_windows_shell_path(&abs);
            let wide: Vec<u16> = normalized
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();

            unsafe {
                let com_ok =
                    CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).is_ok();

                let result = ShellExecuteW(
                    None,
                    w!("open"),
                    PCWSTR(wide.as_ptr()),
                    PCWSTR::null(),
                    PCWSTR::null(),
                    SW_SHOWNORMAL,
                );
                let code = result.0 as isize;
                if code <= 32 {
                    AppLogger::global().error(format!(
                        "调用系统默认程序打开路径失败（ShellExecuteW 返回码 {code}）：{normalized}"
                    ));
                }

                if com_ok {
                    CoUninitialize();
                }
            }
        });
}

/// 在独立后台线程启动 `explorer.exe`，避免 `CreateProcessW` 在 GPUI `AppCell` 借用期或 WebView 回调内阻塞／重入消息循环。
pub(crate) fn spawn_explorer_detached(arg: impl Into<std::ffi::OsString>) {
    let arg = arg.into();
    let _ = std::thread::Builder::new()
        .name("modstudio-explorer".to_string())
        .spawn(move || {
            let _ = Command::new("explorer.exe").arg(arg).spawn();
        });
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::normalize_windows_shell_path;

    #[test]
    fn normalize_windows_shell_path_handles_slashes_and_verbatim_prefixes() {
        assert_eq!(
            normalize_windows_shell_path(Path::new(r"D:/pictures/真人\01\sample image.jpg")),
            r"D:\pictures\真人\01\sample image.jpg"
        );
        assert_eq!(
            normalize_windows_shell_path(Path::new(r"\\?\D:\pictures//wallpapers\\bg.png")),
            r"D:\pictures\wallpapers\bg.png"
        );
        assert_eq!(
            normalize_windows_shell_path(Path::new(r"\\?\UNC\fileserver\share/sub\\img.png")),
            r"\\fileserver\share\sub\img.png"
        );
        assert_eq!(
            normalize_windows_shell_path(Path::new(r"\\fileserver\share/sub//img.png")),
            r"\\fileserver\share\sub\img.png"
        );
    }
}
