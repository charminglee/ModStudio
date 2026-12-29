mod community;
mod dialogs;
mod game_picker;
mod library;
mod native;
mod navigation;
mod settings;
mod updates;

use std::time::Duration;

use modstudio_core::window_state::SavedWindowState;
use nyui::gpui::{
    self,
    AppContext as _,
    Context,
    Entity,
    Focusable as _,
    InteractiveElement as _,
    IntoElement,
    Modifiers,
    MouseButton,
    ParentElement as _,
    Render,
    ScrollDelta,
    ScrollEvent,
    Styled as _,
    VisualTestContext,
    Window,
    div,
    point,
    px,
    size,
};

use super::{AppPage, ModStudioApp, Overlay};
use crate::app::Session;
use crate::app::modals::ActiveModal;
use crate::features::settings::SettingsSection;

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
            Session::start(rt.handle().clone(), cx);
            let session = cx.global_mut::<Session>();
            session
                .games
                .retain(|game| matches!(game.rules.id.as_str(), "nte" | "sp"));
            let config = &mut session.config;
            config.game_directory = "D:/Test/NTE".into();
            config.mods_directory = "D:/Test/NTE/Mods".into();
            config.paks_directory = "D:/Test/NTE/Paks".into();
            config.game_launcher = "D:/Test/NTE/NTELauncher.exe".into();
            session.games[1].rules = std::sync::Arc::new(
                modstudio_core::config::GameRules::parse(
                    "demo",
                    "[Game]\r\nversion=1\r\nname=白银之城\r\ntheme=SP\r\n",
                )
                .unwrap(),
            );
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

    fn settle(&self, cx: &mut VisualTestContext) {
        cx.update(|_, c| c.background_executor().clone())
            .advance_clock(Duration::from_secs(1));
        self.edit(cx, |_, _, _| {});
    }

    fn take_hits(&self, cx: &mut VisualTestContext) -> usize {
        cx.update(|_, c| self.fixture.update(c, |a, _| std::mem::take(&mut a.hits)))
    }
}

fn wait_for_mod_job(cx: &mut VisualTestContext) {
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    loop {
        cx.run_until_parked();
        if cx.update(|_, c| c.global::<Session>().busy_activity.is_none()) {
            return;
        }
        assert!(std::time::Instant::now() < deadline, "等待模组操作超时");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn populate_library(window: &TestWindow, cx: &mut VisualTestContext) {
    window.edit(cx, |a, _, c| {
        a.pages.library.update(c, |page, c| {
            page.backups_unavailable = false;
            c.global_mut::<Session>().config.categories = vec!["角色".into()];
            page.selected_category = modstudio_mods::logic::ALL_CATEGORY.into();
            page.mods = (0..100)
                .map(|index| modstudio_mods::ModInfo {
                    name: format!("角色-组{index:03}-A"),
                    source_path: String::new(),
                    files: vec![],
                    size_bytes: 0,
                    source_url: None,
                    archive_md5: None,
                    gamebanana: None,
                    imported_at: String::new(),
                    installed: false,
                    installation: None,
                    invalid: false,
                    random_excluded: false,
                    sub_mods: None,
                })
                .collect();
            page.mark_filter_changed();
        });
    });
}
