//! ModStudio 主程序入口：Win32 单实例锁唤醒、日志初始化与桌面窗口运行。

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash as _, Hasher as _};

use anyhow::Result;
use modstudio_core::logger::AppLogger;
use nyui::windows_shell::instance::{InstanceAcquire, acquire_single_instance, wake_existing};
use tracing_subscriber::EnvFilter;

fn build_mutex_name() -> String {
    match std::env::var("MODSTUDIO_USER_DATA") {
        Ok(dir) if !dir.trim().is_empty() => {
            let mut hasher = DefaultHasher::new();
            dir.trim().to_ascii_lowercase().hash(&mut hasher);
            format!("Local\\ModStudioSingleInstance_{:016x}", hasher.finish())
        },
        _ => "Local\\ModStudioSingleInstance_Default".to_string(),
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
    let name = build_mutex_name();
    let InstanceAcquire::Primary(_instance_guard) = acquire_single_instance(&name)? else {
        wake_existing(&name, Some(modstudio_ui::WINDOW_TITLE));
        return Ok(());
    };

    init_logging();
    install_panic_hook();
    AppLogger::global().info("========== ModStudio（Rust ＋ GPUI）启动 ==========");

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("modstudio-bg-io")
        .build()?;

    modstudio_ui::run_app(runtime.handle().clone(), name);
    Ok(())
}
