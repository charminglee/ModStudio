use std::time::Duration;

use modstudio_core::window_state::SavedWindowState;
use nyui::gpui::{self, AppContext as _, Modifiers, TestAppContext};

use super::*;
use crate::app::Session;
use crate::app::modals::ActiveModal;

#[gpui::test]
fn webview_stays_covered_until_each_overlay_has_left(cx: &mut TestAppContext) {
    let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
    cx.update(|cx| Session::start(runtime.handle().clone(), cx));
    let mut owner = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let app = cx.new(|cx| ModStudioApp::new(window, cx, SavedWindowState::default()));
        app.update(cx, |app, cx| {
            app.webview_building = true;
            app.switch_page(AppPage::AyakaMods, window, cx);
        });
        owner = Some(app.clone());
        gpui::base::Root::new(app, window, cx)
    });
    let app = owner.unwrap();
    let check = |cx: &mut gpui::VisualTestContext, expected| {
        cx.run_until_parked();
        cx.update(|_, cx| {
            assert_eq!(app.read(cx).webview_visibility(WebViewTarget::Ayaka, cx), expected);
        });
    };
    let advance = |cx: &mut gpui::VisualTestContext| {
        cx.update(|_, cx| cx.background_executor().clone())
            .advance_clock(Duration::from_secs(1));
        cx.update(|w, _| w.refresh());
        cx.run_until_parked();
    };
    advance(cx);
    check(cx, WebViewVisibility::Visible);
    let trigger = cx.debug_bounds("hdr-switch-game").unwrap().center();
    cx.simulate_click(trigger, Modifiers::default());
    advance(cx);
    check(cx, WebViewVisibility::Covered);
    cx.simulate_keystrokes("escape");
    check(cx, WebViewVisibility::Covered);
    advance(cx);
    check(cx, WebViewVisibility::Visible);
    cx.update(|w, cx| {
        assert!(app.read(cx).game_focus.is_focused(w));
        app.update(cx, |app, cx| {
            app.open_modal(
                ActiveModal::ConfirmDeleteMod {
                    mod_name: "测试".into(),
                },
                cx,
            )
        });
    });
    advance(cx);
    check(cx, WebViewVisibility::Covered);
    cx.simulate_keystrokes("escape");
    check(cx, WebViewVisibility::Covered);
    advance(cx);
    check(cx, WebViewVisibility::Visible);
    cx.update(|w, cx| assert!(app.read(cx).game_focus.is_focused(w)));
}
