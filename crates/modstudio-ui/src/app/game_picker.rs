use modstudio_community::DownloadTaskStatus;
use modstudio_core::config::AppConfigData;
use modstudio_core::logger::AppLogger;
use nyui::components::{Button, IconSource, Select, SelectMenu};
use nyui::gpui::assets::IconName;
use nyui::gpui::{
    self,
    Anchor,
    Context,
    InteractiveElement as _,
    IntoElement,
    MouseButton,
    ObjectFit,
    ParentElement as _,
    StatefulInteractiveElement as _,
    Styled as _,
    StyledImage as _,
    Window,
    div,
    img,
    px,
    relative,
};
use nyui::theme::ThemeManager;

use super::session::GameChoice;
use super::{AppPage, ModStudioApp, PageCache, Session};
use crate::assets::svg_icon;
use crate::integrations::webview::WebViewSlot;
use crate::motion::{InteractionHost as _, mix_color};

impl GameChoice {
    pub(super) fn menu_icon(&self) -> IconSource {
        match &self.icon {
            Some(icon) => icon.clone().into(),
            None => "icons/gamepad-2.svg".into(),
        }
    }

    fn logo(&self, scale: f32, cx: &gpui::App) -> gpui::Div {
        let colors = crate::themes::current(cx).colors;
        div().flex().items_center().justify_center().child(match &self.logo {
            Some(image) => img(image.clone())
                .size(relative(scale))
                .object_fit(ObjectFit::Contain)
                .into_any_element(),
            None => svg_icon("icons/gamepad-2.svg", 22., colors.canvas).into_any_element(),
        })
    }
}

impl ModStudioApp {
    pub(super) fn render_game_button(&self, cx: &mut Context<Self>) -> impl IntoElement+use<> {
        let session = cx.global::<Session>();
        let game = &session.games[session.game];
        let trigger_name = format!("切换游戏，当前为{}", game.rules.name);
        let sample = self.interaction_sample("hdr-switch-game");
        let logo = game
            .logo(sample.press_scale(), cx)
            .debug_selector(|| "hdr-game-logo".into())
            .flex_1()
            .min_w_0()
            .h_full();
        let mut menu = SelectMenu::single(
            "game",
            session.game,
            cx.listener(|this, &index, window, cx| {
                this.choose_game(index, window, cx);
            }),
        )
        .radio()
        .min_width(px(144.))
        .max_height(px(320.));
        for (index, choice) in session.games.iter().enumerate() {
            let id = format!("game-{}", choice.rules.id);
            let name = choice.rules.name.clone();
            menu = menu.option_with_icon(id, name, index, choice.menu_icon());
        }
        let on_hover = Self::bind_hover(cx, "hdr-switch-game");
        let on_down = Self::bind_press_down(cx, "hdr-switch-game");
        let on_up = Self::bind_press_up(cx, "hdr-switch-game");
        Select::new(Button::new("hdr-switch-game"), trigger_name)
            .anchor(Anchor::TopRight)
            .focus_handle(self.game_focus.clone())
            .trigger_with(move |_, open, _, cx| {
                let theme = &crate::themes::current(cx);
                let colors = theme.colors;
                let d = theme.dimensions;
                let active = if open { 1. } else { sample.hover_fast };
                let arrow = if open {
                    IconName::ChevronUp
                } else {
                    IconName::ChevronDown
                };
                div()
                    .id("hdr-switch-game")
                    .debug_selector(|| "hdr-switch-game".into())
                    .flex()
                    .items_center()
                    .flex_shrink_0()
                    .rounded(d.control_radius)
                    .border(d.border)
                    .child(logo)
                    .child(
                        gpui::svg()
                            .debug_selector(|| "hdr-switch-game-arrow".into())
                            .path(arrow.path())
                            .size(d.icon)
                            .flex_shrink_0()
                            .text_color(colors.canvas),
                    )
                    .focus_visible(|s| s.shadow(d.focus_ring(colors.canvas)))
                    .w(px(104.))
                    .h(px(38.))
                    .px(d.compact_gap)
                    .gap(d.compact_gap / 2.)
                    .border_color(mix_color(colors.inverse_border, colors.canvas, active))
                    .bg(mix_color(colors.inverse_panel, colors.inverse_hover, active))
                    .cursor_pointer()
                    .on_hover(on_hover)
                    .on_mouse_down(MouseButton::Left, on_down)
                    .on_mouse_up(MouseButton::Left, on_up)
            })
            .menu(menu)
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
            || self.pages.workbench.as_ref().is_some_and(|p| p.read(cx).project_busy())
        {
            self.show_toast(false, "请等待当前操作完成后再切换游戏。", cx);
            return;
        }
        if self.active_page == AppPage::Settings && !self.flush_current_settings_section(window, cx) {
            return;
        }
        if self.pages.settings.as_ref().is_some_and(|p| p.read(cx).ini_dirty(cx)) {
            self.show_toast(false, "请先保存或重新加载当前游戏的配置。", cx);
            return;
        }
        let choice = &cx.global::<Session>().games[index];
        let theme = choice.theme.clone();
        let result = if cfg!(test) {
            Ok(AppConfigData::defaults(choice.rules.clone()))
        } else {
            AppConfigData::load(&Session::config(cx).config_path, std::slice::from_ref(&choice.rules))
        };
        let result = result.and_then(|config| {
            ThemeManager::switch_to(&theme, cx).map_err(|error| anyhow::anyhow!("应用游戏主题失败：{error:?}"))?;
            Ok(config)
        });
        let config = match result {
            Ok(config) => config,
            Err(error) => {
                let message = format!("切换游戏失败：{error:#}");
                AppLogger::global().error(&message);
                self.show_toast(false, message, cx);
                return;
            },
        };
        self.hide_page(cx);
        self.ayakamods_webview = WebViewSlot::Empty;
        let session = cx.global_mut::<Session>();
        if let Some(page) = self.pages.community.take() {
            self.communities.insert(session.config.game.id.clone(), page);
        }
        let background_path_changed = config.bg_service_exe != session.config.bg_service_exe;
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
            self.sync_background(background_path_changed, cx);
            AppLogger::global().info(format!("已切换到「{}」。", config.game.name));
        }
        cx.notify();
    }
}
