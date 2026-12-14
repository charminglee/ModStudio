//! 工作台外部原生工具路径解析（CUE4Parse、retoc、repak、usmap 与离线资源目录）。

use std::path::PathBuf;

use anyhow::{Result, bail};

/// 定位 `libs/` 根目录（按 exe 同级 → resources/libs → 当前目录 → 旧仓库回退顺序查找）。
pub fn locate_libs_dir() -> Result<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        candidates.push(dir.join("libs"));
        candidates.push(dir.join("resources").join("libs"));
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("libs"));
        candidates.push(cwd.join("..").join("ModManager").join("libs"));
    }
    candidates.push(PathBuf::from(r"E:\Projects\ModManager\libs"));

    for dir in candidates {
        if dir.is_dir() {
            return Ok(dir);
        }
    }
    bail!("未找到工作台原生工具目录 libs/，请确认发布包或开发环境完整。")
}

/// 定位离线 `assets/model-viewer/` 目录。
pub fn locate_model_viewer_assets_dir() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        candidates.push(dir.join("assets").join("model-viewer"));
        candidates.push(dir.join("resources").join("model-viewer"));
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("assets").join("model-viewer"));
    }
    candidates.push(PathBuf::from(r"E:\Projects\ModStudio\assets\model-viewer"));

    candidates
        .into_iter()
        .find(|dir| dir.join("model-viewer.min.js").is_file())
}

pub fn cue4parse_executable() -> Result<PathBuf> {
    let exe = locate_libs_dir()?
        .join("cue4parse")
        .join("win-x64")
        .join("WorkbenchAssets.exe");
    if !exe.is_file() {
        bail!("缺少工作台资源解析器：{}", exe.display());
    }
    Ok(exe)
}

pub fn default_usmap_path() -> Result<PathBuf> {
    Ok(locate_libs_dir()?
        .join("cue4parse")
        .join("Mappings")
        .join("HT-5.6.1-0+UE5-0196ef29.usmap"))
}

pub fn oodle_dll_path() -> Result<PathBuf> {
    Ok(locate_libs_dir()?.join("retoc").join("oo2core_9_win64.dll"))
}

pub fn retoc_executable() -> Result<PathBuf> {
    let exe = locate_libs_dir()?.join("retoc").join("retoc.exe");
    if !exe.is_file() {
        bail!("缺少 retoc 工具：{}", exe.display());
    }
    Ok(exe)
}

pub fn repak_executable() -> Result<PathBuf> {
    let exe = locate_libs_dir()?.join("repak").join("repak.exe");
    if !exe.is_file() {
        bail!("缺少 repak 工具：{}", exe.display());
    }
    Ok(exe)
}
