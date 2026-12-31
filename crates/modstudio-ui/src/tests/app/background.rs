use modstudio_core::background_client::DecodedBackgroundFrame;
use modstudio_core::window_state::SavedWindowState;
use nyui::gpui::{self, AppContext as _};
use smart_background_protocol::BackgroundRect;

use super::*;

#[gpui::test]
fn fullscreen_releases_frames_and_invalidates_pending_launches(cx: &mut gpui::TestAppContext) {
    // 目录不能作为程序启动，单线程运行时不进入事件循环，管道客户端也不会访问系统。
    let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
    cx.update(|cx| Session::start(runtime.handle().clone(), cx));
    cx.add_window(|window, cx| {
        let app = cx.new(|cx| ModStudioApp::new(window, cx, SavedWindowState::default()));
        app.update(cx, |app, cx| {
            let config = &mut cx.global_mut::<Session>().config;
            config.bg_service_exe = env!("CARGO_MANIFEST_DIR").into();
            app.reconnect_background(false, cx);
            assert!(app.bg_handle.is_some());
            let epoch = app.bg_epoch;
            let launch = app.bg_service_launch_gen;
            app.bg_suspended = true;
            app.bg_service_launched_exe = Some(Session::config(cx).bg_service_exe.clone());
            let frame = DecodedBackgroundFrame {
                generation: 1,
                path: "背景.png".into(),
                width: 1,
                height: 1,
                crop: BackgroundRect {
                    x:      0,
                    y:      0,
                    width:  1,
                    height: 1,
                },
                bgra_pixels: Some(vec![0; 4]),
                debug_overlay_png: None,
                debug_status: String::new(),
            };
            assert!(app.apply_background_event(BackgroundClientEvent::Frame(frame), None, cx));
            assert!(app.bg_layer.current_path().is_some());
            app.reconnect_background(true, cx);
            let session = cx.global::<Session>();
            assert!(session.bg_exited_for_fullscreen && !session.bg_connected);
            assert!(app.bg_handle.is_none() && app.bg_service_launched_exe.is_none());
            assert!(app.bg_layer.current_path().is_none());
            assert_ne!(app.bg_epoch, epoch);
            assert_ne!(app.bg_service_launch_gen, launch);

            cx.global_mut::<Session>().config.bg_exit_on_fullscreen = false;
            app.sync_background(false, cx);
            assert!(!cx.global::<Session>().bg_exited_for_fullscreen);
            assert!(app.bg_handle.is_some() && app.bg_suspended);
            let resumed_epoch = app.bg_epoch;
            app.sync_background(false, cx);
            assert_eq!(app.bg_epoch, resumed_epoch);
        });
        gpui::base::Root::new(app, window, cx)
    });
}
