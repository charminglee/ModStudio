//! 只读模组仓库扫描与 .nte-mod-manager.json 状态清单解析。

use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Deserialize;

use crate::logic::{MANIFEST_FILE_NAME, bundle_children};
use crate::{ModFileEntry, ModInfo};

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ManifestMod {
    #[serde(default)]
    disabled_sub_mods: Vec<String>,
    #[serde(default)]
    imported_at: String,
    #[serde(default)]
    invalid: bool,
}

#[derive(Debug, Default, Deserialize)]
struct ManifestFile {
    #[serde(default)]
    mods: HashMap<String, ManifestMod>,
}

fn load_manifest(backups_dir: &Path) -> ManifestFile {
    let path = backups_dir.join(MANIFEST_FILE_NAME);
    let Ok(raw) = fs::read_to_string(path) else {
        return ManifestFile::default();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

fn scan_directory_entries(dir: &Path) -> (Vec<ModFileEntry>, u64) {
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

fn format_system_time(time: SystemTime) -> String {
    let secs = time
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    // 简易日期戳，仅在清单缺失 importedAt 字段时回退使用。
    let days = secs / 86_400;
    let year = 1970 + days / 365;
    let rem = days % 365;
    let month = (rem / 30).min(11) + 1;
    let day = (rem % 30) + 1;
    format!("{year:04}-{month:02}-{day:02}")
}

/// 扫描备份目录与安装目录，生成只读模组清单；备份目录不可读时返回 `None`。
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
            .map(|m| m.imported_at.clone())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                fs::metadata(&source_path)
                    .and_then(|m| m.created().or_else(|_| m.modified()))
                    .map(format_system_time)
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

    Some(mods)
}
