//! ModStudio 主程序入口。

use anyhow::Result;
use tracing::info;
use tracing_subscriber::EnvFilter;

fn init_logging() {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("modstudio=info,modstudio_core=info,modstudio_ui=info"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .try_init();
}

fn main() -> Result<()> {
    init_logging();
    info!("========== ModStudio（Rust ＋ GPUI）启动 ==========");

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("modstudio-bg-io")
        .build()?;

    modstudio_ui::run_app(runtime.handle().clone());
    Ok(())
}
