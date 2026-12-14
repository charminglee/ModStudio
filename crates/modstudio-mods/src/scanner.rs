//! 只读模组仓库扫描与 .nte-mod-manager.json 状态清单解析。

use std::fs;
use std::path::Path;

use crate::logic::bundle_children;
use crate::manifest::{format_system_time_iso8601, load_manifest};
use crate::{ModFileEntry, ModInfo};

/// 递归扫描单个目录构建排序后的文件树与总字节数。
pub fn scan_directory_entries(dir: &Path) -> (Vec<ModFileEntry>, u64) {
    let Ok(entries) = fs::read_dir(dir) else {
        return (Vec::new(), 0);
    };
    let mut dirs = Vec::new();
    let mut files = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let path = entry.path();
        if let Ok(meta) = entry.metadata() {
            if meta.is_dir() {
                dirs.push((name, path));
            } else if meta.is_file() {
                files.push((name, meta.len()));
            }
        }
    }
    dirs.sort_by_key(|a| a.0.to_lowercase());
    files.sort_by_key(|a| a.0.to_lowercase());

    let mut result = Vec::with_capacity(dirs.len() + files.len());
    let mut total_size = 0u64;
    for (name, path) in dirs {
        let (children, sub_size) = scan_directory_entries(&path);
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
    (result, total_size)
}

/// 扫描备份目录与安装目录，生成模组清单（已安装排在前，稳定排序）；备份目录不可读时返回 `None`。
pub fn scan_mod_library(backups_dir: &Path, mods_dir: &Path) -> Option<Vec<ModInfo>> {
    let entries = fs::read_dir(backups_dir).ok()?;
    let manifest = load_manifest(backups_dir);

    let mut names = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        if entry.path().is_dir() {
            names.push(name);
        }
    }
    names.sort_by_key(|a| a.to_lowercase());

    let mut mods = Vec::with_capacity(names.len());
    for name in names {
        let source_path = backups_dir.join(&name);
        let (files, size_bytes) = scan_directory_entries(&source_path);
        let meta = manifest.mods.get(&name);
        let disabled = meta.map(|m| m.disabled_sub_mods.as_slice()).unwrap_or(&[]);
        let subs = bundle_children(&files, disabled);
        let installed = mods_dir.join(&name).is_dir();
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
            invalid: meta.is_some_and(|m| m.invalid),
            sub_mods: if subs.is_empty() { None } else { Some(subs) },
        });
    }

    // 与旧版保持一致：已安装模组优先展示（稳定排序）。
    mods.sort_by_key(|m| !m.installed);
    Some(mods)
}
