//! 高层模组编排：同组互斥安装、批量操作、重新打包、备份目录迁移与游戏进程占用检测。

use std::collections::{BTreeMap, HashMap, HashSet};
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
pub fn detect_running_game_process(game: &modstudio_core::config::GameRules) -> Option<String> {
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
            if game.processes.iter().any(|p| lower.eq_ignore_ascii_case(p))
                || game
                    .process_fragments
                    .iter()
                    .any(|p| lower.contains(&p.to_ascii_lowercase()))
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
    mod_name: &str,
    categories: &[String],
    exempt_groups: &[String],
    mut report: F,
) -> OperationResult
where
    F: FnMut(&str, u8),
{
    let _write = crate::LIBRARY_WRITE.lock();
    let all = try_operation!(scan_mod_library(&paths.backups_dir, &paths.mods_dir));
    let Some(item) = all.iter().find(|item| item.name == mod_name) else {
        return OperationResult::err("模组已变化，请刷新后重试。");
    };
    let normalized = normalize_categories(categories);
    let group = exclusive_group(item, &normalized, exempt_groups);
    let conflicts: Vec<_> = all
        .iter()
        .filter(|old| {
            old.installed
                && old.name != item.name
                && group.is_some()
                && exclusive_group(old, &normalized, exempt_groups) == group
        })
        .collect();
    let msg = format!("正在安装 {}……", item.name);
    report(&msg, 0);
    repository::install_group(paths, item, &conflicts, |pct| report(&msg, pct))
}

fn exclusive_group<'a>(
    item: &'a ModInfo,
    categories: &[String],
    exempt: &[String],
) -> Option<(&'a str, &'a str)> {
    let name = secondary_name_for_mod(item, categories);
    (!name.is_empty() && !exempt.iter().any(|g| g == name))
        .then(|| (category_for_mod(item, categories), name))
}

#[derive(Debug, Clone)]
pub enum InstallScope {
    Selected(Vec<String>),
    Category(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallConflict {
    pub category: String,
    pub group: String,
    pub candidates: Vec<(String, bool)>,
    pub selected: Option<String>,
}

#[derive(Debug, Clone)]
pub struct BatchInstall {
    pub scope: InstallScope,
    pub conflicts: Vec<InstallConflict>,
}

impl BatchInstall {
    pub fn pending(&self) -> Option<(usize, &InstallConflict)> {
        self.conflicts
            .iter()
            .enumerate()
            .find(|(_, g)| g.selected.is_none())
    }

    fn resolve<'a>(
        &mut self,
        all: &'a [ModInfo],
        categories: &[String],
        exempt: &[String],
    ) -> Vec<&'a ModInfo> {
        let mut groups = BTreeMap::new();
        let mut targets = Vec::new();
        let selected: HashSet<_> = match &self.scope {
            InstallScope::Selected(names) => names.iter().collect(),
            _ => HashSet::new(),
        };
        for item in all {
            let include = match &self.scope {
                InstallScope::Category(cat) => {
                    cat == ALL_CATEGORY || category_for_mod(item, categories) == cat
                }
                InstallScope::Selected(_) => selected.contains(&item.name),
            };
            if !include {
                continue;
            }
            if let Some(key) = exclusive_group(item, categories, exempt) {
                groups.entry(key).or_insert_with(Vec::new).push(item);
            } else {
                targets.push(item);
            }
        }
        let previous = std::mem::take(&mut self.conflicts);
        for ((category, group), items) in groups {
            if items.len() == 1 {
                targets.push(items[0]);
                continue;
            }
            let candidates = items
                .iter()
                .map(|item| (item.name.clone(), item.installed))
                .collect::<Vec<_>>();
            let choice = previous
                .iter()
                .find(|g| g.category == category && g.group == group && g.candidates == candidates)
                .and_then(|g| g.selected.as_ref())
                .and_then(|name| items.iter().copied().find(|item| item.name == *name));
            if let Some(item) = choice {
                targets.push(item);
            }
            self.conflicts.push(InstallConflict {
                category: category.into(),
                group: group.into(),
                candidates,
                selected: choice.map(|i| i.name.clone()),
            });
        }
        targets
    }
}

