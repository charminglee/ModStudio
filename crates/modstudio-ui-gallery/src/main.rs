extern crate gpui_kit as gpui;

mod app;
mod stories;
#[path = "../../modstudio-ui/src/themes.rs"]
mod themes;

use gpui::{AppContext as _, TitlebarOptions, WindowBounds, WindowOptions, px, size};
use modstudio_ui_kit::theme::ThemeManager;

fn main() {
    gpui::application()
        .with_assets(gpui::assets::AllAssets)
        .run(|cx| {
            gpui::init(cx);
            ThemeManager::install(crate::themes::registry(), crate::themes::DEFAULT_THEME, cx)
                .expect("无法应用 NTE 主题");
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            let options = WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some("Mod Studio · 组件画廊".into()),
                    ..Default::default()
                }),
                window_bounds: Some(WindowBounds::centered(
                    None,
                    size(px(1120.0), px(760.0)),
                    cx,
                )),
                window_min_size: Some(size(px(840.0), px(540.0))),
                ..Default::default()
            };
            let opening =
                gpui::open_window(options, cx, |_, cx| cx.new(|_| app::Gallery::default()));
            cx.spawn(async move |cx| {
                let (window, _) = opening.await.expect("无法打开组件画廊");
                if std::env::var_os("MODSTUDIO_GALLERY_SMOKE").is_some() {
                    window
                        .update(cx, |_, window, _| {
                            window.on_next_frame(|_, cx| cx.quit());
                        })
                        .expect("无法验证画廊首帧");
                }
            })
            .detach();
        });
}
