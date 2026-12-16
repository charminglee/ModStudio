use super::{AppPage, ModStudioApp, PageCache, Session, session::GameChoice};
use crate::assets::svg_icon;
use crate::graphics::{popup_menu_separator, popup_menu_surface};
use crate::integrations::webview::WebViewSlot;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    Anchor, Context, InteractiveElement as _, IntoElement, MouseButton, ObjectFit,
    ParentElement as _, Role, StatefulInteractiveElement as _, Styled as _, StyledImage as _,
    Window, anchored, div, img, point, px, relative,
};
use modstudio_community::DownloadTaskStatus;
use modstudio_core::{config::AppConfigData, logger::AppLogger};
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
        div()
            .id("hdr-switch-game")
            .debug_selector(|| "hdr-switch-game".into())
            .role(Role::Button)
            .aria_label(format!("切换游戏，当前为{}", game.rules.name))
            .aria_expanded(open)
            .track_focus(&self.game_focus)
            .focus_visible(|s| s.shadow(d.focus_ring(colors.canvas)))
            .w(px(104.))
            .h(px(38.))
            .flex_shrink_0()
            .rounded(d.control_radius)
            .border(d.border)
            .border_color(mix_color(colors.inverse_border, colors.canvas, active))
            .bg(mix_color(
                colors.inverse_panel,
                colors.inverse_hover,
                active,
            ))
            .flex()
            .items_center()
            .justify_center()
            .gap(d.compact_gap)
            .child(
                game.logo(sample.press_scale(), cx)
                    .w(px(72.))
                    .h(px(32.))
                    .flex_shrink_0(),
            )
            .child(svg_icon(
                if open {
                    "icons/chevron-up.svg"
                } else {
                    "icons/chevron-down.svg"
                },
                15.,
                colors.canvas,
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
            .on_click(cx.listener(|this, _, window, cx| {
                window.focus(&this.game_focus, cx);
                let index = cx.global::<Session>().game;
                this.game_picker.open(index, cx.background_executor().now());
                this.game_scroll.scroll_to_item(index);
                this.sync_webview_airspace(cx);
                cx.notify();
            }))
    }

    pub(super) fn render_game_menu(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let frame = self.game_picker.sample(self.frame_now)?;
        let theme = ThemeManager::current(cx);
        let colors = theme.colors;
        let d = theme.dimensions;
        let session = cx.global::<Session>();
        let title = div()
            .debug_selector(|| "game-menu-title".into())
            .mx(d.compact_gap)
            .px(d.gap)
            .py(d.small_gap)
            .text_size(theme.typography.body)
            .line_height(theme.typography.line_height)
            .child("切换游戏");
        let options = div()
            .id("game-options")
            .debug_selector(|| "game-options".into())
            .role(Role::Menu)
            .aria_label("切换游戏")
            .flex()
            .flex_col()
            .gap(d.gap)
            .px(d.gap)
            .py(d.compact_gap)
            .max_h(px(320.))
            .overflow_y_scroll()
            .track_scroll(&self.game_scroll)
            .children(session.games.iter().enumerate().map(|(index, game)| {
                let checked = index == session.game;
                let focused = index == *frame.value;
                div()
                    .id(("game-option", index))
                    .debug_selector(|| format!("game-{}", game.rules.id))
                    .role(Role::MenuItemRadio)
                    .aria_label(game.rules.name.clone())
                    .aria_toggled(checked.into())
                    .h(px(44.))
                    .w_full()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .pl(d.small_gap)
                    .gap(d.small_gap)
                    .child(div().w(d.check_size).flex_shrink_0().when(checked, |slot| {
                        slot.child(svg_icon(
                            "icons/check.svg",
                            d.check_size.into(),
                            colors.text,
                        ))
                    }))
                    .child(
                        game.logo(1., cx)
                            .h_full()
                            .w_0()
                            .flex_1()
                            .px(d.compact_gap)
                            .rounded(d.control_radius)
                            .border(d.border * 2.)
                            .border_color(if focused {
                                colors.focus
                            } else {
                                colors.inverse_panel
                            })
                            .bg(if focused {
                                colors.inverse_hover
                            } else {
                                colors.inverse_panel
                            }),
                    )
                    .when(!frame.exiting, |row| {
                        row.cursor_pointer()
                            .on_hover(cx.listener(move |this, &hovered: &bool, _, cx| {
                                if hovered && let Some(current) = this.game_picker.active_mut() {
                                    *current = index;
                                    cx.notify();
                                }
                            }))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.choose_game(index, window, cx);
                            }))
                    })
            }));
        Some(
            anchored()
                .anchor(Anchor::TopRight)
                .attach(self.game_anchor.get(), Anchor::BottomRight)
                .offset(point(px(0.), d.small_gap))
                .snap_to_window_with_margin(d.gap)
                .child(popup_menu_surface(
                    theme,
                    144.,
                    frame.progress,
                    frame.exiting,
                    div()
                        .id("game-menu")
                        .flex()
                        .flex_col()
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .child(title)
                        .child(popup_menu_separator(&colors))
                        .child(options),
                )),
        )
    }

    pub(super) fn handle_game_key(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(index) = self.game_picker.active_mut() else {
            return false;
        };
        let count = cx.global::<Session>().games.len();
        match key {
            "down" => *index = (*index + 1) % count,
            "up" => *index = (*index + count - 1) % count,
            "home" => *index = 0,
            "end" => *index = count - 1,
            "enter" | "space" => {
                let selected = *index;
                self.choose_game(selected, window, cx);
                return true;
            }
            _ => return false,
        }
        self.game_scroll.scroll_to_item(*index);
        cx.notify();
        true
    }

    fn choose_game(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.game_picker.close(cx.background_executor().now());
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
            self.refresh_mod_library(None, cx);
            if background_changed {
                self.reconnect_background(cx);
            }
            AppLogger::global().info(format!("已切换到「{}」。", config.game.name));
        }
        cx.notify();
    }
}