pub fn execute_install(
    config: &AppConfigData,
    mut request: BatchInstall,
    mut report: impl FnMut(&str, u8),
) -> std::result::Result<OperationResult, BatchInstall> {
    let _write = crate::LIBRARY_WRITE.lock();
    let paths = RepoPaths::from_config(config);
    let all = match scan_mod_library(&paths.backups_dir, &paths.mods_dir) {
        Ok(items) => items,
        Err(e) => return Ok(OperationResult::err(format!("{e:#}"))),
    };
    let categories = normalize_categories(&config.categories);
    let exempt = &config.exclusive_install_exempt_groups;
    if let InstallScope::Selected(names) = &request.scope {
        let available: HashSet<_> = all.iter().map(|i| &i.name).collect();
        if names.iter().any(|n| !available.contains(n)) {
            return Ok(OperationResult::err("选中的模组已变化，请刷新后重试。"));
        }
    }
    let targets = request.resolve(&all, &categories, exempt);
    if request.pending().is_some() {
        return Err(request);
    }
    let mut installed: HashMap<_, Vec<_>> = HashMap::new();
    for item in all.iter().filter(|i| i.installed) {
        if let Some(key) = exclusive_group(item, &categories, exempt) {
            installed.entry(key).or_default().push(item);
        }
    }
    let mut added = 0;
    let mut replaced = 0;
    let mut unchanged = 0;
    let mut failures = Vec::new();
    let skipped: usize = request
        .conflicts
        .iter()
        .map(|g| g.candidates.len() - 1)
        .sum();
    let total = targets.len();
    for (idx, item) in targets.into_iter().enumerate() {
        let conflicts = exclusive_group(item, &categories, exempt)
            .and_then(|k| installed.remove(&k))
            .unwrap_or_default()
            .into_iter()
            .filter(|old| old.name != item.name)
            .collect::<Vec<_>>();
        if item.installed && conflicts.is_empty() {
            unchanged += 1;
            continue;
        }
        let msg = format!("正在安装 {}（{}／{total}）……", item.name, idx + 1);
        let result = repository::install_group(&paths, item, &conflicts, |pct| {
            report(&msg, ((idx * 100 + pct as usize) / total) as u8)
        });
        if !result.success {
            failures.push(result.message);
        } else if conflicts.is_empty() {
            added += 1;
        } else {
            replaced += 1;
        }
    }
    let summary = format!(
        "新增 {added}，替换 {replaced}，已安装 {unchanged}，未选用 {skipped}，失败 {}",
        failures.len()
    );
    Ok(if failures.is_empty() {
        OperationResult::ok(summary)
    } else {
        OperationResult::err(format!("{summary}\n{}", failures.join("\n")))
    })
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
    if action == BatchModAction::Install {
        return execute_install(
            config,
            BatchInstall {
                scope: InstallScope::Selected(names.to_vec()),
                conflicts: vec![],
            },
            report,
        )
        .unwrap_or_else(|_| OperationResult::err("请先逐组确认要安装的模组。"));
    }
    let _write = crate::LIBRARY_WRITE.lock();
    let paths = RepoPaths::from_config(config);
    let label = action.label();
    let by_name: HashMap<String, ModInfo> =
        try_operation!(scan_mod_library(&paths.backups_dir, &paths.mods_dir))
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
            BatchModAction::Install => unreachable!(),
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

    let packaged = match run_native_packager(&config.game, source_dir, |msg, pct| {
        report(msg, ((pct as u16 * 75) / 100) as u8);
    }) {
        Ok(out) => out,
        Err(error) => return OperationResult::err(format!("重新打包失败：{error:#}")),
    };

    report("正在替换模组源文件……", 80);
    let replaced = repository::replace_packaged_mod(&paths, mod_info, &packaged.output_dir);
    if !replaced.success {
        return replaced;
    }

    report("重新打包完成", 100);
    OperationResult::ok(format!("已重新打包并更新 {}", mod_info.name))
}

