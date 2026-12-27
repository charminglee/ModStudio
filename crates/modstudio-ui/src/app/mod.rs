//! 应用主壳持有窗口、导航、跨页任务和当前会话的页面缓存。

mod background;
mod game_picker;
mod gamebanana;
mod header;
pub(crate) mod modals;
mod navigation;
mod overlays;
mod pages;
mod session;
mod shell;
pub(crate) mod sidebar;
pub(crate) mod tray;
pub(crate) mod updates;
mod webviews;
pub(crate) mod window_placement;
pub(crate) use session::Session;

use crate::WINDOW_TITLE;
use modstudio_ui_kit::theme::ThemeManager;
pub use navigation::AppPage;
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::process::Child;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    AppContext as _, Bounds, Context, FocusHandle, Pixels, Subscription, Task, Window,
    WindowVisibility,
};
use modstudio_core::background_client::BackgroundClientHandle;
use modstudio_core::cache::{CacheKind, clear_cache};
use modstudio_core::config::{AppConfigData, AppConfigPatch, update_config};
use modstudio_core::logger::AppLogger;
use modstudio_core::window_state::SavedWindowState;
use modstudio_mods::operations::detect_running_game_process;
use overlays::Overlay;

use crate::app::modals::{ActiveModal, ModalState};
use crate::assets::BrandImages;
use crate::features::library::{ActionBanner, BusyActivity};
use crate::features::workbench::WorkbenchSubTab;
use crate::graphics::CityScroll;
use crate::integrations::background::BackgroundLayerState;
use crate::integrations::webview::{GameBananaBrowser, WebViewSlot};
use modstudio_ui_kit::motion::{
    InteractionMotionBank, InteractionSample, NavHighlightState, OneShotTransition,
    PresenceTransition, ScalarTransition,
};
use pages::PageCache;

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
    pub(crate) brand_images: BrandImages,
    pub(crate) pages: PageCache,
    updates: updates::UpdateCache,
    pub(crate) modal: ModalState,
    pub(crate) active_page: AppPage,
    chrome_hidden: bool,
    window_visible: bool,
    in_tray: bool,
    release_task: Option<Task<()>>,
    window_active: bool,
    pub(crate) game_running: bool,
    pub(crate) launch_warning: Option<String>,
    game_watch: Option<Task<()>>,
    city_scroll: CityScroll,
    debug_overlay_enabled: bool,
    bg_image_count: usize,
    bg_epoch: u64,
    pub(crate) bg_suspended: bool,
    pub(crate) bg_handle: Option<BackgroundClientHandle>,
    bg_service_process: Option<Child>,
    bg_service_launched_exe: Option<String>,
    bg_service_launch_gen: u64,
    bg_layer: BackgroundLayerState,
    resize_debounce_task: Option<Task<()>>,
    last_window_state: SavedWindowState,
    last_viewport: (u32, u32),
    pub(crate) ayakamods_webview: WebViewSlot,
    gamebanana_browser: Option<GameBananaBrowser>,
    webview_building: bool,
    pub(crate) frame_now: Instant,
    pub(crate) interactions: InteractionMotionBank,
    shell_enter: OneShotTransition,
    shell_opacity: ScalarTransition,
    mask_visibility: ScalarTransition,
    page_enter: OneShotTransition,
    game_focus: FocusHandle,
    communities: HashMap<String, gpui::Entity<crate::features::community::CommunityPage>>,
    header_nav_bounds: Rc<RefCell<NavBoundsCollector>>,
    header_nav_highlight: NavHighlightState,
    header_mod_actions: PresenceTransition<()>,
    header_mod_actions_width: ScalarTransition,
    titlebar_tooltip: PresenceTransition<TitlebarTooltip>,
    progress_presence: PresenceTransition<BusyActivity>,
    toast_revision: u64,
    toast: Option<ActionBanner>,
    pub(crate) drag_overlay: PresenceTransition<()>,
    file_drag: Option<shell::FileDragSession>,
    fps_force_env: bool,
    frame_times: VecDeque<Instant>,
    fps_last_publish: Instant,
    fps_display: Option<usize>,
}

impl modstudio_ui_kit::motion::InteractionHost for ModStudioApp {
    fn interactions(&mut self) -> &mut InteractionMotionBank {
        &mut self.interactions
    }
}

impl ModStudioApp {
    fn sync_city_scroll(&mut self, cx: &gpui::App) {
        self.city_scroll.set_running(
            self.window_visible && self.window_active && !self.chrome_hidden,
            cx.background_executor().now(),
        );
    }

