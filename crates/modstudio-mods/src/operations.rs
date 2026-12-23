//! 高层模组编排：同组互斥安装、批量操作、重新打包、备份目录迁移与游戏进程占用检测。

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};

use anyhow::{Result, bail};
use modstudio_core::config::{AppConfigData, GameRules};
use modstudio_core::logger::AppLogger;
use uuid::Uuid;

use crate::logic::{ALL_CATEGORY, category_for_mod, exclusive_group, normalize_categories};
use crate::manifest::{last_packaging_path, load_manifest, save_manifest, set_last_packaging_path};
use crate::packager::run_native_packager;
use crate::repository::{self, RepoPaths};
use crate::scanner::{scan_library, scan_mod_library};
use crate::{BatchModAction, Installation, ModInfo, OperationResult};

/// 检测游戏主体进程是否正在运行（若运行中返回命中的进程名，提醒用户避免 `.pak` 占用冲突）。
pub fn detect_running_game_process(game: &GameRules) -> Option<String> {
    find_running_process(|name| matches_game_process(game, name))
}

fn matches_game_process(game: &GameRules, name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    game.processes.iter().any(|p| lower.eq_ignore_ascii_case(p))
        || game
            .process_fragments
            .iter()
            .any(|p| !p.is_empty() && lower.contains(&p.to_ascii_lowercase()))
}

pub fn find_running_process(matches: impl Fn(&str) -> bool) -> Option<String> {
    running_processes()
        .find(|(_, name)| matches(name))
        .map(|(_, name)| name)
}

fn running_processes() -> impl Iterator<Item = (u32, String)> {
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    };

    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }
        .ok()
        .map(|raw| unsafe { OwnedHandle::from_raw_handle(raw.0) });
    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut first = true;
    std::iter::from_fn(move || {
        let raw = HANDLE(snapshot.as_ref()?.as_raw_handle());
        if first {
            first = false;
            unsafe { Process32FirstW(raw, &mut entry) }.ok()?;
        } else {
            unsafe { Process32NextW(raw, &mut entry) }.ok()?;
        }
        let end = entry
            .szExeFile
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(entry.szExeFile.len());
        Some((entry.th32ProcessID, String::from_utf16_lossy(&entry.szExeFile[..end])))
    })
}

#[derive(Debug, Clone)]
pub struct RunningGame {
    processes: std::sync::Arc<[(String, Result<OwnedHandle>)]>,
}

impl PartialEq for RunningGame {
    fn eq(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.processes, &other.processes)
    }
}

impl Eq for RunningGame {}

impl std::fmt::Display for RunningGame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.names())
    }
}

impl RunningGame {
    pub fn detect(game: &GameRules) -> Option<Self> {
        Self::capture(game, running_processes())
    }

    fn capture(game: &GameRules, snapshot: impl Iterator<Item = (u32, String)>) -> Option<Self> {
        let processes: Vec<_> = snapshot
            .filter(|(_, name)| matches_game_process(game, name))
            .map(|(pid, name)| {
                let handle = Self::open(pid, &name);
                (name, handle)
            })
            .collect();
        (!processes.is_empty()).then_some(Self { processes: processes.into() })
    }

    pub fn names(&self) -> String {
        self.processes
            .iter()
            .map(|(name, _)| name.as_str())
            .collect::<Vec<_>>()
            .join("、")
    }

    // 提示显示期间持有原进程句柄，避免重试时误关新启动的同名进程。
    fn open(pid: u32, name: &str) -> Result<OwnedHandle> {
        use windows::Win32::System::Threading::{
            OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
            QueryFullProcessImageNameW,
        };
        use windows::core::PWSTR;

        if pid == std::process::id() {
            bail!("不能结束当前应用。");
        }
        let access = PROCESS_TERMINATE | PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION;
        let raw = unsafe { OpenProcess(access, false, pid) }?;
        let handle = unsafe { OwnedHandle::from_raw_handle(raw.0) };
        let mut path = vec![0u16; 32768];
        let mut len = path.len() as u32;
        unsafe { QueryFullProcessImageNameW(raw, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut len) }?;
        let image = String::from_utf16_lossy(&path[..len as usize]);
        if Path::new(&image).file_name().and_then(|s| s.to_str()) != Some(name) {
            bail!("游戏进程已变更，请重试。");
        }
        Ok(handle)
    }