/// 备份目录事务迁移：同盘直接 rename，跨盘复制后切换，任一步失败自动倒序回滚。
pub fn migrate_backups(old_dir: &Path, new_dir: &Path, config_path: &Path) -> Result<()> {
    let _write = crate::LIBRARY_WRITE.lock();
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
        assert!(install_mod_exclusively(&paths, &white.name, &cats, &exempt, |_, _| {}).success);
        assert!(paths.mods_dir.join("黑羽-泳装-白").is_dir());

        // 安装同组「黑羽-泳装-黑」时应自动卸载「黑羽-泳装-白」
        let list = scan_mod_library(&paths.backups_dir, &paths.mods_dir).unwrap();
        let black = list.iter().find(|m| m.name == "黑羽-泳装-黑").unwrap();
        let occupied = paths.mods_dir.join(&black.name);
        fs::write(&occupied, "occupied").unwrap();
        assert!(!install_mod_exclusively(&paths, &black.name, &cats, &exempt, |_, _| {}).success);
        assert!(paths.mods_dir.join("黑羽-泳装-白").is_dir());
        fs::remove_file(&occupied).unwrap();
        use std::os::windows::fs::OpenOptionsExt;
        let lock = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(paths.backups_dir.join(crate::logic::MANIFEST_FILE_NAME))
            .unwrap();
        assert!(!install_mod_exclusively(&paths, &black.name, &cats, &exempt, |_, _| {}).success);
        assert!(paths.mods_dir.join("黑羽-泳装-白").is_dir());
        assert!(!occupied.exists());
        drop(lock);
        assert!(install_mod_exclusively(&paths, &black.name, &cats, &exempt, |_, _| {}).success);
        assert!(!paths.mods_dir.join("黑羽-泳装-白").exists());
        assert!(paths.mods_dir.join("黑羽-泳装-黑").is_dir());

        // 豁免组「UI」应允许同时安装两个
        let list = scan_mod_library(&paths.backups_dir, &paths.mods_dir).unwrap();
        let ui1 = list.iter().find(|m| m.name == "黑羽-UI-一").unwrap();
        let ui2 = list.iter().find(|m| m.name == "黑羽-UI-二").unwrap();
        assert!(install_mod_exclusively(&paths, &ui1.name, &cats, &exempt, |_, _| {}).success);
        assert!(install_mod_exclusively(&paths, &ui2.name, &cats, &exempt, |_, _| {}).success);
        assert!(paths.mods_dir.join("黑羽-UI-一").is_dir());
        assert!(paths.mods_dir.join("黑羽-UI-二").is_dir());
    }

    #[test]
    fn batch_requires_all_choices_before_any_write() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = RepoPaths {
            backups_dir: tmp.path().join("backup"),
            mods_dir: tmp.path().join("Paks/mods"),
        };
        let mut config = AppConfigData {
            backups_directory: paths.backups_dir.display().to_string(),
            mods_directory: paths.mods_dir.display().to_string(),
            categories: vec!["黑羽".into()],
            exclusive_install_exempt_groups: vec![],
            ..Default::default()
        };
        fs::create_dir_all(&paths.mods_dir).unwrap();
        let names = ["黑羽-A-白", "黑羽-A-黑", "黑羽-B-白", "黑羽-B-黑", "独立"];
        for name in names {
            let dir = paths.backups_dir.join(name);
            fs::create_dir_all(&dir).unwrap();
            for ext in ["pak", "ucas", "utoc"] {
                fs::write(dir.join(format!("m_P.{ext}")), "old").unwrap();
            }
        }
        let request = BatchInstall {
            scope: InstallScope::Selected(names.iter().rev().map(|s| s.to_string()).collect()),
            conflicts: vec![],
        };
        let mut req = execute_install(&config, request, |_, _| {}).unwrap_err();
        assert_eq!(req.conflicts.len(), 2);
        req.conflicts[0].selected = Some(names[1].into());
        let mut req = execute_install(&config, req, |_, _| {}).unwrap_err();
        assert_eq!(req.pending().unwrap().0, 1);
        assert_eq!(fs::read_dir(&paths.mods_dir).unwrap().count(), 0);
        req.conflicts[1].selected = Some(names[2].into());
        assert!(execute_install(&config, req, |_, _| {}).unwrap().success);
        for (i, name) in names.iter().enumerate() {
            assert_eq!(paths.mods_dir.join(name).exists(), matches!(i, 1 | 2 | 4));
        }
        config.exclusive_install_exempt_groups = vec!["A".into()];
        let req = execute_install(
            &config,
            BatchInstall {
                scope: InstallScope::Category(ALL_CATEGORY.into()),
                conflicts: vec![],
            },
            |_, _| {},
        )
        .unwrap_err();
        assert_eq!(req.conflicts.len(), 1);
        assert_eq!(req.conflicts[0].group, "B");
        let selected: Vec<_> = names.map(String::from).into();
        for action in [
            BatchModAction::Uninstall,
            BatchModAction::MarkInvalid,
            BatchModAction::UnmarkInvalid,
            BatchModAction::Remove,
        ] {
            let res = run_batch_mod_action(&config, action, &selected, |_, _| {});
            assert!(res.success, "{}", res.message);
            let items = scan_mod_library(&paths.backups_dir, &paths.mods_dir).unwrap();
            if action == BatchModAction::Remove {
                assert!(items.is_empty());
            } else {
                assert_eq!(items.len(), 5);
                assert!(items.iter().all(|item| !item.installed
                    && item.invalid == (action == BatchModAction::MarkInvalid)));
            }
        }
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