    pub fn new(window: &mut Window, cx: &mut Context<Self>, initial_window_state: SavedWindowState) -> Self {
        window.set_window_title(WINDOW_TITLE);

        let config = Session::config(cx).clone();
        let now = cx.background_executor().now();
        let focus_handle = cx.focus_handle();
        let brand_images = BrandImages::load();
        let history = cx.new(crate::features::logs::LogHistory::new);
        let mut pages = PageCache::new(&config, history, window, cx);
        let modal = ModalState::new(window, cx);
        let fps_force_env = std::env::var("NTEMM_FPS")
            .ok()
            .is_some_and(|v| matches!(v.trim(), "1" | "true" | "TRUE" | "yes"));

        let previous = tray::take_location(cx);
        let mut initial_page = AppPage::for_open(&config, previous.as_ref().map(navigation::HistoryEntry::page));
        if !cfg!(test)
            && previous.is_none()
            && let Ok(smoke_page) = std::env::var("MODSTUDIO_SMOKE_PAGE")
        {
            match smoke_page.trim() {
                "mods-char" | "mods-detail" => {
                    initial_page = AppPage::Mods;
                    pages.library.update(cx, |page, _| {
                        if let Some(first) = config.categories.first() {
                            page.selected_category = first.clone();
                        }
                        page.open_first_on_scan = smoke_page.trim() == "mods-detail";
                    });
                }
                "workbench-assets" => {
                    initial_page = AppPage::Workbench;
                    pages.initial_tab = WorkbenchSubTab::Assets;
                }
                "workbench-spine" => {
                    initial_page = AppPage::Workbench;
                    pages.initial_tab = WorkbenchSubTab::Spine;
                }
                "workbench-projects" => {
                    initial_page = AppPage::Workbench;
                    pages.initial_tab = WorkbenchSubTab::Projects;
                }
                "gamebanana" => initial_page = AppPage::GameBanana,
                "ayakamods" => initial_page = AppPage::AyakaMods,
                "logs" => initial_page = AppPage::Logs,
                "settings" => initial_page = AppPage::Settings,
                _ => {}
            }
        }

        if !initial_page.available(&config) {
            initial_page = AppPage::Mods;
        }

        // 订阅窗口可见性与激活状态，确保最小化／隐藏时零刷新。
        let mut subscriptions = Vec::with_capacity(8);
        subscriptions.push(
            cx.observe_window_visibility(window, |this, visibility, window, cx| {
                let visible = matches!(visibility, WindowVisibility::Visible);
                if this.window_visible == visible {
                    return;
                }
                this.window_visible = visible;
                this.sync_city_scroll(cx);
                this.sync_pages(window, cx);
                this.sync_webview_airspace(cx);
                if !visible {
                    this.bg_suspended = true;
                    if let Some(handle) = &this.bg_handle {
                        handle.set_suspended(true);
                    }
                } else {
                    if let Some(warning) = this.launch_warning.take() {
                        this.show_toast(false, warning, cx);
                    }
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
            if this.window_active == active {
                return;
            }
            this.window_active = active;
            this.sync_city_scroll(cx);
            if this.window_visible {
                if active && this.bg_suspended {
                    this.bg_suspended = false;
                    if let Some(handle) = &this.bg_handle {
                        handle.set_suspended(false);
                    }
                }
                cx.notify();
            }
        }));

        if !cfg!(test) {
            subscriptions.push(cx.observe_window_bounds(window, Self::sync_window_metrics));
            cx.on_next_frame(window, Self::sync_window_metrics);
        }

        let weak_app = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            weak_app.update(cx, |this, cx| this.request_close(window, cx)).unwrap_or(true)
        });

        let init_w = initial_window_state.width.round().max(1.0) as u32;
        let init_h = initial_window_state.height.round().max(1.0) as u32;

