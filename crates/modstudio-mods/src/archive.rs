//! 7-Zip 压缩包解压与 ZIP 导出封装（UTF-8／GBK 自动解码与实时压缩进度）。

use std::fs;
use std::io::Read;
use std::os::windows::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Result, bail};
use uuid::Uuid;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const SUPPORTED_EXTENSIONS: &[&str] = &["zip", "rar", "7z"];

/// 判断文件路径是否为受支持的压缩包后缀（`.zip`、`.rar`、`.7z`）。
pub fn is_supported_archive(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase())
        .is_some_and(|ext| SUPPORTED_EXTENSIONS.contains(&ext.as_str()))
}

/// 定位 7-Zip 可执行文件（`NTE_7ZIP_PATH` → exe 同级 → `PATH` → 常见安装路径）。
pub fn find_7zip_executable() -> Option<PathBuf> {
    if let Ok(configured) = std::env::var("NTE_7ZIP_PATH") {
        let p = PathBuf::from(configured.trim());
        if p.is_file() {
            return Some(p);
        }
    }

    let roots = modstudio_core::paths::resource_roots().into_iter();
    let bundled = modstudio_core::paths::tool_dirs().map(|p| p.join("7zip"));
    let path = std::env::var_os("PATH").unwrap_or_default();
    let system = ["ProgramFiles", "ProgramFiles(x86)"]
        .into_iter()
        .filter_map(std::env::var_os)
        .map(|dir| PathBuf::from(dir).join("7-Zip"));
    for dir in roots
        .chain(bundled)
        .chain(std::env::split_paths(&path))
        .chain(system)
        .chain(
            std::env::var("SystemDrive")
                .ok()
                .map(|d| PathBuf::from(format!(r"{d}\7-Zip"))),
        )
    {
        if !dir.is_absolute() {
            continue;
        }
        for name in ["7z.exe", "7zz.exe"] {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// 优先按 UTF-8 解码，失败时回退至 GBK（兼容中文 Windows 控制台输出）。
pub fn decode_console_output(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_string(),
        Err(_) => encoding_rs::GBK.decode(bytes).0.into_owned(),
    }
}

/// 使用 7-Zip 将压缩包完整解压至指定目录。
pub fn extract_archive(
    seven_zip: &Path,
    archive_path: &Path,
    destination_dir: &Path,
) -> Result<()> {
    let out_arg = format!("-o{}", destination_dir.display());
    let output = Command::new(seven_zip)
        .creation_flags(CREATE_NO_WINDOW)
        .args(["x", "-y", "-aoa", &out_arg])
        .arg(archive_path)
        .output()
        .map_err(|error| anyhow::anyhow!("无法启动 7-Zip：{error}"))?;

    if output.status.success() {
        return Ok(());
    }

    let mut combined = output.stdout;
    combined.extend_from_slice(&output.stderr);
    let text = decode_console_output(&combined).trim().to_string();
    if text.is_empty() {
        bail!(
            "解压失败：7-Zip 异常退出（退出码 {:?}）",
            output.status.code()
        );
    }
    bail!("解压失败：{text}")
}

/// 将模组源目录压缩导出为 ZIP（实时解析百分比进度，并以临时文件原子落盘）。
pub fn create_zip_archive<F>(
    seven_zip: &Path,
    source_dir: &Path,
    archive_path: &Path,
    mut on_progress: F,
) -> Result<()>
where
    F: FnMut(u8),
{
    let source_real = fs::canonicalize(source_dir).map_err(|error| {
        anyhow::anyhow!("无法访问模组源目录：{}：{error}", source_dir.display())
    })?;
    let target_parent = archive_path
        .parent()
        .ok_or_else(|| anyhow::anyhow!("无效的导出路径：{}", archive_path.display()))?;
    fs::create_dir_all(target_parent)
        .map_err(|error| anyhow::anyhow!("无法创建导出目录：{error}"))?;
    let target_real = fs::canonicalize(target_parent)
        .map_err(|error| anyhow::anyhow!("无法访问导出目录：{error}"))?;

    if target_real.starts_with(&source_real) {
        bail!("请选择模组源目录以外的位置保存压缩包。");
    }

    let folder_name = source_dir
        .file_name()
        .ok_or_else(|| anyhow::anyhow!("无法获取模组目录名称"))?;
    let source_parent = source_dir
        .parent()
        .ok_or_else(|| anyhow::anyhow!("无法获取模组父目录"))?;

    let tmp_path = target_real.join(format!(".ntemm-export-{}.tmp", Uuid::new_v4()));
    let run_result = run_7zip_zip_with_progress(
        seven_zip,
        source_parent,
        &tmp_path,
        folder_name,
        &mut on_progress,
    );

    if let Err(error) = run_result {
        let _ = fs::remove_file(&tmp_path);
        return Err(error);
    }

    let final_path = target_real.join(
        archive_path
            .file_name()
            .ok_or_else(|| anyhow::anyhow!("导出文件名无效"))?,
    );
    if final_path.exists() {
        let _ = fs::remove_file(&final_path);
    }
    if let Err(error) = fs::rename(&tmp_path, &final_path) {
        let _ = fs::remove_file(&tmp_path);
        bail!("保存导出压缩包失败：{error}");
    }
    on_progress(100);
    Ok(())
}

fn run_7zip_zip_with_progress<F>(
    seven_zip: &Path,
    cwd: &Path,
    tmp_archive: &Path,
    folder_name: &std::ffi::OsStr,
    on_progress: &mut F,
) -> Result<()>
where
    F: FnMut(u8),
{
    let rel_target = format!(".\\{}", folder_name.to_string_lossy());
    let mut child = Command::new(seven_zip)
        .creation_flags(CREATE_NO_WINDOW)
        .current_dir(cwd)
        .args(["a", "-tzip", "-mcu=on", "-spd", "-bsp1", "-bso2", "--"])
        .arg(tmp_archive)
        .arg(rel_target)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| anyhow::anyhow!("无法启动 7-Zip：{error}"))?;

    let mut stderr_handle = child.stderr.take();
    let stderr_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(ref mut pipe) = stderr_handle {
            let _ = pipe.read_to_end(&mut buf);
        }
        buf
    });

    let mut last_percent: i32 = -1;
    let mut line_buf = String::new();
    if let Some(mut stdout) = child.stdout.take() {
        let mut chunk = [0u8; 512];
        loop {
            match stdout.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => {
                    for &byte in &chunk[..n] {
                        if matches!(byte, b'\r' | b'\n' | 0x08) {
                            if let Some(pct) = parse_leading_percent(&line_buf)
                                && pct as i32 > last_percent
                            {
                                last_percent = pct as i32;
                                on_progress(pct);
                            }
                            line_buf.clear();
                        } else {
                            line_buf.push(byte as char);
                        }
                    }
                }
                Err(_) => break,
            }
        }
    }

    let status = child
        .wait()
        .map_err(|error| anyhow::anyhow!("等待 7-Zip 完成失败：{error}"))?;
    let stderr_bytes = stderr_thread.join().unwrap_or_default();

    if status.success() {
        return Ok(());
    }

    let text = decode_console_output(&stderr_bytes).trim().to_string();
    if text.is_empty() {
        bail!("压缩失败：7-Zip 异常退出（退出码 {:?}）", status.code());
    }
    bail!("压缩失败：{text}")
}

fn parse_leading_percent(line: &str) -> Option<u8> {
    let trimmed = line.trim_start();
    let pct_pos = trimmed.find('%')?;
    let digits = &trimmed[..pct_pos];
    if digits.is_empty() || digits.len() > 3 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse::<u8>().ok().map(|v| v.min(99))
}
