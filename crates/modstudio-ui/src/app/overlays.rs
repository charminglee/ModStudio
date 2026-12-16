use crate::views::community::render_download_drawer;
use crate::views::gamebanana_detail::{
    render_gamebanana_detail_overlay, render_gamebanana_lightbox_overlay,
};
use crate::views::mod_library::{
    render_batch_menu_overlay, render_mod_context_menu_overlay, render_mod_detail_overlay,
    render_more_menu_overlay,
};
use crate::views::modals::render_active_modal;
use crate::views::settings::{SettingsSection, render_group_picker};
use crate::{AppPage, ModStudioApp};
use gpui::base::FocusTrapElement as _;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Context, Focusable as _, InteractiveElement as _, IntoElement, KeyDownEvent,
    ParentElement as _, StatefulInteractiveElement as _, Styled as _, Window, div,
};
use smallvec::SmallVec;
use std::time::Instant;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Overlay {
    ModDetail,
    MoreMenu,
    BatchMenu,
    ContextMenu,
    GroupPicker,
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

    fn dismiss_overlay(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        let reduced = self.reduced_motion;
        match self.top_overlay {
            Some(Overlay::Modal) => self.close_modal(cx),
            Some(Overlay::Downloads) => {
                self.community.close_drawer(now, reduced);
                self.sync_webview_airspace(cx);
            }
            Some(Overlay::GameBananaLightbox) => {
                self.close_gamebanana_lightbox(cx);
                return;
            }
            Some(Overlay::GameBananaDetail) => {
                self.close_gamebanana_detail(cx);
                return;
            }
            Some(Overlay::GroupPicker) => self.settings.group_picker.close(now, reduced),
            Some(Overlay::ContextMenu) => self.mod_lib.close_context_menu(now, reduced),
            Some(Overlay::BatchMenu) => self.mod_lib.close_batch_invalid_menu(now, reduced),
            Some(Overlay::MoreMenu) => self.mod_lib.close_detail_more(now, reduced),
            Some(Overlay::ModDetail) => self.mod_lib.close_detail(now, reduced),
            _ => return,
        }
        cx.notify();
    }

    pub(super) fn capture_overlay_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.top_overlay == Some(Overlay::GameBananaLightbox) {
            match event.keystroke.key.as_str() {
                "left" => {
                    self.step_gamebanana_lightbox(-1, cx);
                    window.prevent_default();
                    cx.stop_propagation();
                    return;
                }
                "right" => {
                    self.step_gamebanana_lightbox(1, cx);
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
        self.dismiss_overlay(cx);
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
            if let Some(detail) = render_mod_detail_overlay(self, cx) {
                layers.push((
                    Overlay::ModDetail,
                    !self.mod_lib.is_detail_open(),
                    detail.into_any_element(),
                ));
            }
            if let Some(menu) = render_more_menu_overlay(self, cx) {
                layers.push((
                    Overlay::MoreMenu,
                    !self.mod_lib.is_detail_more_open(),
                    menu.into_any_element(),
                ));
            }
            if let Some(menu) = render_batch_menu_overlay(self, cx) {
                layers.push((
                    Overlay::BatchMenu,
                    !self.mod_lib.is_batch_invalid_menu_open(),
                    menu.into_any_element(),
                ));
            }
            if let Some(menu) = render_mod_context_menu_overlay(self, cx) {
                layers.push((
                    Overlay::ContextMenu,
                    !self.mod_lib.is_context_menu_open(),
                    menu.into_any_element(),
                ));
            }
        }
        if !self.chrome_hidden && self.active_page == AppPage::GameBanana {
            let vp = window.viewport_size();
            let vw = f32::from(vp.width);
            let vh = f32::from(vp.height);
            if let Some(detail) = render_gamebanana_detail_overlay(self, vw, vh, cx) {
                layers.push((
                    Overlay::GameBananaDetail,
                    !self.community.is_detail_open(),
                    detail.into_any_element(),
                ));
            }
            if let Some(lightbox) = render_gamebanana_lightbox_overlay(self, vw, vh, cx) {
                layers.push((
                    Overlay::GameBananaLightbox,
                    !self.community.is_lightbox_open(),
                    lightbox.into_any_element(),
                ));
            }
        }
        if !self.chrome_hidden
            && matches!(self.active_page, AppPage::GameBanana | AppPage::AyakaMods)
            && let Some(drawer) = render_download_drawer(self, cx)
        {
            layers.push((
                Overlay::Downloads,
                !self.community.is_drawer_open(),
                drawer.into_any_element(),
            ));
        }
        if !self.chrome_hidden
            && self.active_page == AppPage::Settings
            && self.settings.section == SettingsSection::Preferences
            && let Some(picker) = render_group_picker(self, window, cx)
        {
            layers.push((
                Overlay::GroupPicker,
                !self.settings.group_picker.is_open(),
                picker.into_any_element(),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Session;
    use crate::views::modals::ActiveModal;
    use gpui::{
        AppContext as _, Entity, Modifiers, MouseButton, Render, ScrollDelta, ScrollEvent,
        VisualTestContext, point, px, size,
    };
    use modstudio_core::window_state::SavedWindowState;

    struct Fixture {
        app: Entity<ModStudioApp>,
        hits: usize,
        _runtime: tokio::runtime::Runtime,
    }

    impl Render for Fixture {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .size_full()
                .on_any_mouse_down(cx.listener(|this, _, _, _| this.hits += 1))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, _, _, _| this.hits += 1),
                )
                .on_mouse_up(
                    MouseButton::Right,
                    cx.listener(|this, _, _, _| this.hits += 1),
                )
                .on_scroll(cx.listener(|this, _, _, _| this.hits += 1))
                .child(self.app.clone())
        }
    }

    struct TestWindow {
        app: Entity<ModStudioApp>,
        fixture: Entity<Fixture>,
    }

    impl TestWindow {
        fn open(cx: &mut gpui::TestAppContext) -> (Self, &mut VisualTestContext) {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            cx.update(|cx| {
                gpui::init(cx);
                Session::start(rt.handle().clone(), cx);
            });
            let mut handles = None;
            let (_, cx) = cx.add_window_view(|window, cx| {
                let app = cx.new(|cx| ModStudioApp::new(window, cx, SavedWindowState::default()));
                let fixture = cx.new(|_| Fixture {
                    app: app.clone(),
                    hits: 0,
                    _runtime: rt,
                });
                handles = Some((app, fixture.clone()));
                gpui::base::Root::new(fixture, window, cx)
            });
            let (app, fixture) = handles.unwrap();
            (Self { app, fixture }, cx)
        }

        fn edit(
            &self,
            cx: &mut VisualTestContext,
            f: impl FnOnce(&mut ModStudioApp, &mut Window, &mut Context<ModStudioApp>),
        ) {
            cx.update(|w, c| {
                self.app.update(c, |a, c| {
                    f(a, w, c);
                    c.notify();
                })
            });
            cx.run_until_parked();
        }

        fn take_hits(&self, cx: &mut VisualTestContext) -> usize {
            cx.update(|_, c| self.fixture.update(c, |a, _| std::mem::take(&mut a.hits)))
        }
    }

    #[gpui::test]
    fn background_mask_tracks_theme_and_chrome_visibility(cx: &mut gpui::TestAppContext) {
        let (window, cx) = TestWindow::open(cx);
        for (hidden, expected) in [(false, 0.5), (true, 0.0), (false, 0.5)] {
            window.edit(cx, |a, _, c| {
                a.reduced_motion = true;
                a.set_chrome_hidden(hidden, c);
                let mask = modstudio_ui_kit::theme::ThemeManager::current(c)
                    .colors
                    .background_mask;
                assert_eq!(
                    mask.opacity(a.mask_visibility.value(Instant::now(), true))
                        .a,
                    expected
                );
            });
        }
    }

    #[gpui::test]
    fn startup_defers_spine_renderer(cx: &mut gpui::TestAppContext) {
        let (window, cx) = TestWindow::open(cx);
        cx.update(|_, c| assert!(window.app.read(c).workbench.spine.renderer.is_none()));
    }

    #[gpui::test]
    fn workbench_split_restores_preferred_width_after_resize_and_navigation(
        cx: &mut gpui::TestAppContext,
    ) {
        let (window, cx) = TestWindow::open(cx);
        cx.simulate_resize(size(px(1440.), px(800.)));
        window.edit(cx, |a, _, c| {
            a.active_page = AppPage::Workbench;
            c.global_mut::<Session>()
                .config
                .split_layout
                .assets_tree_width = 540;
        });
        let tree = |cx: &mut VisualTestContext| cx.debug_bounds("asset-tree-pane").unwrap();
        assert_eq!(tree(cx).size.width, px(540.));
        assert!(tree(cx).size.height > px(120.));
        cx.simulate_resize(size(px(940.), px(700.)));
        cx.run_until_parked();
        let bounds = cx.debug_bounds("workbench-assets").unwrap();
        assert!(tree(cx).right() + px(315.) <= bounds.right());
        window.edit(cx, |a, _, _| {
            a.active_page = AppPage::Settings;
            a.settings.section = SettingsSection::Workbench;
        });
        assert!(cx.debug_bounds("reset-workbench-layout").is_some());
        cx.simulate_resize(size(px(1440.), px(800.)));
        window.edit(cx, |a, _, _| a.active_page = AppPage::Workbench);
        assert_eq!(tree(cx).size.width, px(540.));
        window.edit(cx, |_, _, c| {
            c.global_mut::<Session>().config.split_layout = Default::default()
        });
        assert_eq!(tree(cx).size.width, px(320.));
    }

    #[gpui::test]
    fn navigation_returns_focus_and_uses_shared_window_actions(cx: &mut gpui::TestAppContext) {
        let (window, cx) = TestWindow::open(cx);
        cx.simulate_resize(size(px(1440.), px(840.)));
        window.edit(cx, |a, w, c| {
            a.community.loaded_once = true;
            a.webview_building = true;
            a.settings.section = SettingsSection::Preferences;
            w.focus(&a.mod_lib.search_input.focus_handle(c), c);
        });
        for page in [
            AppPage::Logs,
            AppPage::Workbench,
            AppPage::Settings,
            AppPage::GameBanana,
            AppPage::AyakaMods,
            AppPage::Mods,
        ] {
            let item = cx.debug_bounds(page.nav_key()).unwrap();
            cx.simulate_click(item.center(), Modifiers::default());
            cx.run_until_parked();
            cx.update(|w, c| {
                let app = window.app.read(c);
                assert_eq!(app.active_page, page);
                assert!(app.focus_handle.is_focused(w));
            });
        }
        cx.simulate_keystrokes("f12 f9");
        cx.update(|_, c| {
            let app = window.app.read(c);
            assert!(app.chrome_hidden && app.debug_overlay_enabled);
        });
        let toggle = cx.debug_bounds("win-toggle-chrome").unwrap();
        cx.simulate_click(toggle.center(), Modifiers::default());
        cx.update(|_, c| assert!(!window.app.read(c).chrome_hidden));
    }

    #[gpui::test]
    fn toolbar_fits_after_display_scale_and_width_changes(cx: &mut gpui::TestAppContext) {
        let (window, cx) = TestWindow::open(cx);
        for (width, scale, expected_wrap) in [
            (1440., 1., Some(false)),
            (1152., 1.25, None),
            (940., 1.5, Some(true)),
            (1440., 1., Some(false)),
        ] {
            cx.simulate_scale_factor_change(scale);
            cx.simulate_resize(size(px(width), px(800.)));
            cx.run_until_parked();
            let settings =
                cx.update(|_, c| window.app.read(c).header_nav_bounds.borrow().items["nav-set"]);
            let import = cx.debug_bounds("hdr-import-mod").unwrap();
            for id in ["hdr-import-mod", "hdr-package-mod", "hdr-launch-game"] {
                let bounds = cx.debug_bounds(id).unwrap();
                assert!(
                    bounds.right() <= px(width - 15.),
                    "{id} at {width}: {bounds:?}"
                );
                assert_eq!(bounds.top(), import.top());
            }
            let wrapped = import.top() >= settings.bottom();
            assert!(wrapped || import.left() >= settings.right());
            if let Some(expected_wrap) = expected_wrap {
                assert_eq!(wrapped, expected_wrap, "{width}: {settings:?}, {import:?}");
            }
        }
    }

    fn simulate_pointer_input(cx: &mut VisualTestContext) {
        let p = point(px(32.), px(90.));
        let mods = Modifiers::default();
        cx.simulate_event(ScrollEvent {
            position: p,
            delta: ScrollDelta::Lines(point(0., -1.)),
            ..Default::default()
        });
        cx.simulate_mouse_down(p, MouseButton::Right, mods);
        cx.simulate_mouse_up(p, MouseButton::Right, mods);
        cx.simulate_click(p, mods);
    }

    #[gpui::test]
    fn rename_traps_input_and_restores_focus(cx: &mut gpui::TestAppContext) {
        let (window, cx) = TestWindow::open(cx);
        simulate_pointer_input(cx);
        assert_eq!(window.take_hits(cx), 5);
        window.edit(cx, |a, w, c| {
            w.focus(&a.mod_lib.search_input.focus_handle(c), c)
        });
        window.edit(cx, |a, w, c| {
            a.open_modal_with_text(
                ActiveModal::RenameMod {
                    mod_name: "abc".into(),
                },
                "abc",
                w,
                c,
            )
        });
        cx.update(|w, c| {
            assert!(
                window
                    .app
                    .read(c)
                    .modal
                    .text_input
                    .focus_handle(c)
                    .is_focused(w)
            )
        });
        for key in ["tab", "shift-tab", "f9"] {
            cx.simulate_keystrokes(key);
            cx.update(|w, c| {
                assert!(
                    window.app.read(c).overlay_focus.contains_focused(w, c)
                        && !window.app.read(c).chrome_hidden
                )
            });
        }
        simulate_pointer_input(cx);
        assert_eq!(window.take_hits(cx), 0);
        cx.simulate_keystrokes("escape");
        cx.update(|_, c| assert!(!window.app.read(c).modal.is_open()));
        window.edit(cx, |a, _, _| a.modal.close(Instant::now(), true));
        cx.update(|w, c| {
            assert!(
                window
                    .app
                    .read(c)
                    .mod_lib
                    .search_input
                    .focus_handle(c)
                    .is_focused(w)
            )
        });
    }

    #[gpui::test]
    fn import_switch_inverts_keep_archive_and_preserves_the_name(cx: &mut gpui::TestAppContext) {
        let (window, cx) = TestWindow::open(cx);
        window.edit(cx, |a, w, c| {
            a.reduced_motion = true;
            a.open_modal_with_text(
                ActiveModal::ImportItem {
                    source: "sample.zip".into(),
                    is_folder: false,
                    keep_archive: true,
                    remaining: Default::default(),
                },
                "测试名称",
                w,
                c,
            );
        });
        let input = cx.update(|_, c| window.app.read(c).modal.text_input.entity_id());
        let field = cx
            .debug_bounds(format!("text-input-{input}").leak())
            .unwrap();
        assert_eq!(field.size.height, px(38.0));
        assert!(field.size.width > px(300.0));
        for expected in [false, true] {
            let bounds = cx.debug_bounds("modal-toggle-keep").unwrap();
            assert_eq!(bounds.size, size(px(36.0), px(20.0)));
            cx.simulate_click(bounds.center(), Modifiers::default());
            window.edit(cx, |a, _, c| {
                let modal = &mut a.modal;
                let Some(ActiveModal::ImportItem { keep_archive, .. }) = modal.active_mut() else {
                    panic!("导入弹窗已关闭");
                };
                assert_eq!(*keep_archive, expected);
                assert_eq!(modal.text_input.read(c).value().as_ref(), "测试名称");
            });
        }
    }

    #[gpui::test]
    fn cache_check_and_label_each_toggle_once_until_locked(cx: &mut gpui::TestAppContext) {
        let (window, cx) = TestWindow::open(cx);
        window.edit(cx, |a, _, _| {
            a.reduced_motion = true;
            a.modal.open(
                ActiveModal::ClearCache {
                    selection: vec![],
                    clearing: false,
                },
                Instant::now(),
                true,
            );
        });
        let check = cx.debug_bounds("modal-cache-check-0").unwrap().center();
        let row = cx.debug_bounds("modal-cache-item-0").unwrap().center();
        for (at, expected) in [(check, 1), (row, 0), (check, 0), (row, 0)] {
            cx.simulate_click(at, Modifiers::default());
            window.edit(cx, |a, _, _| {
                let Some(ActiveModal::ClearCache {
                    selection,
                    clearing,
                }) = a.modal.active_mut()
                else {
                    panic!("清缓存弹窗已关闭");
                };
                assert_eq!(selection.len(), expected);
                if expected == 0 {
                    *clearing = true;
                }
            });
        }
    }

    #[gpui::test]
    fn locked_and_exiting_dialogs_block_input(cx: &mut gpui::TestAppContext) {
        let (window, cx) = TestWindow::open(cx);
        window.edit(cx, |a, _, _| {
            a.modal.open(
                ActiveModal::ClearCache {
                    selection: vec![],
                    clearing: true,
                },
                Instant::now(),
                true,
            )
        });
        cx.simulate_keystrokes("escape");
        simulate_pointer_input(cx);
        assert_eq!(window.take_hits(cx), 0);
        cx.update(|_, c| assert!(window.app.read(c).modal.is_open()));
        window.edit(cx, |a, _, _| a.modal.close(Instant::now(), false));
        simulate_pointer_input(cx);
        assert_eq!(window.take_hits(cx), 0);
    }

    #[gpui::test]
    fn settings_picker_consumes_outside_clicks_and_scroll(cx: &mut gpui::TestAppContext) {
        let (window, cx) = TestWindow::open(cx);
        let outside = point(px(32.), px(540.));
        window.edit(cx, |a, _, c| {
            a.mod_lib.backups_unavailable = false;
            c.global_mut::<Session>()
                .config
                .exclusive_install_exempt_groups
                .clear();
            a.active_page = AppPage::Settings;
            a.settings.section = SettingsSection::Preferences;
        });
        window.edit(cx, |a, _, _| {
            a.settings
                .group_picker
                .open(Default::default(), Instant::now(), a.reduced_motion)
        });
        cx.update(|_, c| assert!(window.app.read(c).top_overlay == Some(Overlay::GroupPicker)));
        cx.simulate_event(ScrollEvent {
            position: outside,
            delta: ScrollDelta::Lines(point(0., -1.)),
            ..Default::default()
        });
        cx.simulate_mouse_down(outside, MouseButton::Right, Modifiers::default());
        cx.simulate_mouse_up(outside, MouseButton::Right, Modifiers::default());
        cx.update(|_, c| assert!(!window.app.read(c).settings.group_picker.is_open()));
        window.edit(cx, |a, _, _| {
            a.settings
                .group_picker
                .open(Default::default(), Instant::now(), a.reduced_motion)
        });
        cx.simulate_click(outside, Modifiers::default());
        cx.update(|_, c| assert!(!window.app.read(c).settings.group_picker.is_open()));
        assert_eq!(window.take_hits(cx), 0);
    }

    fn populate_library(window: &TestWindow, cx: &mut VisualTestContext) {
        window.edit(cx, |a, _, c| {
            a.mod_lib.backups_unavailable = false;
            c.global_mut::<Session>().config.categories = vec!["角色".into()];
            a.mod_lib.selected_category = modstudio_mods::logic::ALL_CATEGORY.into();
            a.mod_lib.mods = (0..100)
                .map(|index| modstudio_mods::ModInfo {
                    name: format!("角色-组{index:03}-A"),
                    source_path: String::new(),
                    files: vec![],
                    size_bytes: 0,
                    imported_at: String::new(),
                    installed: false,
                    installation: None,
                    invalid: false,
                    sub_mods: None,
                })
                .collect();
            a.mod_lib.mark_filter_changed();
        });
    }

    #[gpui::test]
    fn settings_picker_aligns_and_scrolls(cx: &mut gpui::TestAppContext) {
        let (window, cx) = TestWindow::open(cx);
        cx.update(|_, c| c.set_reduce_motion(true));
        cx.simulate_resize(size(px(1280.), px(1080.)));
        populate_library(&window, cx);
        window.edit(cx, |a, _, c| {
            c.global_mut::<Session>()
                .config
                .exclusive_install_exempt_groups
                .clear();
            a.active_page = AppPage::Settings;
            a.settings.section = SettingsSection::Preferences;
        });
        let button = cx.debug_bounds("set-exempt-groups-trigger").unwrap();
        cx.simulate_click(button.center(), Modifiers::default());
        cx.run_until_parked();
        let list = cx.debug_bounds("set-exempt-groups-options").unwrap();
        let clear = cx.debug_bounds("set-exempt-groups-clear").unwrap();
        let first = cx.debug_bounds("set-exempt-group::组000").unwrap();
        assert_eq!(button.size.height, px(36.));
        assert_eq!(list.left(), button.left().round() + px(1.));
        assert_eq!(list.size.width, px(126.));
        assert_eq!(list.top(), button.bottom() + px(9.));
        assert_eq!(clear.size.height, px(32.));
        assert_eq!(first.top(), clear.bottom() + px(9.));
        assert_eq!(first.size.height, px(32.));
        cx.simulate_event(ScrollEvent {
            position: list.center(),
            delta: ScrollDelta::Lines(point(0., -3.)),
            ..Default::default()
        });
        cx.run_until_parked();
        assert!(
            cx.debug_bounds("set-exempt-groups-clear")
                .is_none_or(|row| row.top() < clear.top())
        );
        cx.simulate_resize(size(px(1280.), px(620.)));
        cx.run_until_parked();
        let list = cx.debug_bounds("set-exempt-groups-options").unwrap();
        let button = cx.debug_bounds("set-exempt-groups-trigger").unwrap();
        assert_eq!(list.bottom(), button.top() - px(9.));
    }

    #[gpui::test]
    fn batch_check_does_not_trigger_row_or_open_details(cx: &mut gpui::TestAppContext) {
        let (window, cx) = TestWindow::open(cx);
        window.edit(cx, |a, _, _| a.reduced_motion = true);
        populate_library(&window, cx);
        for expected in [true, false] {
            let check = cx.debug_bounds("mod-check-角色-组000-A").unwrap();
            assert_eq!(check.size, size(px(22.0), px(22.0)));
            let edge = point(check.left() + px(1.0), check.center().y);
            cx.simulate_click(edge, Modifiers::default());
            cx.update(|_, c| {
                let library = &window.app.read(c).mod_lib;
                assert_eq!(library.selected_batch.contains("角色-组000-A"), expected);
                assert_eq!(library.batch_mode, expected);
                assert!(library.selected_mod_name.is_none());
            });
        }
    }

    #[gpui::test]
    fn virtual_list_scrolls_and_filters(cx: &mut gpui::TestAppContext) {
        let (window, cx) = TestWindow::open(cx);
        populate_library(&window, cx);
        cx.simulate_resize(size(px(1152.), px(800.)));
        cx.run_until_parked();
        let row = cx.debug_bounds("mod-row-角色-组000-A").unwrap();
        assert!(row.right() >= px(1152. - 22.), "{row:?}");
        assert!(cx.debug_bounds("mod-row-角色-组099-A").is_none());
        cx.simulate_event(ScrollEvent {
            position: row.center(),
            delta: ScrollDelta::Lines(point(0., -30.)),
            ..Default::default()
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("mod-row-角色-组000-A").is_none());
        window.edit(cx, |a, w, c| {
            a.mod_lib
                .search_input
                .update(c, |input, c| input.set_value("099", w, c))
        });
        assert!(cx.debug_bounds("mod-row-角色-组099-A").is_some());
    }

    #[gpui::test]
    fn context_menu_blocks_input_and_escape_closes_one_layer(cx: &mut gpui::TestAppContext) {
        let (window, cx) = TestWindow::open(cx);
        populate_library(&window, cx);
        let row = cx.debug_bounds("mod-row-角色-组000-A").unwrap();
        cx.simulate_mouse_down(row.center(), MouseButton::Right, Modifiers::default());
        cx.simulate_mouse_up(row.center(), MouseButton::Right, Modifiers::default());
        cx.update(|_, c| assert!(window.app.read(c).mod_lib.is_context_menu_open()));
        window.take_hits(cx);
        let outside = point(px(32.), px(540.));
        cx.simulate_event(ScrollEvent {
            position: outside,
            delta: ScrollDelta::Lines(point(0., -1.)),
            ..Default::default()
        });
        cx.simulate_mouse_down(outside, MouseButton::Right, Modifiers::default());
        cx.simulate_mouse_up(outside, MouseButton::Right, Modifiers::default());
        cx.update(|_, c| assert!(!window.app.read(c).mod_lib.is_context_menu_open()));
        assert_eq!(window.take_hits(cx), 0);
        window.edit(cx, |a, _, _| {
            a.mod_lib
                .open_context_menu("角色-组000-A".into(), 200., 160., Instant::now(), true)
        });
        cx.simulate_click(point(px(240.), px(178.)), Modifiers::default());
        cx.update(|_, c| {
            assert_eq!(
                window.app.read(c).mod_lib.selected_mod_name.as_deref(),
                Some("角色-组000-A")
            )
        });
        window.edit(cx, |a, _, _| {
            a.mod_lib.close_context_menu(Instant::now(), true);
            a.mod_lib.toggle_detail_more(Instant::now(), true);
        });
        cx.simulate_keystrokes("escape");
        cx.update(|_, c| {
            assert!(
                window.app.read(c).mod_lib.is_detail_open()
                    && !window.app.read(c).mod_lib.is_detail_more_open()
            )
        });
    }

    #[gpui::test]
    fn cancelling_second_install_choice_preserves_selection(cx: &mut gpui::TestAppContext) {
        let (window, cx) = TestWindow::open(cx);
        window.edit(cx, |a, _, c| {
            use modstudio_mods::operations::{BatchInstall, InstallConflict, InstallScope};
            let names: Vec<_> = (0..5).map(|i| format!("角色-组{}-{i}", i / 2)).collect();
            a.mod_lib.selected_batch = names.iter().cloned().collect();
            a.install_batch(
                BatchInstall {
                    conflicts: names
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .enumerate()
                        .map(|(idx, items)| InstallConflict {
                            category: "角色".into(),
                            group: format!("组{idx}"),
                            selected: None,
                            candidates: items.iter().map(|name| (name.clone(), false)).collect(),
                        })
                        .collect(),
                    scope: InstallScope::Selected(names),
                },
                c,
            );
        });
        for selector in ["install-choice-1", "install-choice-next"] {
            let bounds = cx.debug_bounds(selector).unwrap();
            cx.simulate_click(bounds.center(), Modifiers::default());
            cx.run_until_parked();
        }
        window.edit(cx, |a, _, _| {
            let Some(ActiveModal::InstallChoice { request, selection }) = a.modal.active_mut()
            else {
                panic!()
            };
            assert_eq!(request.pending().unwrap().0, 1);
            assert_eq!(request.conflicts[0].selected.as_deref(), Some("角色-组0-1"));
            assert!(selection.is_none());
        });
        cx.simulate_keystrokes("escape");
        window.edit(cx, |a, _, _| {
            assert!(!a.modal.is_open() && a.busy_activity.is_none());
            assert_eq!(a.mod_lib.selected_batch.len(), 5);
        });
    }

    #[gpui::test]
    fn queued_downloads_prompt_in_order_with_focus(cx: &mut gpui::TestAppContext) {
        let (window, cx) = TestWindow::open(cx);
        window.edit(cx, |a, _, _| {
            for name in ["A.zip", "B.7z"] {
                a.community
                    .ayaka_download_tx
                    .send(crate::hosted_webview::InterceptedDownload {
                        url: format!("https://example.invalid/{name}"),
                        suggested_file_name: name.into(),
                    })
                    .unwrap();
            }
        });
        for expected in ["A.zip", "B.7z"] {
            cx.update(|w, c| {
                window.app.update(c, |a, c| {
                    let Some(ActiveModal::CommunityDownload { file_name, .. }) =
                        a.modal.active_mut()
                    else {
                        panic!()
                    };
                    assert_eq!(file_name, expected);
                    assert!(a.modal.text_input.focus_handle(c).is_focused(w));
                })
            });
            cx.simulate_keystrokes("escape");
            window.edit(cx, |a, _, _| a.modal.close(Instant::now(), true));
        }
        cx.update(|_, c| assert!(!window.app.read(c).modal.is_open()));
    }

    #[gpui::test]
    fn gamebanana_detail_and_lightbox_stack_and_handle_keys(cx: &mut gpui::TestAppContext) {
        use crate::views::community::DetailRequest;
        use modstudio_community::{GameBananaAuthor, GameBananaMod, GameBananaScreenshot};

        let (window, cx) = TestWindow::open(cx);
        cx.update(|_, c| c.set_reduce_motion(true));

        let sample = GameBananaMod {
            id: 654321,
            name: "Lacrimosa_Christmas".into(),
            authors: "也许".into(),
            author: GameBananaAuthor {
                name: "也许".into(),
                avatar_url: String::new(),
                profile_url: "https://gamebanana.com/members/1".into(),
            },
            profile_url: "https://gamebanana.com/mods/654321".into(),
            description: "<p>Sample description</p>".into(),
            screenshots: vec![
                GameBananaScreenshot {
                    url: "https://images.gamebanana.com/img/ss/mods/a.jpg".into(),
                    thumbnail_url: "https://images.gamebanana.com/img/ss/mods/a_220.jpg".into(),
                    width: 1280,
                    height: 720,
                },
                GameBananaScreenshot {
                    url: "https://images.gamebanana.com/img/ss/mods/b.jpg".into(),
                    thumbnail_url: "https://images.gamebanana.com/img/ss/mods/b_220.jpg".into(),
                    width: 1280,
                    height: 720,
                },
            ],
            ..GameBananaMod::default()
        };

        window.edit(cx, |a, _, _| {
            a.active_page = AppPage::GameBanana;
            a.community.loaded_once = true;
            a.community.detail_initial = Some(sample.clone());
            a.community.detail_profile = DetailRequest::Ready(sample.clone());
            a.community.detail_updates = DetailRequest::Ready(Vec::new());
            a.community.detail_comments_next_page = None;
            a.community
                .detail_dialog_presence
                .reopen(sample, Instant::now(), true);
        });

        cx.update(|_, c| {
            assert!(window.app.read(c).top_overlay == Some(Overlay::GameBananaDetail));
        });
        window.take_hits(cx);

        // 打开灯箱：浮层应切到灯箱，左右方向键切换索引并重置原始尺寸标记。
        window.edit(cx, |a, _, c| {
            a.open_gamebanana_lightbox(0, c);
            a.community.lightbox_original_size = true;
        });
        cx.update(|_, c| {
            let app = window.app.read(c);
            assert!(app.top_overlay == Some(Overlay::GameBananaLightbox));
            assert_eq!(app.community.lightbox_presence.value().copied(), Some(0));
        });

        cx.simulate_keystrokes("right");
        cx.update(|_, c| {
            let app = window.app.read(c);
            assert_eq!(app.community.lightbox_presence.value().copied(), Some(1));
            assert!(!app.community.lightbox_original_size);
        });

        cx.simulate_keystrokes("left");
        cx.update(|_, c| {
            assert_eq!(
                window
                    .app
                    .read(c)
                    .community
                    .lightbox_presence
                    .value()
                    .copied(),
                Some(0)
            );
        });

        // 第一次 Escape 仅关闭灯箱，保留底层详情弹窗；第二次 Escape 关闭详情弹窗。
        cx.simulate_keystrokes("escape");
        cx.update(|_, c| {
            let app = window.app.read(c);
            assert!(!app.community.is_lightbox_open());
            assert!(app.community.is_detail_open());
            assert!(app.top_overlay == Some(Overlay::GameBananaDetail));
        });

        cx.simulate_keystrokes("escape");
        cx.update(|_, c| {
            let app = window.app.read(c);
            assert!(!app.community.is_detail_open());
            assert!(app.top_overlay.is_none());
        });
    }
}
