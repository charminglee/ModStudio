//! ModStudio 核心共享层：运行路径、无损 INI、应用配置、日志总线、缓存管理、窗口状态与背景管道消费端。

pub mod background_client;
pub mod cache;
pub mod config;
pub mod ini;
pub mod logger;
pub mod paths;
pub mod release;
pub mod window_state;
