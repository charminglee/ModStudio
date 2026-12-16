use super::ModStudioApp;
use crate::open_path_detached;
use gpui::{Context, KeyDownEvent, Window};
use modstudio_core::logger::AppLogger;
use modstudio_ui_kit::motion::OneShotTransition;
use modstudio_ui_kit::theme::ThemeManager;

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
    pub(super) fn available(self, config: &modstudio_core::config::AppConfigData) -> bool {
        match self {
            Self::GameBanana => config.game.gamebanana_id.is_some(),
            Self::AyakaMods => config.game.ayakamods_url.is_some(),
            Self::Workbench => config.workbench_ready(),
            _ => true,
        }
    }

    pub(super) const fn nav_key(self) -> &'static str {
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AppIntent {
    Navigate(AppPage),
    ToggleChrome,
    OpenBackground,
    ToggleFullscreen,
    ToggleBackgroundDebug,
    NextBackground,
}

impl ModStudioApp {
    pub(crate) fn visible_page(&self) -> Option<AppPage> {
        (self.window_visible && !self.chrome_hidden).then_some(self.active_page)
    }

    pub(super) fn dispatch(
        &mut self,
        intent: AppIntent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match intent {
            AppIntent::Navigate(page) => self.switch_page(page, window, cx),
            AppIntent::ToggleChrome => self.set_chrome_hidden(!self.chrome_hidden, cx),
            AppIntent::OpenBackground => self.open_current_background_file(cx),
            AppIntent::ToggleFullscreen => window.toggle_fullscreen(),
            AppIntent::ToggleBackgroundDebug => {
                self.debug_overlay_enabled = !self.debug_overlay_enabled;
                if let Some(handle) = &self.bg_handle {
                    handle.set_debug_overlay(self.debug_overlay_enabled);
                }
                cx.notify();
            }
            AppIntent::NextBackground => {
                if let Some(handle) = &self.bg_handle {
                    handle.next_background();
                }
            }
        }
    }

    pub(super) fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let intent = match event.keystroke.key.as_str() {
            "f9" => AppIntent::ToggleChrome,
            "f10" => AppIntent::OpenBackground,
            "f11" => AppIntent::ToggleFullscreen,
            "f12" => AppIntent::ToggleBackgroundDebug,
            "down" => AppIntent::NextBackground,
            _ => return,
        };
        self.dispatch(intent, window, cx);
    }

    /// 切换 F9 界面显隐（240ms 外壳平滑淡入／淡出＋360ms 背景遮罩过渡）。
    pub(crate) fn set_chrome_hidden(&mut self, hidden: bool, cx: &mut Context<Self>) {
        if self.chrome_hidden == hidden {
            return;
        }
        let now = cx.background_executor().now();
        self.chrome_hidden = hidden;
        self.sync_city_scroll(cx);
        self.shell_opacity.set_target(
            if hidden { 0.0 } else { 1.0 },
            ThemeManager::current(cx).motion.chrome,
            now,
        );
        self.mask_visibility.set_target(
            if hidden { 0.0 } else { 1.0 },
            ThemeManager::current(cx).motion.mask,
            now,
        );
        self.sync_webview_airspace(cx);
        cx.notify();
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

    pub(super) fn switch_page(
        &mut self,
        page: AppPage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.active_page == page || !page.available(super::Session::config(cx)) {
            return;
        }
        if self.active_page == AppPage::Settings {
            self.flush_current_settings_section(window, cx);
        }
        let now = cx.background_executor().now();
        window.focus(&self.focus_handle, cx);
        self.active_page = page;
        self.page_enter = OneShotTransition::start(now, ThemeManager::current(cx).motion.enter);
        if page == AppPage::Mods {
            self.header_mod_actions.open((), now);
            self.header_mod_actions_width.set_target(
                1.0,
                ThemeManager::current(cx).motion.appear,
                now,
            );
        } else {
            self.header_mod_actions.close(now);
            self.header_mod_actions_width.set_target(
                0.0,
                ThemeManager::current(cx).motion.appear,
                now,
            );
        }
        match page {
            AppPage::AyakaMods => self.ayakamods_webview.retry(),
            AppPage::Workbench => {
                if let Some(workbench) = &self.pages.workbench {
                    workbench.update(cx, |p, _| p.model_webview.retry());
                }
            }
            _ => {}
        }
        self.sync_webview_airspace(cx);
        self.ensure_active_webview(window, cx);
        cx.notify();
    }
}
