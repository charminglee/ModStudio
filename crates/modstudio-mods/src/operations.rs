//! 高层模组编排：同组互斥安装、批量操作、重新打包、备份目录迁移与游戏进程占用检测。

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Result, bail};
use modstudio_core::config::AppConfigData;
use modstudio_core::logger::AppLogger;
use uuid::Uuid;

use crate::logic::{ALL_CATEGORY, category_for_mod, normalize_categories, secondary_name_for_mod};
use crate::manifest::{last_packaging_path, set_last_packaging_path};
use crate::packager::run_native_packager;
use crate::repository::{self, RepoPaths};
use crate::scanner::scan_mod_library;
use crate::{BatchModAction, ModInfo, OperationResult};

/// 检测游戏主体进程是否正在运行（若运行中返回命中的进程名，提醒用户避免 `.pak` 占用冲突）。
pub fn detect_running_game_process() -> Option<String> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };

    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }.ok()?;
    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };

    let mut matched = None;
    if unsafe { Process32FirstW(snapshot, &mut entry) }.is_ok() {
        loop {
            let end = entry
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.szExeFile.len());
            let name = String::from_utf16_lossy(&entry.szExeFile[..end]);
            let lower = name.to_ascii_lowercase();
            if lower == "ht-win64-shipping.exe"
                || lower == "ht.exe"
                || lower.contains("nevernesstoeverness")
            {
                matched = Some(name);
                break;
            }
            if unsafe { Process32NextW(snapshot, &mut entry) }.is_err() {
                break;
            }
        }
    }
    unsafe {
        let _ = CloseHandle(snapshot);
    }
    matched
}

/// 同一角色下同一二级名称分组仅允许安装一个模组；安装前自动卸载同组已装模组（豁免分组除外）。
pub fn install_mod_exclusively<F>(
    paths: &RepoPaths,
    mod_info: &ModInfo,
    categories: &[String],
    exempt_groups: &[String],
    mut report: F,
) -> OperationResult
where
    F: FnMut(&str, u8),
{
    let normalized = normalize_categories(categories);
    let cat_name = category_for_mod(mod_info, &normalized);
    let sec_name = secondary_name_for_mod(mod_info, &normalized);

    if !sec_name.is_empty() && !exempt_groups.iter().any(|g| g == sec_name) {
        let disabled = mod_info
            .sub_mods
            .iter()
            .flatten()
            .filter(|child| !child.enabled)
            .map(|child| child.name.clone())
            .collect::<Vec<_>>();
        if let Err(error) = repository::InstallPlan::from_entries(&mod_info.files, &disabled) {
            return OperationResult::err(error.to_string());
        }
        let all_mods = scan_mod_library(&paths.backups_dir, &paths.mods_dir).unwrap_or_default();
        for installed in all_mods {
            if !installed.installed || installed.name == mod_info.name {
                continue;
            }
            if category_for_mod(&installed, &normalized) != cat_name
                || secondary_name_for_mod(&installed, &normalized) != sec_name
            {
                continue;
            }
            let msg = format!("正在卸载同组模组 {}……", installed.name);
            report(&msg, 0);
            AppLogger::global().info(format!(
                "独占安装：自动卸载同组模组 {}（与 {} 同属「{sec_name}」组）",
                installed.name, mod_info.name
            ));
            let res = repository::uninstall(paths, &installed);
            if !res.success {
                return OperationResult::err(format!(
                    "无法自动卸载同组模组 {}：{}",
                    installed.name, res.message
                ));
            }
        }
    }

    let install_msg = format!("正在安装 {}……", mod_info.name);
    report(&install_msg, 0);
    repository::install(paths, mod_info, |pct| report(&install_msg, pct))
}

