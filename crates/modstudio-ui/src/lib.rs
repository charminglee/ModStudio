//! ModStudio 桌面入口与系统窗口。

extern crate gpui_kit as gpui;

mod app;
pub mod assets;
pub mod avatar_cache;
pub mod background;
pub mod graphics;
pub mod hosted_webview;
pub mod mod_actions;
pub mod motion;
pub mod theme;
pub mod views;

pub use app::{AppPage, ModStudioApp};
use assets::ModStudioAssets;
use gpui::component::TitleBar;
use gpui::{AppContext as _, TaskExt as _, WindowBounds, WindowOptions, px, size};
use modstudio_core::logger::AppLogger;
use modstudio_core::window_state::{MIN_WINDOW_HEIGHT, MIN_WINDOW_WIDTH, load_window_state};
use std::path::Path;
use std::process::Command;
use std::time::Duration;

/// 供 Win32 单实例锁唤醒定位使用的主窗口标题。
pub const WINDOW_TITLE: &str = "Mod Studio";

/// 启动 ModStudio 桌面主窗口（自动恢复持久化尺寸与最大化态，并应用上次游戏的主题）。
pub fn run_app(runtime: tokio::runtime::Handle) {
    let mut saved_state = load_window_state();
    // 自动化视觉回归时允许锁定 1280×800 与原版截图等尺寸对照。
    if std::env::var("MODSTUDIO_SMOKE_SIZE_1280").is_ok() {
        saved_state.width = 1280.0;
        saved_state.height = 800.0;
        saved_state.maximized = false;
    }

    gpui::application()
        .with_assets(ModStudioAssets)
        .run(move |cx| {
            gpui::init(cx);
            gpui::base::apply_system_reduce_motion(cx);
            theme::install_for_last_game(cx);

            let bounds = if saved_state.maximized {
                WindowBounds::Maximized(gpui::Bounds::centered(
                    None,
                    size(px(saved_state.width), px(saved_state.height)),
                    cx,
                ))
            } else {
                WindowBounds::centered(
                    None,
                    size(px(saved_state.width), px(saved_state.height)),
                    cx,
                )
            };
            let options = WindowOptions {
                window_bounds: Some(bounds),
                window_min_size: Some(size(px(MIN_WINDOW_WIDTH), px(MIN_WINDOW_HEIGHT))),
                ..TitleBar::window_options()
            };
            let runtime_handle = runtime.clone();
            gpui::open_window(options, cx, move |window, cx| {
                cx.new(|cx| ModStudioApp::new(window, cx, runtime_handle, saved_state))
            })
            .detach_and_log_err(cx);

            if let Ok(secs) = std::env::var("MODSTUDIO_SMOKE_EXIT_SECS")
                && let Ok(seconds) = secs.parse::<u64>()
            {
                cx.spawn(async move |cx| {
                    cx.background_executor()
                        .timer(Duration::from_secs(seconds))
                        .await;
                    cx.update(|cx| cx.quit());
                })
                .detach();
            }
        });
}

/// 将本地路径规范化为 Windows Shell 可识别的标准反斜杠路径（移除 `\\?\` 前缀并统一 `/`）。
fn normalize_windows_shell_path(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let mut normalized = raw.replace('/', "\\");
    if let Some(unc) = normalized.strip_prefix(r"\\?\UNC\") {
        normalized = format!(r"\\{unc}");
    } else if let Some(rest) = normalized.strip_prefix(r"\\?\") {
        normalized = rest.to_string();
    }

    let is_unc = normalized.starts_with(r"\\");
    let body = if is_unc {
        normalized.trim_start_matches('\\')
    } else {
        normalized.as_str()
    };
    let mut collapsed = String::with_capacity(normalized.len());
    if is_unc {
        collapsed.push_str(r"\\");
    }
    let mut prev_sep = false;
    for ch in body.chars() {
        if ch == '\\' {
            if !prev_sep {
                collapsed.push('\\');
                prev_sep = true;
            }
        } else {
            collapsed.push(ch);
            prev_sep = false;
        }
    }
    collapsed
}

/// 在独立后台线程通过 Win32 `ShellExecuteW` 以系统默认关联程序打开本地文件或目录，
/// 避免在 GPUI `AppCell` 借用期阻塞或重入消息循环，同时避免 `explorer.exe` 因正斜杠／空格回退到「文档」目录。
pub(crate) fn open_path_detached(path: impl Into<std::path::PathBuf>) {
    let path = path.into();
    if path.as_os_str().is_empty() {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("modstudio-shell-open".to_string())
        .spawn(move || {
            use windows::Win32::System::Com::{
                COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
            };
            use windows::Win32::UI::Shell::ShellExecuteW;
            use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
            use windows::core::{PCWSTR, w};

            let abs = std::path::absolute(&path).unwrap_or(path);
            let normalized = normalize_windows_shell_path(&abs);
            let wide: Vec<u16> = normalized
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();

            unsafe {
                let com_ok =
                    CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).is_ok();

                let result = ShellExecuteW(
                    None,
                    w!("open"),
                    PCWSTR(wide.as_ptr()),
                    PCWSTR::null(),
                    PCWSTR::null(),
                    SW_SHOWNORMAL,
                );
                let code = result.0 as isize;
                if code <= 32 {
                    AppLogger::global().error(format!(
                        "调用系统默认程序打开路径失败（ShellExecuteW 返回码 {code}）：{normalized}"
                    ));
                }

                if com_ok {
                    CoUninitialize();
                }
            }
        });
}

/// 在独立后台线程启动 `explorer.exe`，避免 `CreateProcessW` 在 GPUI `AppCell` 借用期或 WebView 回调内阻塞／重入消息循环。
pub(crate) fn spawn_explorer_detached(arg: impl Into<std::ffi::OsString>) {
    let arg = arg.into();
    let _ = std::thread::Builder::new()
        .name("modstudio-explorer".to_string())
        .spawn(move || {
            let _ = Command::new("explorer.exe").arg(arg).spawn();
        });
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::normalize_windows_shell_path;

    #[test]
    fn normalize_windows_shell_path_handles_slashes_and_verbatim_prefixes() {
        assert_eq!(
            normalize_windows_shell_path(Path::new(r"D:/pictures/真人\01\sample image.jpg")),
            r"D:\pictures\真人\01\sample image.jpg"
        );
        assert_eq!(
            normalize_windows_shell_path(Path::new(r"\\?\D:\pictures//wallpapers\\bg.png")),
            r"D:\pictures\wallpapers\bg.png"
        );
        assert_eq!(
            normalize_windows_shell_path(Path::new(r"\\?\UNC\fileserver\share/sub\\img.png")),
            r"\\fileserver\share\sub\img.png"
        );
        assert_eq!(
            normalize_windows_shell_path(Path::new(r"\\fileserver\share/sub//img.png")),
            r"\\fileserver\share\sub\img.png"
        );
    }
}
