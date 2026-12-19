use super::{AppPage, ModStudioApp, PageCache, Session, session::GameChoice};
use crate::assets::svg_icon;
use crate::integrations::webview::WebViewSlot;
use gpui::{
    Anchor, Context, InteractiveElement as _, IntoElement, MouseButton, ObjectFit,
    ParentElement as _, StatefulInteractiveElement as _, Styled as _, StyledImage as _, Window,
    div, img, px, relative,
};
use modstudio_community::DownloadTaskStatus;
use modstudio_core::{config::AppConfigData, logger::AppLogger};
use modstudio_ui_kit::button::Button;
use modstudio_ui_kit::dropdown::{Dropdown, DropdownMenu, DropdownMenuState, MenuKey};
use modstudio_ui_kit::motion::{InteractionHost as _, mix_color};
use modstudio_ui_kit::theme::ThemeManager;

impl GameChoice {
    fn logo(&self, scale: f32, cx: &gpui::App) -> gpui::Div {
        let colors = ThemeManager::current(cx).colors;
        div()
            .flex()
            .items_center()
            .justify_center()
            .child(match &self.logo {
                Some(image) => img(image.clone())
                    .size(relative(scale))
                    .object_fit(ObjectFit::Contain)
                    .into_any_element(),
                None => svg_icon("icons/gamepad-2.svg", 22., colors.canvas).into_any_element(),
            })
    }
}

impl ModStudioApp {
    pub(super) fn render_game_button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let session = cx.global::<Session>();
        let game = &session.games[session.game];
        let theme = ThemeManager::current(cx);
        let colors = theme.colors;
        let d = theme.dimensions;
        let open = self.game_picker.is_open();
        let sample = self.interaction_sample("hdr-switch-game");
        let active = if open { 1. } else { sample.hover_fast };
        let logo = game
            .logo(sample.press_scale(), cx)
            .debug_selector(|| "hdr-game-logo".into())
            .flex_1()
            .min_w_0()
            .h_full();
        Dropdown::new(
            Button::new("hdr-switch-game"),
            format!("切换游戏，当前为{}", game.rules.name),
        )
        .trigger(open)
        .with_content(logo, theme, colors.canvas)
        .track_focus(&self.game_focus)
        .focus_visible(|s| s.shadow(d.focus_ring(colors.canvas)))
        .w(px(104.))
        .h(px(38.))
        .px(d.compact_gap)
        .gap(d.compact_gap / 2.)
        .border_color(mix_color(colors.inverse_border, colors.canvas, active))
        .bg(mix_color(
            colors.inverse_panel,
            colors.inverse_hover,
            active,
        ))
        .cursor_pointer()
        .on_hover(Self::bind_hover(cx, "hdr-switch-game"))
        .on_mouse_down(
            MouseButton::Left,
            Self::bind_press_down(cx, "hdr-switch-game"),
        )
        .on_mouse_up(
            MouseButton::Left,
            Self::bind_press_up(cx, "hdr-switch-game"),
        )
        .on_click(cx.listener(|this, event: &gpui::ClickEvent, window, cx| {
            window.focus(&this.game_focus, cx);
            let index = cx.global::<Session>().game;
            let menu = DropdownMenuState::new(index, event.is_keyboard(), cx);
            this.game_picker.open(menu, cx.background_executor().now());
            this.sync_webview_airspace(cx);
            cx.notify();
        }))
    }

    pub(super) fn render_game_menu(
        &self,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let frame = self.game_picker.sample(self.frame_now)?;
        let session = cx.global::<Session>();
        let mut menu = DropdownMenu::single(
            "game",
            session.game,
            cx.listener(|this, &index, window, cx| {
                this.choose_game(index, window, cx);
            }),
        )
        .min_width(px(144.))
        .max_height(px(320.));
        for (index, game) in session.games.iter().enumerate() {
            let id = format!("game-{}", game.rules.id);
            let name = game.rules.name.clone();
            menu = match &game.icon {
                Some(icon) => menu.option_with_image(id, name, index, icon.clone()),
                None => menu.option_with_icon(id, name, index, "icons/gamepad-2.svg"),
            };
        }
        Some(menu.overlay(
            self.game_anchor.get(),
            Anchor::TopRight,
            frame,
            |this| &mut this.game_picker,
            window,
            cx,
        ))
    }

    pub(super) fn handle_game_key(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let count = cx.global::<Session>().games.len();
        let action = self
            .game_picker
            .active_mut()
            .and_then(|menu| menu.handle_key(key, count, cx));
        match action {
            Some(MenuKey::Move) => cx.notify(),
            Some(MenuKey::Select(index)) => {
                self.game_picker.close(cx.background_executor().now());
                self.choose_game(index, window, cx);
            }
            None => return false,
        }
        true
    }

    fn choose_game(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        let session = cx.global::<Session>();
        if index == session.game {
            return;
        }
        if session.busy_activity.is_some()
            || session.file_dialog_open
            || self.webview_building
            || self.pages.community.as_ref().is_some_and(|page| {
                page.read(cx).download_tasks.iter().any(|task| {
                    matches!(
                        task.status,
                        DownloadTaskStatus::Importing | DownloadTaskStatus::Installing
                    )
                })
            })
            || self
                .pages
                .workbench
                .as_ref()
                .is_some_and(|p| p.read(cx).project_busy())
        {
            self.show_toast(false, "请等待当前操作完成后再切换游戏。", cx);
            return;
        }
        if self.active_page == AppPage::Settings && !self.flush_current_settings_section(window, cx)
        {
            return;
        }
        if self
            .pages
            .settings
            .as_ref()
            .is_some_and(|p| p.read(cx).ini_dirty(cx))
        {
            self.show_toast(false, "请先保存或重新加载当前游戏的配置。", cx);
            return;
        }
        let choice = &cx.global::<Session>().games[index];
        let theme = choice.theme;
        let result = if cfg!(test) {
            Ok(AppConfigData::defaults(choice.rules.clone()))
        } else {
            AppConfigData::load(
                &Session::config(cx).config_path,
                std::slice::from_ref(&choice.rules),
            )
        };
        let result = result.and_then(|config| {
            ThemeManager::switch_to(theme, window, cx)
                .map_err(|error| anyhow::anyhow!("应用游戏主题失败：{error:?}"))?;
            Ok(config)
        });
        let config = match result {
            Ok(config) => config,
            Err(error) => {
                let message = format!("切换游戏失败：{error:#}");
                AppLogger::global().error(&message);
                self.show_toast(false, message, cx);
                return;
            }
        };
        self.hide_page(cx);
        self.ayakamods_webview = WebViewSlot::Empty;
        let session = cx.global_mut::<Session>();
        if let Some(page) = self.pages.community.take() {
            self.communities
                .insert(session.config.game.id.clone(), page);
        }
        let background_changed = config.bg_service_exe != session.config.bg_service_exe;
        session.game = index;
        session.config = config.clone();
        self.pages = PageCache::new(&config, self.pages.history.clone(), window, cx);
        self.pages.community = self.communities.remove(&config.game.id);
        if !self.active_page.available(&config) {
            self.switch_page(AppPage::Mods, window, cx);
        }
        if !cfg!(test) {
            self.watch_game_process(cx);
            self.refresh_mod_library(None, cx);
            if background_changed {
                self.reconnect_background(cx);
            }
            AppLogger::global().info(format!("已切换到「{}」。", config.game.name));
        }
        cx.notify();
    }
}