        let motion = ThemeManager::current(cx).motion;
        let mut header_mod_actions = PresenceTransition::new(motion.toolbar);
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
            brand_images,
            pages,
            updates: updates::UpdateCache::default(),
            modal,
            active_page: initial_page,
            chrome_hidden: false,
            window_visible: true,
            in_tray: false,
            release_task: None,
            window_active: window.is_window_active(),
            game_running: false,
            launch_warning: None,
            game_watch: None,
            city_scroll: CityScroll::new(now, window.is_window_active()),
            debug_overlay_enabled: false,
            bg_image_count: 0,
            bg_epoch: 0,
            bg_suspended: false,
            bg_handle: None,
            bg_service_process: None,
            bg_service_launched_exe: None,
            bg_service_launch_gen: 0,
            bg_layer: BackgroundLayerState::default(),
            resize_debounce_task: None,
            last_window_state: initial_window_state,
            last_viewport: (init_w, init_h),
            ayakamods_webview: WebViewSlot::Empty,
            gamebanana_browser: None,
            webview_building: false,
            frame_now: now,
            interactions: InteractionMotionBank::default(),
            shell_enter: OneShotTransition::start(now, motion.shell),
            shell_opacity: ScalarTransition::new(1.0),
            mask_visibility: ScalarTransition::new(1.0),
            page_enter: OneShotTransition::start(now, motion.enter),
            game_focus: cx.focus_handle().tab_stop(true),
            communities: HashMap::new(),
            header_nav_bounds: Rc::new(RefCell::new(NavBoundsCollector::default())),
            header_nav_highlight: NavHighlightState::default(),
            header_mod_actions,
            header_mod_actions_width,
            titlebar_tooltip: PresenceTransition::new(motion.tooltip),
            progress_presence: PresenceTransition::new(motion.panel),
            toast_revision: 0,
            toast: None,
            drag_overlay: PresenceTransition::new(motion.overlay),
            file_drag: None,
            fps_force_env,
            frame_times: VecDeque::with_capacity(128),
            fps_last_publish: now,
            fps_display: None,
        };

        if !config.reopen_default_page {
            match previous {
                Some(navigation::HistoryEntry::Category(name)) => {
                    app.pages.library.update(cx, |page, _| page.selected_category = name);
                },
                Some(navigation::HistoryEntry::Workbench(tab)) => app.pages.initial_tab = tab,
                Some(navigation::HistoryEntry::Settings(section)) => {
                    app.settings_page(window, cx)
                        .update(cx, |page, cx| page.select_section(section, window, cx));
                },
                _ => {},
            }
        }
        if !cfg!(test) {
            app.start_services(window, cx);
        }
        app
    }

    fn watch_game_process(&mut self, cx: &mut Context<Self>) {
        self.game_running = false;
        let game = Session::config(cx).game.clone();
        self.game_watch = Some(cx.spawn(async move |this, cx| {
            loop {
                let rules = game.clone();
                let running = cx
                    .background_executor()
                    .spawn(async move { detect_running_game_process(&rules).is_some() })
                    .await;
                let updated = this.update(cx, |app, cx| {
                    if app.game_running != running {
                        app.game_running = running;
                        cx.notify();
                    }
                });
                if updated.is_err() {
                    break;
                }
                cx.background_executor().timer(Duration::from_secs(1)).await;
            }
        }));
    }

    fn start_services(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.watch_game_process(cx);
        let initial_page = self.active_page;
        self.check_startup_updates(cx);
        self.refresh_mod_library(None, cx);
        self.reconnect_background(cx);
        if initial_page == AppPage::AyakaMods {
            self.ensure_active_webview(window, cx);
        }
    }

    /// 采样指定交互控件的悬停／按压动画进度。
    pub(crate) fn interaction_sample(&self, key: &str) -> InteractionSample {
        self.interactions.sample(key, self.frame_now)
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

        let runtime = Session::runtime(cx);
        let data_root = Session::config(cx).game.data_dir();
        cx.spawn(async move |this, cx| {
            let res = runtime
                .spawn_blocking(move || clear_cache(&selected, &data_root))
                .await;
            let _ = this.update(cx, |view, cx| {
                if let Some(ActiveModal::ClearCache { clearing, .. }) = view.modal.active_mut() {
                    *clearing = false;
                }
                match res {
                    Ok(Ok(report)) => {
                        view.pages.library.update(cx, |page, cx| {
                            if report.cleared.contains(&CacheKind::Image) {
                                page.clear_description_image_cache(cx);
                            }
                            if report.cleared.contains(&CacheKind::Translation) {
                                page.clear_description_translation_cache();
                            }
                        });
                        if let Some(page) = &view.pages.community {
                            page.update(cx, |page, _| {
                                if report.cleared.contains(&CacheKind::Runtime) {
                                    page.clear_download_marks();
                                }
                                if report.cleared.contains(&CacheKind::Image) {
                                    page.clear_image_cache();
                                }
                                if report.cleared.contains(&CacheKind::Translation) {
                                    page.clear_translation_cache();
                                }
                            });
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

    pub(crate) fn apply_config_patch(
        &mut self,
        patch: AppConfigPatch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let saving_layout = patch.split_layout.is_some();
        match update_config(Session::config(cx), patch.clone()) {
            Ok(next) => {
                if saving_layout {
                    AppLogger::global().info("分栏布局已保存。");
                }
                self.apply_saved_config(next, window, cx);
                true
            }
            Err(error) => {
                if let Some(page) = &self.pages.settings {
                    page.update(cx, |page, cx| {
                        page.sync_from_config(
                            &Session::config(cx).clone(),
                            Some(&patch),
                            window,
                            cx,
                        )
                    });
                }
                let message = format!("更新配置失败：{error:#}");
                AppLogger::global().error(&message);
                self.show_toast(false, message, cx);
                false
            }
        }
    }

    pub(crate) fn apply_saved_config(
        &mut self,
        next: AppConfigData,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(page) = &self.pages.settings {
            page.update(cx, |page, cx| {
                page.sync_from_config(&next, None, window, cx)
            });
        }
        let before = std::mem::replace(&mut cx.global_mut::<Session>().config, next);
        let current = Session::config(cx);
        let library_changed = before.mods_directory != current.mods_directory
            || before.backups_directory != current.backups_directory;
        let assets_changed = before.paks_directory != current.paks_directory
            || before.workbench_mapping != current.workbench_mapping
            || before.workbench_aes_key != current.workbench_aes_key;
        let background_changed = before.bg_service_exe != current.bg_service_exe;
        if library_changed {
            self.pages
                .library
                .update(cx, |page, cx| page.reset_mod_library(cx));
        } else if before.categories != current.categories {
            self.sync_settings_groups(cx);
        }
        if assets_changed && let Some(page) = &self.pages.workbench {
            page.update(cx, |page, cx| page.invalidate_index(cx));
            self.sync_webview_airspace(cx);
        }
        if background_changed && !cfg!(test) {
            self.reconnect_background(cx);
        }
        cx.notify();
    }
}
