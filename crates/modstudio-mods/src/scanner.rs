//! 只读模组仓库扫描与 .nte-mod-manager.json 状态清单解析。

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Read;
use std::path::Path;

use anyhow::{Context, Result};

use crate::logic::bundle_children;
use crate::manifest::{format_system_time_iso8601, load_manifest};
use crate::repository::InstallPlan;
use crate::{Installation, ModFileEntry, ModInfo};

/// 递归扫描单个目录构建排序后的文件树与总字节数。
pub(crate) fn read_directory_entries(dir: &Path) -> std::io::Result<(Vec<ModFileEntry>, u64)> {
    use std::os::windows::fs::MetadataExt;
    let mut dirs = Vec::new();
    let mut files = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().to_string();
        let meta = entry.metadata()?;
        if meta.file_attributes() & 0x400 != 0 {
            return Err(std::io::Error::other(format!(
                "模组目录包含重解析点：{}",
                entry.path().display()
            )));
        }
        if meta.is_dir() {
            dirs.push((name, entry.path()));
        } else if meta.is_file() {
            files.push((name, meta.len()));
        }
    }
    dirs.sort_by_key(|a| a.0.to_lowercase());
    files.sort_by_key(|a| a.0.to_lowercase());

    let mut result = Vec::with_capacity(dirs.len() + files.len());
    let mut total_size = 0u64;
    for (name, path) in dirs {
        let (children, sub_size) = read_directory_entries(&path)?;
        total_size = total_size.saturating_add(sub_size);
        result.push(ModFileEntry {
            name,
            size_bytes: sub_size,
            directory: true,
            children,
        });
    }
    for (name, size_bytes) in files {
        total_size = total_size.saturating_add(size_bytes);
        result.push(ModFileEntry {
            name,
            size_bytes,
            directory: false,
            children: Vec::new(),
        });
    }
    Ok((result, total_size))
}

pub struct LibraryScan {
    pub items:              Vec<ModInfo>,
    pub random_groups:      BTreeSet<String>,
    pub random_next_launch: BTreeMap<String, String>,
    pub warnings:           Vec<String>,
}

/// 依赖全库状态的写入必须使用完整扫描结果。
pub fn scan_mod_library(backups_dir: &Path, mods_dir: &Path) -> Result<Vec<ModInfo>> {
    let scan = scan_for_display(backups_dir, mods_dir)?;
    anyhow::ensure!(scan.warnings.is_empty(), "{}", scan.warnings.join("\n"));
    Ok(scan.items)
}

pub fn scan_for_display(backups_dir: &Path, mods_dir: &Path) -> Result<LibraryScan> {
    scan_library(backups_dir, mods_dir, false)
}

fn same_contents(source: &Path, target: &Path) -> std::io::Result<bool> {
    let mut source = fs::File::open(source)?;
    let mut target = fs::File::open(target)?;
    let mut remaining = source.metadata()?.len();
    if remaining != target.metadata()?.len() {
        return Ok(false);
    }
    let mut left = vec![0; remaining.min(128 * 1024) as usize];
    let mut right = vec![0; left.len()];
    while remaining > 0 {
        let len = remaining.min(left.len() as u64) as usize;
        source.read_exact(&mut left[..len])?;
        target.read_exact(&mut right[..len])?;
        if left[..len] != right[..len] {
            return Ok(false);
        }
        remaining -= len as u64;
    }
    Ok(true)
}

#[derive(Clone, Copy, PartialEq, Eq)]

pub(crate) enum InstallationCheck {
    Quick,
    Packages,
    Full,
}

pub(crate) fn check_installation(
    source: &Path,
    target: &Path,
    plan: &InstallPlan,
    copied: bool,
    check: InstallationCheck,
) -> Result<Installation> {

    let verify = check != InstallationCheck::Quick;
    let (files, _) = read_directory_entries(target)?;
    let Ok(installed) = InstallPlan::from_entries(&files, &[]) else {
        return Ok(Installation::NeedsRepair);
    };
    if plan.packages.len() != installed.packages.len()
        || (verify && plan.packages != installed.packages)
        || (check == InstallationCheck::Full && plan.files != installed.files)
    {
        return Ok(Installation::NeedsRepair);
    }
    let matches_copy = |path: &Path| {
        same_contents(&source.join(path), &target.join(path)).with_context(|| format!("无法校验「{}」", path.display()))
    };
    for path in &plan.packages {
        let src = source.join(path);
        let dst = target.join(path);
        let matches = if !copied {
            match same_file::is_same_file(src, dst) {
                Ok(same) => same,
                Err(error) if verify => {
                    return Err(error).with_context(|| format!("无法检查硬链接「{}」", path.display()));
                },
                Err(_) => false,
            }
        } else if verify {
            matches_copy(path)?
        } else {
            dst.is_file() && fs::metadata(src).map(|m| m.len()).ok() == fs::metadata(dst).map(|m| m.len()).ok()
        };
        if !matches {
            return Ok(Installation::NeedsRepair);
        }
    }

    if check == InstallationCheck::Full {
        for path in &plan.files {
            if !matches_copy(path)? {
                return Ok(Installation::NeedsRepair);
            }
        }
    }
    Ok(if copied || plan.packages.is_empty() {
        Installation::Copy
    } else {
        Installation::HardLink
    })
}

