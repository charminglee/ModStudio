//! 纯 Rust 原生 UE5.6 IO Store 封包流水线（替代 `傻瓜打包器.bat` ＋ `ImportContentFolder.ps1`）。

use std::fs;
use std::os::windows::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};
use modstudio_core::logger::AppLogger;
use tempfile::TempDir;

use crate::archive::decode_console_output;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const FINAL_MOD_STEM: &str = "Mod_P";

/// 已定位的原生打包工具三件套路径。
#[derive(Debug, Clone)]
pub struct PackagerTools {
    pub morph_patch_exe: PathBuf,
    pub repak_exe: PathBuf,
    pub retoc_exe: PathBuf,
}

/// 打包产物句柄（持有临时工作目录，随句柄 Drop 自动清理）。
pub struct PackagedOutput {
    _workspace: TempDir,
    pub output_dir: PathBuf,
}

/// 自动定位 `libs/` 下的 `NteMorphTargetPatch.exe`、`repak.exe` 与 `retoc.exe`。
pub fn locate_packager_tools() -> Result<PackagerTools> {
    let mut libs_candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        libs_candidates.push(dir.join("libs"));
        libs_candidates.push(dir.join("resources").join("libs"));
    }
    if let Ok(cwd) = std::env::current_dir() {
        libs_candidates.push(cwd.join("libs"));
        libs_candidates.push(cwd.join("..").join("ModManager").join("libs"));
    }
    libs_candidates.push(PathBuf::from(r"E:\Projects\ModManager\libs"));

    for libs_root in libs_candidates {
        let morph = libs_root.join("packager").join("NteMorphTargetPatch.exe");
        let repak = libs_root.join("repak").join("repak.exe");
        let retoc = libs_root.join("retoc").join("retoc.exe");
        if morph.is_file() && repak.is_file() && retoc.is_file() {
            return Ok(PackagerTools {
                morph_patch_exe: morph,
                repak_exe: repak,
                retoc_exe: retoc,
            });
        }
    }

    bail!(
        "未找到打包工具（NteMorphTargetPatch.exe ／ repak.exe ／ retoc.exe），请确认 libs 目录完整。"
    )
}

/// 执行纯原生 5 步封包：隔离复制 → MorphTarget 修复 → repak V11 → retoc UE5_6 → 校验三件套。
pub fn run_native_packager<F>(source_dir: &Path, mut report: F) -> Result<PackagedOutput>
where
    F: FnMut(&str, u8),
{
    if !source_dir.is_dir() {
        bail!("找不到待打包的源文件夹：{}", source_dir.display());
    }
    let canonical_source = fs::canonicalize(source_dir)
        .with_context(|| format!("无法解析源文件夹路径：{}", source_dir.display()))?;
    if canonical_source.parent().is_none() {
        bail!("不能选择磁盘根目录作为打包源文件夹。");
    }
    let folder_name = source_dir
        .file_name()
        .ok_or_else(|| anyhow::anyhow!("无法解析源文件夹名称"))?;

    let tools = locate_packager_tools()?;
    let workspace = tempfile::Builder::new()
        .prefix("ntemm-pack-")
        .tempdir()
        .context("创建临时打包工作目录失败")?;

    let xg_root = workspace.path().join("xg");
    let content_target = xg_root.join("HT").join("Content").join(folder_name);

    // 1. 隔离复制源目录至 xg/HT/Content/<源目录名>
    report("［1／5］正在准备打包内容目录……", 10);
    copy_dir_recursive(&canonical_source, &content_target)
        .with_context(|| format!("复制源目录至临时打包区失败：{}", source_dir.display()))?;

    // 2. 修复 Morph Target 数据
    report("［2／5］正在修复 Morph Target 数据……", 35);
    run_tool(
        &tools.morph_patch_exe,
        workspace.path(),
        &[xg_root.as_os_str()],
        "NteMorphTargetPatch 修复",
    )?;

    // 3. 调用 repak 压制 V11 基础 Pak
    report("［3／5］正在压制基础 Pak（V11）……", 60);
    let temp_base_pak = workspace.path().join("temp_base.pak");
    run_tool(
        &tools.repak_exe,
        workspace.path(),
        &[
            "pack".as_ref(),
            "--version".as_ref(),
            "V11".as_ref(),
            xg_root.as_os_str(),
            temp_base_pak.as_os_str(),
        ],
        "Repak 压包",
    )?;
    if !temp_base_pak.is_file() {
        bail!("Repak 执行完成但未生成 temp_base.pak，请检查源文件夹内容。");
    }

    // 4. 调用 retoc 转换 UE5_6 IO Store 三件套
    report("［4／5］正在转换为 IO Store 三件套（UE5_6）……", 82);
    let final_utoc = workspace.path().join(format!("{FINAL_MOD_STEM}.utoc"));
    run_tool(
        &tools.retoc_exe,
        workspace.path(),
        &[
            "to-zen".as_ref(),
            temp_base_pak.as_os_str(),
            final_utoc.as_os_str(),
            "--version".as_ref(),
            "UE5_6".as_ref(),
        ],
        "Retoc IO Store 转换",
    )?;

    // 5. 重命名主 pak 并校验三件套齐全
    report("［5／5］正在校验封包产物……", 95);
    let final_pak = workspace.path().join(format!("{FINAL_MOD_STEM}.pak"));
    let final_ucas = workspace.path().join(format!("{FINAL_MOD_STEM}.ucas"));
    if !final_utoc.is_file() || !final_ucas.is_file() {
        bail!("Retoc 转换未生成完整的 .utoc／.ucas 文件。");
    }
    fs::rename(&temp_base_pak, &final_pak).context("重命名 Mod_P.pak 失败")?;

    AppLogger::global().info(format!("原生封包完成：{}", source_dir.display()));
    let output_dir = workspace.path().to_path_buf();
    Ok(PackagedOutput {
        _workspace: workspace,
        output_dir,
    })
}

fn run_tool(exe: &Path, cwd: &Path, args: &[&std::ffi::OsStr], step_name: &str) -> Result<()> {
    let output = Command::new(exe)
        .creation_flags(CREATE_NO_WINDOW)
        .current_dir(cwd)
        .args(args)
        .output()
        .with_context(|| format!("无法启动{step_name}工具：{}", exe.display()))?;

    let mut combined = output.stdout;
    combined.extend_from_slice(&output.stderr);
    let log_text = decode_console_output(&combined).trim().to_string();
    if !log_text.is_empty() {
        AppLogger::global().debug(format!("{step_name}输出：{log_text}"));
    }

    if !output.status.success() {
        if log_text.is_empty() {
            bail!("{step_name}失败（退出码 {:?}）", output.status.code());
        }
        bail!("{step_name}失败：{log_text}");
    }
    Ok(())
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let src_path = entry.path();
        let dst_path = dst.join(entry.file_name());
        let meta = entry.metadata()?;
        if meta.is_dir() {
            copy_dir_recursive(&src_path, &dst_path)?;
        } else if meta.is_file() {
            fs::copy(&src_path, &dst_path)?;
        }
    }
    Ok(())
}
