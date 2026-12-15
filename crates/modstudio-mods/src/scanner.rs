//! 只读模组仓库扫描与 .nte-mod-manager.json 状态清单解析。

use anyhow::{Context, Result};
use std::fs;
use std::path::Path;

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
    pub items: Vec<ModInfo>,
    pub warnings: Vec<String>,
}

/// 依赖全库状态的写入必须使用完整扫描结果。
pub fn scan_mod_library(backups_dir: &Path, mods_dir: &Path) -> Result<Vec<ModInfo>> {
    let scan = scan_for_display(backups_dir, mods_dir)?;
    anyhow::ensure!(scan.warnings.is_empty(), "{}", scan.warnings.join("\n"));
    Ok(scan.items)
}

pub fn scan_for_display(backups_dir: &Path, mods_dir: &Path) -> Result<LibraryScan> {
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
        let install_path = mods_dir.join(&name);
        let installed = match fs::metadata(&install_path) {
            Ok(meta) => meta.is_dir(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
            Err(e) => {
                warnings.push(format!("无法读取「{name}」安装状态：{e}"));
                continue;
            }
        };
        let installation = installed.then(|| {
            let Ok(plan) = InstallPlan::from_entries(&files, disabled) else {
                return Installation::NeedsRepair;
            };
            let (installed_files, _) = match read_directory_entries(&install_path) {
                Ok(data) => data,
                Err(e) => {
                    warnings.push(format!("无法读取「{name}」安装文件：{e}"));
                    return Installation::NeedsRepair;
                }
            };
            let Ok(installed_plan) = InstallPlan::from_entries(&installed_files, &[]) else {
                return Installation::NeedsRepair;
            };
            if plan.packages.len() != installed_plan.packages.len() {
                return Installation::NeedsRepair;
            }
            let copied = meta.is_some_and(|entry| entry.copied_packages);
            for path in &plan.packages {
                let src = source_path.join(path);
                let dst = install_path.join(path);
                if copied {
                    if !dst.is_file()
                        || fs::metadata(src).map(|m| m.len()).ok()
                            != fs::metadata(dst).map(|m| m.len()).ok()
                    {
                        return Installation::NeedsRepair;
                    }
                } else if !same_file::is_same_file(src, dst).unwrap_or(false) {
                    return Installation::NeedsRepair;
                }
            }
            if copied || plan.packages.is_empty() {
                Installation::Copy
            } else {
                Installation::HardLink
            }
        });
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
            installed,
            installation,
            invalid: meta.is_some_and(|m| m.invalid),
            sub_mods: if subs.is_empty() { None } else { Some(subs) },
        });
    }

    // 与旧版保持一致：已安装模组优先展示（稳定排序）。
    mods.sort_by_key(|m| !m.installed);
    Ok(LibraryScan {
        items: mods,
        warnings,
    })
}

#[test]
fn unreadable_mod_does_not_hide_other_items_or_allow_partial_writes() {
    use std::os::windows::fs::OpenOptionsExt;
    let tmp = tempfile::tempdir().unwrap();
    let backup = tmp.path().join("backup");
    let mods = tmp.path().join("mods");
    for name in ["A", "B"] {
        fs::create_dir_all(backup.join(name)).unwrap();
    }
    let _locked = fs::OpenOptions::new()
        .read(true)
        .custom_flags(0x02000000)
        .share_mode(0)
        .open(backup.join("A"))
        .unwrap();
    let scan = scan_for_display(&backup, &mods).unwrap();
    assert_eq!(scan.items.len(), 1);
    assert_eq!(scan.items[0].name, "B");
    assert!(scan.warnings[0].contains("A"));
    assert!(scan_mod_library(&backup, &mods).is_err());
}
