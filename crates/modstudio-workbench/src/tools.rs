//! 工作台外部原生工具路径解析（CUE4Parse、retoc、repak、usmap 与离线资源目录）。

use std::path::PathBuf;

use anyhow::{Result, bail};
use modstudio_core::paths::{asset_dirs, tool_dirs};

pub fn locate_model_viewer_assets_dir() -> Option<PathBuf> {
    asset_dirs()
        .map(|dir| dir.join("model-viewer"))
        .find(|dir| {
            [
                "model-viewer.min.js",
                "workbench-model-light.hdr",
                "workbench-model-sky.jpg",
            ]
            .iter()
            .all(|file| dir.join(file).is_file())
        })
}

fn find_tool(
    roots: impl Iterator<Item = PathBuf>,
    folder: &str,
    files: &[&str],
) -> Result<PathBuf> {
    for root in roots {
        let dir = root.join(folder);
        if files.iter().all(|file| dir.join(file).is_file()) {
            return Ok(dir.join(files[0]));
        }
    }
    bail!(
        "缺少工作台依赖，请检查 libs/{folder} 下的文件：{}",
        files.join("、")
    )
}

pub fn cue4parse_executable() -> Result<PathBuf> {
    find_tool(
        tool_dirs(),
        "cue4parse/win-x64",
        &[
            "WorkbenchAssets.exe",
            "WorkbenchAssets.dll",
            "WorkbenchAssets.deps.json",
            "WorkbenchAssets.runtimeconfig.json",
            "CUE4Parse.dll",
            "CUE4Parse-Conversion.dll",
        ],
    )
}

pub fn default_usmap_path(filename: &str) -> Result<PathBuf> {
    if filename.is_empty() {
        bail!("请先在设置中选择当前游戏的映射文件。");
    }
    find_tool(tool_dirs(), "cue4parse/Mappings", &[filename])
}

pub fn oodle_dll_path() -> Result<PathBuf> {
    find_tool(tool_dirs(), "retoc", &["oo2core_9_win64.dll"])
}

pub fn retoc_executable() -> Result<PathBuf> {
    find_tool(tool_dirs(), "retoc", &["retoc.exe"])
}

pub fn repak_executable() -> Result<PathBuf> {
    find_tool(tool_dirs(), "repak", &["repak.exe"])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn skips_partial_tool_directories() {
        let temp = tempfile::tempdir().unwrap();
        let roots = [temp.path().join("first"), temp.path().join("second")];
        let find = || find_tool(roots.iter().cloned(), "tool", &["tool.exe", "tool.dll"]);
        for root in &roots {
            std::fs::create_dir_all(root.join("tool")).unwrap();
            std::fs::write(root.join("tool/tool.exe"), b"exe").unwrap();
        }
        assert!(find().unwrap_err().to_string().contains("tool.dll"));
        for root in roots.iter().rev() {
            std::fs::write(root.join("tool/tool.dll"), b"dll").unwrap();
            assert_eq!(find().unwrap(), root.join("tool/tool.exe"));
        }
    }
}
