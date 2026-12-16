//! 全局配置和游戏规则保存在 ~/.mod_studio，旧版运行数据保留原位置。

use std::path::PathBuf;

/// 主数据根目录 `~/.ntemm`。
pub fn ntemm_home_dir() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".ntemm")
}

pub fn community_download_dir() -> anyhow::Result<PathBuf> {
    let home = dirs::home_dir().ok_or_else(|| anyhow::anyhow!("找不到用户主目录。"))?;
    Ok(home.join(".mod_studio").join(".downloading"))
}

pub fn config_root() -> PathBuf {
    if let Some(dir) = std::env::var_os("NTEMM_USER_DATA").filter(|s| !s.is_empty()) {
        return PathBuf::from(dir);
    }
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".mod_studio")
}

pub fn config_file_path() -> PathBuf {
    std::env::var_os("NTEMM_CONFIG")
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| config_root().join("config.ini"))
}

/// Rust 版专属运行数据目录 `~/.ntemm/modstudio/`（支持 `NTEMM_USER_DATA` 隔离）。
pub fn modstudio_data_dir() -> PathBuf {
    if let Ok(override_dir) = std::env::var("NTEMM_USER_DATA") {
        let trimmed = override_dir.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    ntemm_home_dir().join("modstudio")
}

/// 运行日志目录。
pub fn logs_dir() -> PathBuf {
    if let Ok(override_dir) = std::env::var("NTEMM_USER_DATA") {
        let trimmed = override_dir.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed).join("logs");
        }
    }
    ntemm_home_dir().join("logs")
}

/// 磁盘缓存目录 `~/.ntemm/cache/`。
pub fn cache_dir() -> PathBuf {
    ntemm_home_dir().join("cache")
}

/// 发布版只搜索程序目录和随包资源，调试版另支持工作区及旧版开发目录。
pub fn resource_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        roots.push(dir.to_owned());
        roots.push(dir.join("resources"));
    }
    if cfg!(debug_assertions)
        && let Ok(cwd) = std::env::current_dir()
    {
        roots.push(cwd.clone());
        roots.push(cwd.join("../ModManager"));
    }
    roots
}

pub fn tool_dirs() -> impl Iterator<Item = PathBuf> {
    std::env::var_os("MODSTUDIO_LIBS_SRC")
        .filter(|p| !p.is_empty())
        .and_then(|p| std::path::absolute(p).ok())
        .into_iter()
        .chain(resource_roots().into_iter().map(|dir| dir.join("libs")))
}

pub fn asset_dirs() -> impl Iterator<Item = PathBuf> {
    resource_roots()
        .into_iter()
        .flat_map(|root| [root.join("assets"), root])
}
