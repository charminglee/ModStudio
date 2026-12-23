//! `.nte-mod-manager.json` 状态清单读写与原子落盘。

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use modstudio_core::config::normalize_path_input;
use serde::{Deserialize, Serialize};

use crate::OperationResult;
use crate::logic::MANIFEST_FILE_NAME;

pub type PackageMd5 = BTreeMap<PathBuf, String>;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub action: String,
    pub at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManifestMod {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub disabled_sub_mods: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub imported_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package_md5: Option<PackageMd5>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archive_md5: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gamebanana: Option<modstudio_core::release::GameBananaRelease>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_installed_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_uninstalled_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub invalid: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub random_excluded: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub copied_packages: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_packaging_path: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub history: Vec<HistoryEntry>,
}

fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    #[serde(skip)]
    original: Option<String>,
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub mods: BTreeMap<String, ManifestMod>,
    #[serde(default, rename = "randomGroups", skip_serializing_if = "BTreeSet::is_empty")]
    pub random_groups: BTreeSet<String>,
    #[serde(default, rename = "randomNextLaunch", skip_serializing_if = "BTreeMap::is_empty")]
    pub random_next_launch: BTreeMap<String, String>,
}

fn default_version() -> u32 {
    1
}

impl Default for Manifest {
    fn default() -> Self {
        Self {
            original:           None,
            version:            1,
            mods:               BTreeMap::new(),
            random_groups:      BTreeSet::new(),
            random_next_launch: BTreeMap::new(),
        }
    }
}

/// 生成 UTC ISO-8601 时间戳（如 `2026-12-14T03:05:09Z`）。
pub fn now_iso8601_utc() -> String {
    format_system_time_iso8601(SystemTime::now())
}

/// 将 `SystemTime` 格式化为 UTC ISO-8601 字符串（Howard Hinnant 日历算法，零外部依赖）。
pub fn format_system_time_iso8601(time: SystemTime) -> String {
    let total_secs = time
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (total_secs / 86_400) as i64;
    let secs_of_day = total_secs % 86_400;
    let hour = secs_of_day / 3600;
    let minute = (secs_of_day % 3600) / 60;
    let second = secs_of_day % 60;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { y + 1 } else { y };

    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

pub fn load_manifest(backups_dir: &Path) -> Result<Manifest> {
    let path = backups_dir.join(MANIFEST_FILE_NAME);
    let raw = match fs::read_to_string(&path) {
        Ok(raw) => raw,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Manifest::default());
        }
        Err(error) => {
            return Err(error).with_context(|| format!("无法读取状态清单：{}", path.display()));
        }
    };
    let mut manifest: Manifest =
        serde_json::from_str(&raw).with_context(|| format!("状态清单损坏：{}", path.display()))?;
    if manifest.version == 0 {
        manifest.version = 1;
    }
    manifest.original = Some(raw);
    Ok(manifest)
}

/// 以临时文件加原子重命名方式保存状态清单，失败时自动清理临时文件。
pub fn save_manifest(backups_dir: &Path, manifest: &Manifest) -> OperationResult {
    let _write = crate::LIBRARY_WRITE.lock();
    let path = backups_dir.join(MANIFEST_FILE_NAME);
    if let Err(error) = fs::create_dir_all(backups_dir) {
        return OperationResult::err(format!("无法创建模组备份目录：{error}"));
    }
    match fs::read_to_string(&path) {
        Ok(raw) if Some(&raw) == manifest.original.as_ref() => {}
        Err(error)
            if error.kind() == std::io::ErrorKind::NotFound && manifest.original.is_none() => {}
        Err(error) => return OperationResult::err(format!("无法复核状态清单：{error}")),
        _ => return OperationResult::err("状态清单已变化，请刷新后重试。"),
    }
    let body = match serde_json::to_string_pretty(manifest) {
        Ok(text) => text,
        Err(error) => return OperationResult::err(format!("序列化状态清单失败：{error}")),
    };
    let tmp = backups_dir.join(format!("{MANIFEST_FILE_NAME}.{}.tmp", uuid::Uuid::new_v4()));
    if let Err(error) = fs::write(&tmp, body.as_bytes()) {
        let _ = fs::remove_file(&tmp);
        return OperationResult::err(format!("写入临时状态清单失败：{error}"));
    }
    if let Err(error) = fs::rename(&tmp, &path) {
        let _ = fs::remove_file(&tmp);
        return OperationResult::err(format!("替换状态清单失败：{error}"));
    }
    OperationResult::ok("")
}

