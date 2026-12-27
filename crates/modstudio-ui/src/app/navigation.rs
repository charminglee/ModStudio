use gpui::{App, Context, KeyDownEvent, NavigationDirection, Window};
use modstudio_core::config::{AppConfigData, DefaultPage};
use modstudio_core::logger::AppLogger;
use modstudio_mods::logic::{ALL_CATEGORY, OTHER_CATEGORY};
use modstudio_ui_kit::motion::OneShotTransition;
use modstudio_ui_kit::theme::ThemeManager;

use super::ModStudioApp;
use crate::features::settings::SettingsSection;
use crate::features::workbench::WorkbenchSubTab;
use crate::open_path_detached;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppPage {
    Mods,
    Workbench,
    GameBanana,
    AyakaMods,
    Logs,
    Settings,
}

#[derive(PartialEq, Eq)]
pub(super) enum HistoryEntry {
    Page(AppPage),
    Category(String),
    Settings(SettingsSection),
    Workbench(WorkbenchSubTab),
}

impl HistoryEntry {
    pub(super) fn page(&self) -> AppPage {
        match self {
            Self::Page(page) => *page,
            Self::Category(_) => AppPage::Mods,
            Self::Settings(_) => AppPage::Settings,
            Self::Workbench(_) => AppPage::Workbench,
        }
    }
}

impl AppPage {
    pub(super) fn for_open(config: &AppConfigData, previous: Option<Self>) -> Self {
        let target = previous
            .filter(|_| !config.reopen_default_page)
            .unwrap_or(match config.default_page {
                DefaultPage::Mods => Self::Mods,
                DefaultPage::Workbench => Self::Workbench,
                DefaultPage::GameBanana => Self::GameBanana,
                DefaultPage::AyakaMods => Self::AyakaMods,
            });
        if target.available(config) { target } else { Self::Mods }
    }

    pub(super) fn available(self, config: &AppConfigData) -> bool {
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
        let config = super::Session::config(cx);
        if self.active_page == page || !page.available(config) {
            return;
        }
        self.record_navigation(cx);
        self.activate_page(page, window, cx);
    }

    pub(super) fn current_location(&self, cx: &App) -> HistoryEntry {
        match self.active_page {
            AppPage::Mods => HistoryEntry::Category(self.pages.library.read(cx).selected_category.clone()),
            AppPage::Settings => HistoryEntry::Settings(
                self.pages
                    .settings
                    .as_ref()
                    .map_or(SettingsSection::General, |page| page.read(cx).section),
            ),
            AppPage::Workbench => HistoryEntry::Workbench(
                self.pages
                    .workbench
                    .as_ref()
                    .map_or(self.pages.initial_tab, |page| page.read(cx).tab),
            ),
            page => HistoryEntry::Page(page),
        }
    }

    pub(crate) fn record_navigation(&mut self, cx: &App) {
        if self.active_page.available(super::Session::config(cx)) {
            self.pages.back_stack.push(self.current_location(cx));
        }
        self.pages.forward_stack.clear();
    }

    pub(super) fn navigate_history(
        &mut self,
        direction: NavigationDirection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.top_overlay.is_some() {
            if direction == NavigationDirection::Back {
                self.dismiss_overlay(cx);
            }
            return;
        }
        if modstudio_ui_kit::dropdown::has_mounted_dropdown(cx) {
            if direction == NavigationDirection::Back {
                modstudio_ui_kit::dropdown::dismiss_dropdown(window, cx);
            }
            return;
        }
        if self.visible_page().is_none() {
            return;
        }
        let current = self.current_location(cx);
        let config = super::Session::config(cx);
        let pages = &mut self.pages;
        let (from, to) = match direction {
            NavigationDirection::Back => (&mut pages.back_stack, &mut pages.forward_stack),
            NavigationDirection::Forward => (&mut pages.forward_stack, &mut pages.back_stack),
        };
        while let Some(target) = from.pop() {
            if target == current {
                continue;
            }
            let page = target.page();
            if !page.available(config) {
                continue;
            }
            if let HistoryEntry::Category(name) = &target
                && !matches!(name.as_str(), ALL_CATEGORY | OTHER_CATEGORY)
                && !config.categories.iter().any(|item| item.trim() == name)
            {
                continue;
            }
            to.push(current);
            if page != self.active_page {
                self.activate_page(page, window, cx);
            }
            match target {
                HistoryEntry::Category(name) if self.pages.library.read(cx).selected_category != name => {
                    self.apply_library_category(&name, window, cx);
                }
                HistoryEntry::Settings(section) => {
                    let settings = self.settings_page(window, cx);
                    if settings.read(cx).section != section {
                        settings.update(cx, |page, cx| page.select_section(section, window, cx));
                    }
                }
                HistoryEntry::Workbench(tab) => {
                    self.workbench_page(window, cx)
                        .update(cx, |page, cx| page.select_tab(tab, cx));
                }
                _ => {}
            }
            break;
        }
    }

    fn activate_page(&mut self, page: AppPage, window: &mut Window, cx: &mut Context<Self>) {
        if self.active_page == AppPage::Settings {
            self.flush_current_settings_section(window, cx);
        }
        let now = cx.background_executor().now();
        if self.top_overlay.is_none() && !modstudio_ui_kit::dropdown::has_mounted_dropdown(cx) {
            window.focus(&self.focus_handle, cx);
        }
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