    pub fn has_all_handles(&self) -> bool {
        self.processes.iter().all(|(_, handle)| handle.is_ok())
    }

    pub fn terminate(&self) -> Result<()> {
        for (name, handle) in self.processes.iter() {
            let handle = handle.as_ref().map_err(|error| anyhow::anyhow!("「{name}」：{error}"))?;
            if let Err(error) = Self::terminate_process(handle) {
                bail!("「{name}」：{error}");
            }
        }
        Ok(())
    }

    fn terminate_process(handle: &OwnedHandle) -> Result<()> {
        use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT};
        use windows::Win32::System::Threading::{TerminateProcess, WaitForSingleObject};

        let raw = HANDLE(handle.as_raw_handle());
        if unsafe { WaitForSingleObject(raw, 0) } == WAIT_OBJECT_0 {
            return Ok(());
        }
        let result = unsafe { TerminateProcess(raw, 1) };
        match unsafe { WaitForSingleObject(raw, if result.is_ok() { 5000 } else { 0 }) } {
            WAIT_OBJECT_0 => Ok(()),
            WAIT_TIMEOUT => {
                result?;
                bail!("等待游戏进程退出超时。")
            },
            _ => Err(std::io::Error::last_os_error().into()),
        }
    }
}

/// 同一角色下同一二级名称分组仅允许安装一个模组；安装前自动卸载同组已装模组（豁免分组除外）。
pub fn install_mod_exclusively<F>(config: &AppConfigData, mod_name: &str, mut report: F) -> OperationResult
where
    F: FnMut(&str, u8),
{
    let _write = crate::LIBRARY_WRITE.lock();
    let paths = RepoPaths::from_config(config);
    let all = try_operation!(scan_mod_library(&paths.backups_dir, &paths.mods_dir));
    let Some(item) = all.iter().find(|item| item.name == mod_name) else {
        return OperationResult::err("模组已变化，请刷新后重试。");
    };
    let normalized = normalize_categories(&config.categories);
    let exempt_groups = &config.exclusive_install_exempt_groups;
    let group = exclusive_group(&item.name, &normalized, exempt_groups);
    let conflicts: Vec<_> = all
        .iter()
        .filter(|old| {
            old.installed
                && old.name != item.name
                && group.is_some()
                && exclusive_group(&old.name, &normalized, exempt_groups) == group
        })
        .collect();
    if (item.installed || !conflicts.is_empty())
        && let Some(process) = RunningGame::detect(&config.game)
    {
        let msg = format!("游戏进程「{process}」正在运行，无法覆盖或替换已安装的模组。");
        AppLogger::global().warning(msg.clone());
        return OperationResult::blocked(msg, process);
    }
    let msg = format!("正在安装 {}……", item.name);
    report(&msg, 0);
    repository::install_group(&paths, item, &conflicts, |pct| report(&msg, pct))
}