/// 按当前分类批量全部安装或全部卸载。
pub fn change_installation_for_all<F>(
    config: &AppConfigData,
    install_mode: bool,
    category: &str,
    mut report: F,
) -> OperationResult
where
    F: FnMut(&str, u8),
{
    let paths = RepoPaths::from_config(config);
    let normalized = normalize_categories(&config.categories);
    let all_mods = scan_mod_library(&paths.backups_dir, &paths.mods_dir).unwrap_or_default();
    let pending: Vec<ModInfo> = all_mods
        .into_iter()
        .filter(|m| {
            m.installed != install_mode
                && (category == ALL_CATEGORY || category_for_mod(m, &normalized) == category)
        })
        .collect();

    let action_label = if install_mode { "安装" } else { "卸载" };
    let total = pending.len();
    if total == 0 {
        return OperationResult::ok(format!("当前分类没有需要{action_label}的模组。"));
    }

    let mut changed = 0usize;
    let mut failures = Vec::new();
    for (idx, item) in pending.into_iter().enumerate() {
        let header = format!("正在{action_label} {}（{}／{total}）……", item.name, idx + 1);
        report(&header, ((idx * 100) / total) as u8);
        let res = if install_mode {
            install_mod_exclusively(
                &paths,
                &item,
                &config.categories,
                &config.exclusive_install_exempt_groups,
                |msg, pct| {
                    let overall = ((idx * 100 + pct as usize) / total).min(99) as u8;
                    report(msg, overall);
                },
            )
        } else {
            repository::uninstall(&paths, &item)
        };
        if res.success {
            changed += 1;
        } else {
            failures.push(format!("{}：{}", item.name, res.message));
        }
    }
    report("操作完成", 100);

    let summary = format!("已{action_label} {changed} 个模组");
    AppLogger::global().info(format!(
        "批量{action_label}完成：成功 {changed} 个，失败 {} 个（分类：{category}）",
        failures.len()
    ));
    if failures.is_empty() {
        OperationResult::ok(summary)
    } else {
        OperationResult::err(format!("{summary}\n{}", failures.join("\n")))
    }
}

/// 对选中的多个模组批量执行同一写操作。
pub fn run_batch_mod_action<F>(
    config: &AppConfigData,
    action: BatchModAction,
    names: &[String],
    mut report: F,
) -> OperationResult
where
    F: FnMut(&str, u8),
{
    let paths = RepoPaths::from_config(config);
    let label = action.label();
    let by_name: HashMap<String, ModInfo> = scan_mod_library(&paths.backups_dir, &paths.mods_dir)
        .unwrap_or_default()
        .into_iter()
        .map(|m| (m.name.clone(), m))
        .collect();

    let total = names.len().max(1);
    let mut changed = 0usize;
    let mut failures = Vec::new();

    for (idx, name) in names.iter().enumerate() {
        let Some(item) = by_name.get(name) else {
            failures.push(format!("{name}：找不到模组"));
            continue;
        };
        let header = format!("正在{label} {name}（{}／{total}）……", idx + 1);
        report(&header, ((idx * 100) / total) as u8);

        let res = match action {
            BatchModAction::Install => install_mod_exclusively(
                &paths,
                item,
                &config.categories,
                &config.exclusive_install_exempt_groups,
                |msg, pct| {
                    let overall = ((idx * 100 + pct as usize) / total).min(99) as u8;
                    report(msg, overall);
                },
            ),
            BatchModAction::Uninstall => repository::uninstall(&paths, item),
            BatchModAction::Remove => repository::remove_mod(&paths, item),
            BatchModAction::MarkInvalid => {
                let mut ok = OperationResult::ok("");
                if item.installed {
                    ok = repository::uninstall(&paths, item);
                }
                if ok.success {
                    repository::set_invalid(&paths, item, true)
                } else {
                    ok
                }
            }
            BatchModAction::UnmarkInvalid => repository::set_invalid(&paths, item, false),
            BatchModAction::Reinstall => {
                if !item.installed {
                    OperationResult::err("未安装，无法重新安装")
                } else {
                    repository::install(&paths, item, |pct| {
                        let overall = ((idx * 100 + pct as usize) / total).min(99) as u8;
                        report(&header, overall);
                    })
                }
            }
        };

        if res.success {
            changed += 1;
        } else {
            failures.push(format!("{name}：{}", res.message));
        }
    }
    report("批量操作完成", 100);

    let summary = format!("已{label} {changed} 个模组");
    if failures.is_empty() {
        OperationResult::ok(summary)
    } else {
        OperationResult::err(format!("{summary}\n{}", failures.join("\n")))
    }
}

/// 解析重新打包应使用的源文件夹（遵循 `auto_use_last_packaging_path` 配置）。
pub fn resolve_reusable_packaging_source(
    config: &AppConfigData,
    mod_name: &str,
) -> Option<PathBuf> {
    if !config.auto_use_last_packaging_path {
        return None;
    }
    let last = last_packaging_path(Path::new(&config.backups_directory), mod_name);
    let candidate = PathBuf::from(&last);
    candidate.is_dir().then_some(candidate)
}

