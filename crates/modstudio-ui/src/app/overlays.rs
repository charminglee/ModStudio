use crate::app::modals::render_active_modal;
use crate::features::community::{
    render_card_menu, render_download_drawer, render_gamebanana_detail_overlay, render_gamebanana_lightbox_overlay,
};
use crate::features::library::{
    render_batch_menu_overlay, render_mod_context_menu_overlay, render_mod_detail_overlay,
    render_more_menu_overlay,
};
use crate::features::settings::{SettingsSection, render_group_picker};
use crate::{AppPage, ModStudioApp};
use gpui::base::FocusTrapElement as _;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Context, Focusable as _, InteractiveElement as _, IntoElement, KeyDownEvent,
    ParentElement as _, StatefulInteractiveElement as _, Styled as _, Window, div,
};
use smallvec::SmallVec;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Overlay {
    ModDetail,
    MoreMenu,
    BatchMenu,
    ContextMenu,
    GroupPicker,
    GamePicker,
    GameBananaCardMenu,
    GameBananaDetail,
    GameBananaLightbox,
    Downloads,
    Drag,
    Modal,
}

impl ModStudioApp {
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

    pub(super) fn dismiss_overlay(&mut self, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        match self.top_overlay {
            Some(Overlay::Modal) => self.close_modal(cx),
            Some(Overlay::Downloads) => {
                if let Some(page) = &self.pages.community {
                    page.update(cx, |page, _| page.close_drawer(now));
                }
                self.sync_webview_airspace(cx);
            }
            Some(Overlay::GameBananaLightbox) => {
                if let Some(page) = &self.pages.community {
                    page.update(cx, |page, cx| page.close_gamebanana_lightbox(cx));
                }
                return;
            }
            Some(Overlay::GameBananaCardMenu) => {
                if let Some(page) = &self.pages.community {
                    page.update(cx, |page, _| page.card_menu.close(now));
                }
            }
            Some(Overlay::GameBananaDetail) => {
                if let Some(page) = &self.pages.community {
                    page.update(cx, |page, cx| page.close_gamebanana_detail(cx));
                }
                return;
            }
            Some(Overlay::GamePicker) => self.game_picker.close(now),
            Some(Overlay::GroupPicker) => {
                if let Some(page) = &self.pages.settings {
                    page.update(cx, |page, cx| {
                        page.group_picker.close(now);
                        cx.notify();
                    });
                }
            }
            Some(Overlay::ContextMenu) => self
                .pages
                .library
                .update(cx, |page, _| page.close_context_menu(now)),
            Some(Overlay::BatchMenu) => self
                .pages
                .library
                .update(cx, |page, _| page.close_batch_invalid_menu(now)),
            Some(Overlay::MoreMenu) => self
                .pages
                .library
                .update(cx, |page, _| page.close_detail_more(now)),
            Some(Overlay::ModDetail) => self
                .pages
                .library
                .update(cx, |page, _| page.close_detail(now)),
            _ => return,
        }
        cx.notify();
    }