pub(crate) fn scan_library(backups_dir: &Path, mods_dir: &Path, verify_installed: bool) -> Result<LibraryScan> {
    let mut warnings = Vec::new();
    let _snapshot = crate::LIBRARY_WRITE.lock();
    let entries = fs::read_dir(backups_dir)
        .with_context(|| format!("无法读取模组备份目录：{}", backups_dir.display()))?;
    let manifest = load_manifest(backups_dir)?;

    let mut names = Vec::new();
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(e) => {
                warnings.push(format!("读取备份目录项失败：{e}"));
                continue;
            }
        };
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => names.push(name),
            Ok(_) => {}
            Err(e) => warnings.push(format!("无法识别备份目录项「{name}」：{e}")),
        }
    }
    names.sort_by_key(|a| a.to_lowercase());

    let mut mods = Vec::with_capacity(names.len());
    for name in names {
        let install_path = mods_dir.join(&name);
        let installed = match fs::metadata(&install_path) {
            Ok(meta) => meta.is_dir(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
            Err(e) => {
                warnings.push(format!("无法读取「{name}」安装状态：{e}"));
                continue;
            },
        };
        if verify_installed && !installed {
            continue;
        }
        let source_path = backups_dir.join(&name);
        let (files, size_bytes) = match read_directory_entries(&source_path) {
            Ok(data) => data,
            Err(e) => {
                warnings.push(format!("无法完整读取模组「{name}」：{e}"));
                continue;
            }
        };
        let meta = manifest.mods.get(&name);
        let disabled = meta.map(|m| m.disabled_sub_mods.as_slice()).unwrap_or(&[]);
        let subs = bundle_children(&files, disabled);
        let installation = if installed {
            let copied = meta.is_some_and(|entry| entry.copied_packages);
            let check = if verify_installed {
                InstallationCheck::Full
            } else {
                InstallationCheck::Quick
            };
            let state = match InstallPlan::from_entries(&files, disabled) {
                Ok(plan) => check_installation(&source_path, &install_path, &plan, copied, check),
                Err(error) if verify_installed => Err(error),
                Err(_) => Ok(Installation::NeedsRepair),
            };
            Some(match state {
                Ok(state) => state,
                Err(e) => {
                    warnings.push(format!("无法检查「{name}」安装文件：{e:#}"));
                    if verify_installed {
                        continue;
                    }
                    Installation::NeedsRepair
                },
            })
        } else {
            None
        };
        let imported_at = meta
            .and_then(|m| m.imported_at.clone())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                fs::metadata(&source_path)
                    .and_then(|m| m.created().or_else(|_| m.modified()))
                    .map(format_system_time_iso8601)
                    .unwrap_or_default()
            });

        mods.push(ModInfo {
            name,
            source_path: source_path.display().to_string(),
            size_bytes,
            files,
            imported_at,
            source_url: meta.and_then(|m| m.source_url.clone()),
            archive_md5: meta.and_then(|m| m.archive_md5.clone()),
            gamebanana: meta.and_then(|m| m.gamebanana.clone()),
            installed,
            installation,
            invalid: meta.is_some_and(|m| m.invalid),
            random_excluded: meta.is_some_and(|m| m.random_excluded),
            sub_mods: if subs.is_empty() { None } else { Some(subs) },
        });
    }

    // 与旧版保持一致：已安装模组优先展示（稳定排序）。
    mods.sort_by_key(|m| !m.installed);
    Ok(LibraryScan {
        items:              mods,
        random_groups:      manifest.random_groups,
        random_next_launch: manifest.random_next_launch,
        warnings,
    })
}

#[cfg(test)]
#[path = "tests/scanner.rs"]
mod tests;