/// 原生重新打包单个模组：记录源目录 → 5 步封包 → 原子替换源文件 → 已安装时自动重装。
pub fn repackage_mod<F>(
    config: &AppConfigData,
    mod_info: &ModInfo,
    source_dir: &Path,
    mut report: F,
) -> OperationResult
where
    F: FnMut(&str, u8),
{
    let paths = RepoPaths::from_config(config);
    let saved_path = set_last_packaging_path(
        &paths.backups_dir,
        &mod_info.name,
        &source_dir.display().to_string(),
    );
    if !saved_path.success {
        return saved_path;
    }

    let packaged = match run_native_packager(source_dir, |msg, pct| {
        report(msg, ((pct as u16 * 75) / 100) as u8);
    }) {
        Ok(out) => out,
        Err(error) => return OperationResult::err(format!("重新打包失败：{error:#}")),
    };

    report("正在替换模组源文件……", 80);
    let replaced = repository::replace_packaged_mod(mod_info, &packaged.output_dir);
    if !replaced.success {
        return replaced;
    }

    if mod_info.installed {
        report("正在重新安装更新后的模组……", 88);
        let i = repository::install(&paths, mod_info, |pct| {
            report("正在重新安装更新后的模组……", 88 + (pct / 9).min(12));
        });
        if !i.success {
            return i;
        }
    }

    report("重新打包完成", 100);
    OperationResult::ok(format!("已重新打包并更新 {}", mod_info.name))
}

/// 备份目录事务迁移：同盘直接 rename，跨盘复制后切换，任一步失败自动倒序回滚。
pub fn migrate_backups(old_dir: &Path, new_dir: &Path, config_path: &Path) -> Result<()> {
    if old_dir == new_dir {
        return Ok(());
    }
    let src = normalize_path_for_compare(old_dir);
    let dst = normalize_path_for_compare(new_dir);
    if src == dst {
        return Ok(());
    }
    if dst.starts_with(&src) || src.starts_with(&dst) {
        bail!("新旧备份目录不能互相包含。");
    }
    if old_dir.parent().is_none() || new_dir.parent().is_none() {
        bail!("不能将磁盘根目录用于备份目录迁移。");
    }
    if let Ok(cfg_real) = fs::canonicalize(config_path) {
        let cfg_norm = normalize_path_for_compare(&cfg_real);
        if cfg_norm.starts_with(&src) {
            bail!("原备份目录包含正在使用的配置文件，无法迁移。");
        }
    }

    if old_dir.exists() && !old_dir.is_dir() {
        bail!("原备份路径不是目录：{}", old_dir.display());
    }
    if new_dir.exists() {
        if !new_dir.is_dir() {
            bail!("目标备份路径不是目录：{}", new_dir.display());
        }
        if fs::read_dir(new_dir)?.next().is_some() {
            bail!("请选择一个空的备份目录：{}", new_dir.display());
        }
    }

    AppLogger::global().info(format!(
        "正在迁移模组备份：{} → {}",
        old_dir.display(),
        new_dir.display()
    ));

    if let Some(parent) = new_dir.parent() {
        fs::create_dir_all(parent)?;
    }

    if !old_dir.exists() {
        fs::create_dir_all(new_dir)?;
        return Ok(());
    }

    if new_dir.exists() {
        fs::remove_dir(new_dir)?;
    }

    match fs::rename(old_dir, new_dir) {
        Ok(()) => {
            AppLogger::global().info(format!("模组备份迁移完成：{}", new_dir.display()));
            Ok(())
        }
        Err(_) => {
            // 跨磁盘迁移：先复制到目标父目录临时文件夹，再切换并清理旧目录。
            let dst_parent = new_dir
                .parent()
                .ok_or_else(|| anyhow::anyhow!("无法获取目标父目录"))?;
            let staging = dst_parent.join(format!(".ntemm-migrate-{}", Uuid::new_v4()));
            if let Err(error) = copy_tree(old_dir, &staging) {
                let _ = fs::remove_dir_all(&staging);
                bail!("跨磁盘复制模组备份失败：{error:#}");
            }
            if let Err(error) = fs::rename(&staging, new_dir) {
                let _ = fs::remove_dir_all(&staging);
                bail!("切换目标备份目录失败：{error}");
            }
            if let Err(error) = fs::remove_dir_all(old_dir) {
                AppLogger::global().warning(format!(
                    "备份已迁移至新目录，但原目录未能完全清理（{}）：{error}",
                    old_dir.display()
                ));
            }
            AppLogger::global().info(format!("跨磁盘模组备份迁移完成：{}", new_dir.display()));
            Ok(())
        }
    }
}