#[derive(Debug, Clone)]
pub enum InstallScope {
    Selected(Vec<String>),
    Category(String),
    RandomOnLaunch,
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
        random_groups: &BTreeSet<String>,
        random_next_launch: &BTreeMap<String, String>,
    ) -> Vec<&'a ModInfo> {
        let mut groups: BTreeMap<(&str, &str), Vec<&'a ModInfo>> = BTreeMap::new();
        let mut pinned_groups: BTreeMap<(&str, &str), &'a ModInfo> = BTreeMap::new();
        let mut targets = Vec::new();
        let random = matches!(self.scope, InstallScope::RandomOnLaunch);
        let selected: HashSet<_> = match &self.scope {
            InstallScope::Selected(names) => names.iter().collect(),
            _ => HashSet::new(),
        };
        for item in all {
            if random {
                if item.invalid {
                    continue;
                }
                let Some(key) = exclusive_group(&item.name, categories, exempt) else {
                    continue;
                };
                let group_key = format!("{}-{}", key.0, key.1);
                if !random_groups.contains(&group_key) {
                    continue;
                }
                if random_next_launch
                    .get(&group_key)
                    .is_some_and(|name| name == &item.name)
                {
                    pinned_groups.insert(key, item);
                    groups.entry(key).or_default();
                } else if !item.random_excluded {
                    groups.entry(key).or_default().push(item);
                }
                continue;
            }
            let include = match &self.scope {
                InstallScope::Category(cat) => {
                    cat == ALL_CATEGORY || category_for_mod(item, categories) == cat
                },
                InstallScope::Selected(_) => selected.contains(&item.name),
                InstallScope::RandomOnLaunch => unreachable!(),
            };
            if !include {
                continue;
            }
            if let Some(key) = exclusive_group(&item.name, categories, exempt) {
                groups.entry(key).or_default().push(item);
            } else {
                targets.push(item);
            }
        }
        let previous = std::mem::take(&mut self.conflicts);
        for ((category, group), items) in groups {
            if random {
                if let Some(pinned) = pinned_groups.remove(&(category, group)) {
                    targets.push(pinned);
                } else if !items.is_empty() {
                    targets.push(items[fastrand::usize(..items.len())]);
                }
                continue;
            }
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
    let random = matches!(request.scope, InstallScope::RandomOnLaunch);
    if random && !config.random_on_launch_enabled {
        return Ok(OperationResult::ok(""));
    }
    let _write = crate::LIBRARY_WRITE.lock();
    let paths = RepoPaths::from_config(config);
    let categories = normalize_categories(&config.categories);
    let exempt = &config.exclusive_install_exempt_groups;
    let (random_groups, random_next_launch) = if random {
        let manifest = match load_manifest(&paths.backups_dir) {
            Ok(manifest) => manifest,
            Err(error) => return Ok(OperationResult::err(format!("{error:#}"))),
        };
        if manifest.random_groups.is_empty() {
            return Ok(OperationResult::ok(""));
        }
        (manifest.random_groups, manifest.random_next_launch)
    } else {
        (BTreeSet::new(), BTreeMap::new())
    };
    let all = match scan_mod_library(&paths.backups_dir, &paths.mods_dir) {
        Ok(items) => items,
        Err(e) => return Ok(OperationResult::err(format!("{e:#}"))),
    };
    if let InstallScope::Selected(names) = &request.scope {
        let available: HashSet<_> = all.iter().map(|i| &i.name).collect();
        if names.iter().any(|n| !available.contains(n)) {
            return Ok(OperationResult::err("选中的模组已变化，请刷新后重试。"));
        }
    }
    let targets = request.resolve(&all, &categories, exempt, &random_groups, &random_next_launch);
    if random && targets.is_empty() {
        return Ok(OperationResult::ok(""));
    }
    if request.pending().is_some() {
        return Err(request);
    }
    let mut installed: HashMap<_, Vec<_>> = HashMap::new();
    for item in all.iter().filter(|i| i.installed) {
        if let Some(key) = exclusive_group(&item.name, &categories, exempt) {
            installed.entry(key).or_default().push(item);
        }
    }
    let mut added = 0;
    let mut replaced = 0;
    let mut unchanged = 0;
    let mut failures = Vec::new();
    let running = RunningGame::detect(&config.game);
    if random && let Some(process) = running {
        let message = format!("游戏进程「{process}」正在运行，已取消随机切换。");
        return Ok(OperationResult::blocked(message, process));
    }
    let mut blocked = false;
    let mut failed_names = Vec::new();
    let mut consumed_pins = Vec::new();
    let skipped: usize = request
        .conflicts
        .iter()
        .map(|g| g.candidates.len() - 1)
        .sum();
    let total = targets.len();
    for (idx, item) in targets.into_iter().enumerate() {
        let group_pair = exclusive_group(&item.name, &categories, exempt);
        let group_key = group_pair.map(|(category, group)| format!("{category}-{group}"));
        let pinned_target = random
            && group_key
                .as_ref()
                .and_then(|key| random_next_launch.get(key))
                .is_some_and(|name| name == &item.name);
        let conflicts = group_pair
            .and_then(|k| installed.remove(&k))
            .unwrap_or_default()
            .into_iter()
            .filter(|old| old.name != item.name)
            .collect::<Vec<_>>();
        if random {
            if pinned_target {
                AppLogger::global().info(format!("启动时按固定指定选中「{}」。", item.name));
            } else {
                AppLogger::global().info(format!("启动时随机选中「{}」。", item.name));
            }
        }
        if item.installed && (random || conflicts.is_empty()) {
            unchanged += 1;
            if pinned_target && let Some(key) = group_key {
                consumed_pins.push((key, item.name.clone()));
            }
            continue;
        }
        if !conflicts.is_empty()
            && let Some(process) = &running
        {
            blocked = true;
            failed_names.push(item.name.clone());
            failures.push(format!(
                "{}：游戏进程「{process}」正在运行，已跳过同组替换。",
                item.name
            ));
            continue;
        }
        let msg = format!("正在安装 {}（{}／{total}）……", item.name, idx + 1);
        let result = repository::install_group(&paths, item, &conflicts, |pct| {
            report(&msg, ((idx * 100 + pct as usize) / total) as u8)
        });
        if !result.success {
            failed_names.push(item.name.clone());
            failures.push(result.message);
        } else {
            if conflicts.is_empty() {
                added += 1;
            } else {
                replaced += 1;
            }
            if pinned_target && let Some(key) = group_key {
                consumed_pins.push((key, item.name.clone()));
            }
        }
    }
    if random {
        // 同步清理已失效或已移出当前分组的过期指定，仅作用于已开启随机且本轮执行过的分组。
        let active_groups: HashSet<String> = all
            .iter()
            .filter(|item| !item.invalid)
            .filter_map(|item| {
                exclusive_group(&item.name, &categories, exempt)
                    .map(|(category, group)| format!("{category}-{group}\0{}", item.name))
            })
            .collect();
        for (group_key, mod_name) in &random_next_launch {
            if random_groups.contains(group_key)
                && !active_groups.contains(&format!("{group_key}\0{mod_name}"))
            {
                consumed_pins.push((group_key.clone(), mod_name.clone()));
            }
        }
        if !consumed_pins.is_empty() {
            match load_manifest(&paths.backups_dir) {
                Ok(mut manifest) => {
                    let mut changed = false;
                    for (group_key, expected_name) in &consumed_pins {
                        if manifest
                            .random_next_launch
                            .get(group_key)
                            .is_some_and(|name| name == expected_name)
                        {
                            manifest.random_next_launch.remove(group_key);
                            changed = true;
                        }
                    }
                    if changed {
                        let saved = save_manifest(&paths.backups_dir, &manifest);
                        if !saved.success {
                            AppLogger::global().warning(format!(
                                "清除下次启用标记失败：{}",
                                saved.message
                            ));
                        }
                    }
                },
                Err(error) => {
                    AppLogger::global().warning(format!(
                        "读取状态清单以清除下次启用标记失败：{error:#}"
                    ));
                },
            }
        }
    }
    let summary = format!(
        "新增 {added}，替换 {replaced}，已安装 {unchanged}，未选用 {skipped}，失败 {}",
        failures.len()
    );
    Ok(if failures.is_empty() {
        OperationResult::ok(summary)
    } else if random {
        let details = failed_names
            .iter()
            .zip(failures)
            .map(|(name, error)| format!("「{name}」：{error}"))
            .collect::<Vec<_>>()
            .join("\n");
        OperationResult {
            failed_names,
            ..OperationResult::err(details)
        }
    } else {
        let message = format!("{summary}\n{}", failures.join("\n"));
        AppLogger::global().warning(message.clone());
        OperationResult {
            failed_names,
            blocking_game: running.filter(|_| blocked),
            ..OperationResult::err(message)
        }
    })
}

