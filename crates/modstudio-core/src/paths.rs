//! 全局配置、游戏规则和运行数据共用一个数据根目录。

use std::path::PathBuf;

pub fn config_root() -> PathBuf {
    if let Some(dir) = std::env::var_os("MODSTUDIO_USER_DATA").filter(|s| !s.is_empty()) {
        return PathBuf::from(dir);
    }
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".mod_studio")
}

pub fn config_file_path() -> PathBuf {
    config_root().join("config.ini")
}

pub fn community_download_dir() -> PathBuf {
    config_root().join(".downloading")
}

pub fn logs_dir() -> PathBuf {
    config_root().join("logs")
}

pub fn cache_dir() -> PathBuf {
    config_root().join("cache")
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