    pub(super) fn capture_overlay_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.top_overlay == Some(Overlay::Modal)
            && event.keystroke.key == "enter"
            && !event.keystroke.modifiers.modified()
            && (self.overlay_focus.is_focused(window)
                || (self.modal.text_input.focus_handle(cx).is_focused(window)
                    && !self.modal.text_input.read(cx).is_composing()))
        {
            window.prevent_default();
            cx.stop_propagation();
            if !event.is_held {
                self.confirm_modal(window, cx);
            }
            return;
        }
        if self.top_overlay == Some(Overlay::GamePicker)
            && self.handle_game_key(&event.keystroke.key, window, cx)
        {
            window.prevent_default();
            cx.stop_propagation();
            return;
        }
        if self.top_overlay == Some(Overlay::GameBananaLightbox) {
            match event.keystroke.key.as_str() {
                "left" => {
                    if let Some(page) = &self.pages.community {
                        page.update(cx, |page, cx| page.step_gamebanana_lightbox(-1, cx));
                    }
                    window.prevent_default();
                    cx.stop_propagation();
                    return;
                }
                "right" => {
                    if let Some(page) = &self.pages.community {
                        page.update(cx, |page, cx| page.step_gamebanana_lightbox(1, cx));
                    }
                    window.prevent_default();
                    cx.stop_propagation();
                    return;
                }
                _ => {}
            }
        }
        if event.keystroke.key != "escape" {
            return;
        }
        let closed_submenu = self.top_overlay == Some(Overlay::GameBananaCardMenu)
            && self.pages.community.as_ref().is_some_and(|page| {
                page.update(cx, |page, _| {
                    page.card_menu.active_mut().and_then(|menu| menu.files_anchor.take()).is_some()
                })
            });
        if closed_submenu {
            cx.notify();
        } else {
            self.dismiss_overlay(cx);
        }
        window.prevent_default();
        cx.stop_propagation();
    }

    pub(super) fn render_overlays(
        &mut self,
        drag_overlay: Option<impl IntoElement>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (SmallVec<[AnyElement; 4]>, bool) {
        // 以实际挂载的绘制顺序决定输入归属。退场快照也独占命中区域，直到完全卸载。
        let mut layers = SmallVec::<[(Overlay, bool, AnyElement); 4]>::new();
        if !self.chrome_hidden && self.active_page == AppPage::Mods {
            self.pages.library.update(cx, |page, cx| {
                if let Some(detail) = render_mod_detail_overlay(page, cx) {
                    layers.push((
                        Overlay::ModDetail,
                        !page.is_detail_open(),
                        detail.into_any_element(),
                    ));
                }
                if let Some(menu) = render_more_menu_overlay(page, cx) {
                    layers.push((
                        Overlay::MoreMenu,
                        !page.is_detail_more_open(),
                        menu.into_any_element(),
                    ));
                }
                if let Some(menu) = render_batch_menu_overlay(page, cx) {
                    layers.push((
                        Overlay::BatchMenu,
                        !page.is_batch_invalid_menu_open(),
                        menu.into_any_element(),
                    ));
                }
                if let Some(menu) = render_mod_context_menu_overlay(page, window, cx) {
                    layers.push((
                        Overlay::ContextMenu,
                        !page.is_context_menu_open(),
                        menu.into_any_element(),
                    ));
                }
            });
        }
        if !self.chrome_hidden
            && matches!(self.active_page, AppPage::GameBanana | AppPage::AyakaMods | AppPage::Mods)
            && let Some(page) = &self.pages.community
        {
            page.update(cx, |page, cx| {
                if self.active_page == AppPage::GameBanana {
                    if let Some(menu) = render_card_menu(page, cx) {
                        layers.push((
                            Overlay::GameBananaCardMenu,
                            !page.card_menu.is_open(),
                            menu.into_any_element(),
                        ));
                    }
                    let vp = window.viewport_size();
                    let vw = f32::from(vp.width);
                    let vh = f32::from(vp.height);
                    if let Some(detail) = render_gamebanana_detail_overlay(page, &self.pages.library, vw, vh, cx) {
                        layers.push((
                            Overlay::GameBananaDetail,
                            !page.is_detail_open(),
                            detail.into_any_element(),
                        ));
                    }
                    if let Some(lightbox) = render_gamebanana_lightbox_overlay(page, vw, vh, cx) {
                        layers.push((
                            Overlay::GameBananaLightbox,
                            !page.is_lightbox_open(),
                            lightbox.into_any_element(),
                        ));
                    }
                }
                if let Some(drawer) = render_download_drawer(page, cx) {
                    layers.push((
                        Overlay::Downloads,
                        !page.is_drawer_open(),
                        drawer.into_any_element(),
                    ));
                }
            });
        }
        if !self.chrome_hidden
            && self.active_page == AppPage::Settings
            && let Some(settings) = &self.pages.settings
            && settings.read(cx).section == SettingsSection::Preferences
            && let Some(picker) =
                settings.update(cx, |page, cx| render_group_picker(page, window, cx))
        {
            layers.push((
                Overlay::GroupPicker,
                !settings.read(cx).group_picker.is_open(),
                picker.into_any_element(),
            ));
        }
        if let Some(menu) = self.render_game_menu(window, cx) {
            layers.push((
                Overlay::GamePicker,
                !self.game_picker.is_open(),
                menu.into_any_element(),
            ));
        }
        if let Some(drag) = drag_overlay {
            layers.push((
                Overlay::Drag,
                !self.drag_overlay.is_open(),
                drag.into_any_element(),
            ));
        }
        if let Some(modal) = render_active_modal(self, cx) {
            layers.push((
                Overlay::Modal,
                !self.modal.is_open(),
                modal.into_any_element(),
            ));
        }
        let top = layers.last().map(|(kind, _, _)| *kind);
        let exiting = layers.last().is_some_and(|(_, exiting, _)| *exiting);
        self.sync_overlay_focus(top, window, cx);
        let overlays = layers
            .into_iter()
            .map(|(kind, _, content)| {
                let layer = div()
                    .id(("overlay", kind as usize))
                    .absolute()
                    .inset_0()
                    .occlude()
                    .when(
                        matches!(
                            kind,
                            Overlay::MoreMenu
                                | Overlay::BatchMenu
                                | Overlay::ContextMenu
                                | Overlay::GameBananaCardMenu
                                | Overlay::GamePicker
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
                    .child(content);
                if Some(kind) != top {
                    return layer.into_any_element();
                }
                if kind == Overlay::Modal {
                    return gpui::base::Dialog::new(cx)
                        .focus_handle(self.overlay_focus.clone())
                        .close_on_escape(false)
                        .close_on_backdrop_press(false)
                        .popup(
                            layer
                                .when(exiting, |el| el.child(div().absolute().inset_0().occlude())),
                        )
                        .into_any_element();
                }
                layer
                    .tab_group()
                    .focus_trap("modstudio-overlay", &self.overlay_focus)
                    .into_any_element()
            })
            .collect::<SmallVec<[_; 4]>>();

        (overlays, exiting)
    }
}