pub fn prepare_mods_for_launch(config: &AppConfigData, mut report: impl FnMut(&str, u8)) -> OperationResult {
    let _write = crate::LIBRARY_WRITE.lock();
    let request = BatchInstall {
        scope:     InstallScope::RandomOnLaunch,
        conflicts: Vec::new(),
    };
    let mut random = execute_install(config, request, &mut report)
        .unwrap_or_else(|_| OperationResult::err("存在未解决的模组冲突。"));
    if random.blocking_game.is_some() {
        return random;
    }
    if !random.success {
        random.message = format!("随机切换失败，{}", random.message);
    }
    if !config.verify_mods_on_launch {
        return random;
    }
    let mut verification = verify_installed_mods(config, report);
    if verification.blocking_game.is_some() {
        return verification;
    }
    if verification.success {
        return if random.message.is_empty() {
            verification
        } else {
            random
        };
    }
    verification.message = format!("模组校验或同步失败，{}", verification.message);
    if !random.success {
        verification.message = format!("{}\n{}", random.message, verification.message);
        verification.failed_names.extend(random.failed_names);
    }
    verification
}

fn verify_installed_mods(config: &AppConfigData, mut report: impl FnMut(&str, u8)) -> OperationResult {
    let paths = RepoPaths::from_config(config);
    let logger = AppLogger::global();
    logger.info("正在校验已安装模组。");
    report("正在校验已安装模组……", 0);
    let scan = try_operation!(scan_library(&paths.backups_dir, &paths.mods_dir, true));
    let mut failures = scan.warnings;
    let mut failed_names = Vec::new();
    let repairs: Vec<_> = scan
        .items
        .iter()
        .filter(|item| item.installation == Some(Installation::NeedsRepair))
        .collect();
    let total = repairs.len();
    for (index, item) in repairs.into_iter().enumerate() {
        if let Some(process) = RunningGame::detect(&config.game) {
            return OperationResult::blocked(format!("游戏进程「{process}」正在运行，已取消同步模组。"), process);
        }
        let message = format!("正在同步「{}」（{}／{total}）……", item.name, index + 1);
        logger.info(&message);
        let install = repository::install(&paths, item, |pct| {
            report(&message, ((index * 100 + pct as usize) / total) as u8)
        });
        if !install.success {
            failures.push(format!("「{}」：{}", item.name, install.message));
            failed_names.push(item.name.clone());
        }
    }
    let synced = total - failed_names.len();
    let summary = format!("已校验 {} 个模组，已同步 {synced} 个模组。", scan.items.len());
    logger.info(&summary);
    report(&summary, 100);
    if failures.is_empty() {
        OperationResult::ok(if synced > 0 { summary } else { String::new() })
    } else {
        OperationResult {
            failed_names,
            ..OperationResult::err(failures.join("\n"))
        }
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
    let running = RunningGame::detect(&config.game);
    let mut blocked = false;
    let mut failed_names = Vec::new();

    for (idx, name) in names.iter().enumerate() {
        let Some(item) = by_name.get(name) else {
            failed_names.push(name.clone());
            failures.push(format!("{name}：找不到模组"));
            continue;
        };
        if item.installed
            && let Some(process) = &running
        {
            blocked = true;
            failed_names.push(name.clone());
            failures.push(format!(
                "{name}：游戏进程「{process}」正在运行，已跳过已安装的模组。"
            ));
            continue;
        }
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
            failed_names.push(name.clone());
            failures.push(format!("{name}：{}", res.message));
        }
    }
    report("批量操作完成", 100);

    let summary = format!("已{label} {changed} 个模组");
    if failures.is_empty() {
        OperationResult::ok(summary)
    } else {
        let message = format!("{summary}\n{}", failures.join("\n"));
        AppLogger::global().warning(message.clone());
        OperationResult {
            failed_names,
            blocking_game: running.filter(|_| blocked),
            ..OperationResult::err(message)
        }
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
#[path = "tests/operations.rs"]
mod tests;