fn resolve_existing_ancestor(path: &Path) -> PathBuf {
    if let Ok(real) = fs::canonicalize(path) {
        return real;
    }
    match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) if parent != path => {
            resolve_existing_ancestor(parent).join(name)
        }
        _ => path.to_path_buf(),
    }
}

fn normalize_path_for_compare(path: &Path) -> String {
    let resolved = resolve_existing_ancestor(path);
    let raw = resolved.to_string_lossy().replace('\\', "/");
    let stripped = raw.strip_prefix("//?/").unwrap_or(&raw);
    let trimmed = stripped.trim_end_matches('/').to_ascii_lowercase();
    format!("{trimmed}/")
}

fn copy_tree(src: &Path, dst: &Path) -> Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let name = entry.file_name();
        if name.to_string_lossy().starts_with(".ntemm-migrate-") {
            continue;
        }
        let s = entry.path();
        let d = dst.join(name);
        if s.is_dir() {
            copy_tree(&s, &d)?;
        } else {
            fs::copy(&s, &d)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exclusive_install_uninstalls_same_group_and_respects_exempt() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = RepoPaths {
            backups_dir: tmp.path().join("Backups"),
            mods_dir: tmp.path().join("Paks").join("~mods"),
        };
        fs::create_dir_all(&paths.backups_dir).unwrap();
        fs::create_dir_all(&paths.mods_dir).unwrap();

        for name in ["黑羽-泳装-白", "黑羽-泳装-黑", "黑羽-UI-一", "黑羽-UI-二"] {
            let dir = paths.backups_dir.join(name);
            fs::create_dir_all(&dir).unwrap();
            for ext in ["pak", "ucas", "utoc"] {
                fs::write(dir.join(format!("m_P.{ext}")), "data").unwrap();
            }
        }
        let cats = vec!["黑羽".to_string()];
        let exempt = vec!["UI".to_string()];

        let list = scan_mod_library(&paths.backups_dir, &paths.mods_dir).unwrap();
        let white = list.iter().find(|m| m.name == "黑羽-泳装-白").unwrap();
        assert!(install_mod_exclusively(&paths, white, &cats, &exempt, |_, _| {}).success);
        assert!(paths.mods_dir.join("黑羽-泳装-白").is_dir());

        // 安装同组「黑羽-泳装-黑」时应自动卸载「黑羽-泳装-白」
        let list = scan_mod_library(&paths.backups_dir, &paths.mods_dir).unwrap();
        let black = list.iter().find(|m| m.name == "黑羽-泳装-黑").unwrap();
        assert!(install_mod_exclusively(&paths, black, &cats, &exempt, |_, _| {}).success);
        assert!(!paths.mods_dir.join("黑羽-泳装-白").exists());
        assert!(paths.mods_dir.join("黑羽-泳装-黑").is_dir());

        // 豁免组「UI」应允许同时安装两个
        let list = scan_mod_library(&paths.backups_dir, &paths.mods_dir).unwrap();
        let ui1 = list.iter().find(|m| m.name == "黑羽-UI-一").unwrap();
        let ui2 = list.iter().find(|m| m.name == "黑羽-UI-二").unwrap();
        assert!(install_mod_exclusively(&paths, ui1, &cats, &exempt, |_, _| {}).success);
        assert!(install_mod_exclusively(&paths, ui2, &cats, &exempt, |_, _| {}).success);
        assert!(paths.mods_dir.join("黑羽-UI-一").is_dir());
        assert!(paths.mods_dir.join("黑羽-UI-二").is_dir());
    }

    #[test]
    fn migrate_backups_moves_directory_and_rejects_nested() {
        let tmp = tempfile::tempdir().unwrap();
        let old_dir = tmp.path().join("old_backups");
        let new_dir = tmp.path().join("new_backups");
        let cfg = tmp.path().join("NteModManager.ini");
        fs::create_dir_all(old_dir.join("mod_a")).unwrap();
        fs::write(old_dir.join("mod_a").join("a_P.pak"), "hello").unwrap();
        fs::write(&cfg, "[Paths]\n").unwrap();

        // 禁止嵌套目录
        assert!(migrate_backups(&old_dir, &old_dir.join("sub"), &cfg).is_err());

        // 正常迁移
        migrate_backups(&old_dir, &new_dir, &cfg).unwrap();
        assert!(!old_dir.exists());
        assert!(new_dir.join("mod_a").join("a_P.pak").is_file());
    }
}