impl ManifestMod {
    pub(crate) fn rename_package_path(&mut self, from: &str, to: &str) -> bool {

        let Some(hashes) = &mut self.package_md5 else {

            return false;
        };

        let from = PathBuf::from(from.to_lowercase());

        let to = PathBuf::from(to.to_lowercase());

        if from == to || hashes.keys().any(|path| path.starts_with(&to)) {

            return false;
        }

        let mut moved = Vec::new();

        hashes.retain(|path, hash| {

            let Ok(suffix) = path.strip_prefix(&from) else {

                return true;
            };

            let target = if suffix.as_os_str().is_empty() {

                to.clone()
            } else {

                to.join(suffix)
            };

            moved.push((target, std::mem::take(hash)));

            false
        });

        let changed = !moved.is_empty();

        hashes.extend(moved);

        changed
    }

    pub fn record(&mut self, action: &str) {
        let now = now_iso8601_utc();

        match action {
            "imported" => self.imported_at = Some(now.clone()),
            "installed" => self.last_installed_at = Some(now.clone()),
            "uninstalled" => self.last_uninstalled_at = Some(now.clone()),
            _ => {}
        }
        self.status = Some(if action == "installed" {
            "installed".to_string()
        } else {
            "not-installed".to_string()
        });
        self.history.push(HistoryEntry {
            action: action.to_string(),
            at: now,
        });
    }
}

pub fn record_action(backups_dir: &Path, mod_name: &str, action: &str) -> OperationResult {
    let _write = crate::LIBRARY_WRITE.lock();
    let mut manifest = try_operation!(load_manifest(backups_dir));
    let entry = manifest.mods.entry(mod_name.to_string()).or_default();
    entry.record(action);
    manifest.version = 1;
    save_manifest(backups_dir, &manifest)
}

pub fn remove_entry(backups_dir: &Path, mod_name: &str) -> OperationResult {
    let _write = crate::LIBRARY_WRITE.lock();
    let mut manifest = try_operation!(load_manifest(backups_dir));
    manifest.mods.remove(mod_name);
    manifest.random_next_launch.retain(|_, pinned| pinned != mod_name);
    save_manifest(backups_dir, &manifest)
}

pub fn rename_entry(backups_dir: &Path, old_name: &str, new_name: &str) -> OperationResult {
    let _write = crate::LIBRARY_WRITE.lock();
    let mut manifest = try_operation!(load_manifest(backups_dir));
    if manifest.mods.contains_key(new_name) {
        return OperationResult::err(format!("状态清单中已存在同名模组：{new_name}"));
    }
    if let Some(entry) = manifest.mods.remove(old_name) {
        manifest.mods.insert(new_name.to_string(), entry);
    }
    for pinned in manifest.random_next_launch.values_mut() {
        if pinned == old_name {
            *pinned = new_name.to_string();
        }
    }
    save_manifest(backups_dir, &manifest)
}

pub fn last_packaging_path(backups_dir: &Path, mod_name: &str) -> String {
    if mod_name.trim().is_empty() {
        return String::new();
    }
    load_manifest(backups_dir)
        .ok()
        .and_then(|m| m.mods.get(mod_name)?.last_packaging_path.clone())
        .map(|path| normalize_path_input(&path))
        .unwrap_or_default()
}

pub fn set_last_packaging_path(backups_dir: &Path, mod_name: &str, path: &str) -> OperationResult {
    let _write = crate::LIBRARY_WRITE.lock();
    if mod_name.trim().is_empty() {
        return OperationResult::err("无法保存空的模组名称。");
    }
    let mut manifest = try_operation!(load_manifest(backups_dir));
    let entry = manifest.mods.entry(mod_name.to_string()).or_default();
    let cleaned = normalize_path_input(path);
    entry.last_packaging_path = if cleaned.is_empty() {
        None
    } else {
        Some(cleaned)
    };
    manifest.version = 1;
    save_manifest(backups_dir, &manifest)
}

#[cfg(test)]
#[path = "tests/manifest.rs"]
mod tests;
