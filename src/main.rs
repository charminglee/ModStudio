//! ModStudio 主程序入口：Win32 单实例锁唤醒、日志初始化与桌面窗口运行。

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash as _, Hasher as _};

use anyhow::Result;
use modstudio_core::logger::AppLogger;
use tracing_subscriber::EnvFilter;
use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, SW_RESTORE, SetForegroundWindow, ShowWindow,
};
use windows::core::PCWSTR;

/// RAII 封装 Win32 命名互斥锁句柄，进程退出时自动释放。
struct SingleInstanceGuard(HANDLE);

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

fn to_wide_null(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn build_mutex_name() -> String {
    match std::env::var("MODSTUDIO_USER_DATA") {
        Ok(dir) if !dir.trim().is_empty() => {
            let mut hasher = DefaultHasher::new();
            dir.trim().to_ascii_lowercase().hash(&mut hasher);
            format!("Local\\ModStudioSingleInstance_{:016x}", hasher.finish())
        }
        _ => "Local\\ModStudioSingleInstance_Default".to_string(),
    }
}

/// 尝试获取单实例锁；若已有同数据目录实例运行，则尝试唤醒已有窗口并返回 `None`。
fn acquire_single_instance() -> Option<SingleInstanceGuard> {
    let mutex_name = to_wide_null(&build_mutex_name());
    let handle = unsafe { CreateMutexW(None, false, PCWSTR(mutex_name.as_ptr())) }.ok()?;
    let already_exists = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    if already_exists {
        unsafe {
            let _ = CloseHandle(handle);
        }
        focus_existing_window();
        return None;
    }
    Some(SingleInstanceGuard(handle))
}

fn focus_existing_window() {
    let title = to_wide_null(modstudio_ui::WINDOW_TITLE);
    if let Ok(hwnd) = unsafe { FindWindowW(PCWSTR::null(), PCWSTR(title.as_ptr())) }
        && !hwnd.0.is_null()
    {
        unsafe {
            let _ = ShowWindow(hwnd, SW_RESTORE);
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

fn init_logging() {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("modstudio=info,modstudio_core=info,modstudio_ui=info"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .try_init();
}

fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let payload = if let Some(msg) = info.payload().downcast_ref::<&str>() {
            *msg
        } else if let Some(msg) = info.payload().downcast_ref::<String>() {
            msg.as_str()
        } else {
            "未知 panic 载荷"
        };
        let location = info
            .location()
            .map(|loc| format!("{}:{}:{}", loc.file(), loc.line(), loc.column()))
            .unwrap_or_else(|| "未知位置".to_string());
        AppLogger::global().error(format!("未捕获 panic（{location}）：{payload}"));
        previous(info);
    }));
}

fn main() -> Result<()> {
    if let Some(code) = modstudio_ui::run_launcher_click_helper() {
        std::process::exit(code);
    }
    let Some(_instance_guard) = acquire_single_instance() else {
        return Ok(());
    };

    init_logging();
    install_panic_hook();
    AppLogger::global().info("========== ModStudio（Rust ＋ GPUI）启动 ==========");

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("modstudio-bg-io")
        .build()?;

    modstudio_ui::run_app(runtime.handle().clone());
    Ok(())
}
