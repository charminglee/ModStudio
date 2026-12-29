//! ModStudio 桌面入口与系统窗口。

mod app;
mod assets;
mod features;
mod graphics;
mod integrations;
mod motion;
mod themes;

use std::path::Path;
use std::time::Duration;

pub use app::{AppPage, ModStudioApp};
use assets::ModStudioCustomAssets;
pub use integrations::launcher::run_launcher_click_helper;
pub use integrations::tray::wake_instance;
use modstudio_core::logger::AppLogger;
use modstudio_core::window_state::{MIN_WINDOW_HEIGHT, MIN_WINDOW_WIDTH, load_window_state};
use nyui::CompositeAssets;
use nyui::gpui::{self, AppContext as _, WindowBounds, WindowOptions, px, size};

/// 主窗口和托盘使用的标题。
pub const WINDOW_TITLE: &str = "Mod Studio";

fn open_main_window(
    cx: &mut gpui::App,
) -> gpui::Task<gpui::Result<(gpui::AnyWindowHandle, gpui::Entity<ModStudioApp>)>> {
    let mut saved_state = load_window_state();
    // 自动化视觉回归时允许锁定 1280×800 与原版截图等尺寸对照。
    if std::env::var("MODSTUDIO_SMOKE_SIZE_1280").is_ok() {
        saved_state.position = None;
        saved_state.width = 1280.0;
        saved_state.height = 800.0;
        saved_state.maximized = false;
    }

    let (display_id, bounds) = app::window_placement::restore(saved_state, cx);
    let normal = bounds.get_bounds();
    saved_state.width = f32::from(normal.size.width);
    saved_state.height = f32::from(normal.size.height);
    let options = WindowOptions {
        display_id,
        window_bounds: Some(WindowBounds::Windowed(normal)),
        window_min_size: Some(size(px(MIN_WINDOW_WIDTH), px(MIN_WINDOW_HEIGHT))),
        titlebar: Some(gpui::TitlebarOptions {
            appears_transparent: true,
            ..Default::default()
        }),
        app_owns_titlebar_drag: true,
        ..Default::default()
    };
    nyui::open_window(options, cx, move |window, cx| {
        app::window_placement::apply_size(window, bounds);
        cx.new(|cx| ModStudioApp::new(window, cx, saved_state))
    })
}

/// 启动 ModStudio 桌面会话，主窗口可在托盘驻留期间释放和重建。
pub fn run_app(runtime: tokio::runtime::Handle, instance: String) {
    gpui::application()
        .with_assets(CompositeAssets::with_custom(ModStudioCustomAssets))
        .run(move |cx| {
            app::Session::start(runtime, cx);

            app::tray::start(&instance, cx);

            if let Ok(secs) = std::env::var("MODSTUDIO_SMOKE_EXIT_SECS")
                && let Ok(seconds) = secs.parse::<u64>()
            {
                cx.spawn(async move |cx| {
                    cx.background_executor().timer(Duration::from_secs(seconds)).await;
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

pub(crate) fn open_path_detached(path: impl Into<std::path::PathBuf>) {
    let path = path.into();
    if !path.as_os_str().is_empty() {
        open_shell_detached(ShellTarget::Path(path));
    }
}

pub(crate) fn open_external_url(url: &str) {
    if let Some(target) = ShellTarget::external_url(url) {
        open_shell_detached(target);
    }
}

enum ShellTarget {
    Path(std::path::PathBuf),
    Url(url::Url),
}

impl ShellTarget {
    fn external_url(raw: &str) -> Option<Self> {
        let address = url::Url::parse(raw).ok()?;
        (matches!(address.scheme(), "https" | "http")
            && address.has_host()
            && address.username().is_empty()
            && address.password().is_none())
        .then_some(Self::Url(address))
    }

    fn into_argument(self) -> String {
        match self {
            Self::Path(path) => {
                let abs = std::path::absolute(&path).unwrap_or(path);
                normalize_windows_shell_path(&abs)
            },
            Self::Url(address) => address.into(),
        }
    }
}

/// 在独立线程调用系统默认程序，避免重入 GPUI 或 WebView 回调。
fn open_shell_detached(target: ShellTarget) {
    if let Err(error) = std::thread::Builder::new()
        .name("modstudio-shell-open".to_string())
        .spawn(move || {
            use windows::Win32::System::Com::{
                COINIT_APARTMENTTHREADED,
                COINIT_DISABLE_OLE1DDE,
                CoInitializeEx,
                CoUninitialize,
            };
            use windows::Win32::UI::Shell::ShellExecuteW;
            use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
            use windows::core::{PCWSTR, w};

            let is_url = matches!(target, ShellTarget::Url(_));
            let target = target.into_argument();
            let wide: Vec<u16> = target.encode_utf16().chain(std::iter::once(0)).collect();

            unsafe {
                let com_ok = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).is_ok();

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
                    let message = if is_url {
                        format!("调用系统默认浏览器失败（ShellExecuteW 返回码 {code}）")
                    } else {
                        format!("调用系统默认程序打开路径失败（ShellExecuteW 返回码 {code}）：{target}")
                    };
                    AppLogger::global().error(message);
                }

                if com_ok {
                    CoUninitialize();
                }
            }
        })
    {
        AppLogger::global().error(format!("创建系统打开任务失败：{error}"));
    }
}

#[cfg(test)]
mod tests;
