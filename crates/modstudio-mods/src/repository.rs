//! 模组原子仓库操作：安装／卸载／删除／重命名／整合包子模组／三件套联动改名／导入导出与回滚保障。

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use modstudio_core::config::AppConfigData;
use modstudio_core::logger::AppLogger;
use uuid::Uuid;

use crate::archive::{
    create_zip_archive, extract_archive, find_7zip_executable, is_supported_archive,
};
use crate::logic::bundle_children;
use crate::manifest::{load_manifest, record_action, remove_entry, rename_entry, save_manifest};
use crate::scanner::read_directory_entries;
use crate::{ModFileEntry, ModInfo, OperationResult};
use anyhow::{Context, Result as AnyResult, bail};

const IGNORED_COPY_EXTENSIONS: &[&str] = &["zip", "txt", "png", "jpg", "md", "json"];
const PACKAGE_EXTENSIONS: [&str; 3] = ["pak", "ucas", "utoc"];
const PACKAGED_MOD_FILES: [&str; 3] = ["Mod_P.pak", "Mod_P.ucas", "Mod_P.utoc"];

/// 仓库操作目录上下文（从 `AppConfigData` 派生，便于单测独立注入隔离目录）。
#[derive(Debug, Clone)]
pub struct RepoPaths {
    pub backups_dir: PathBuf,
    pub mods_dir: PathBuf,
}

impl RepoPaths {
    pub fn from_config(config: &AppConfigData) -> Self {
        Self {
            backups_dir: PathBuf::from(&config.backups_directory),
            mods_dir: PathBuf::from(&config.mods_directory),
        }
    }
}

fn finalize(operation: &str, result: OperationResult) -> OperationResult {
    if result.success {
        if !result.message.is_empty() {
            AppLogger::global().info(result.message.clone());
        }
    } else if !result.cancelled {
        AppLogger::global().error(format!("{operation}失败：{}", result.message));
    }
    result
}

fn extension_of(name: &str) -> String {
    match name.rfind('.') {
        Some(idx) if idx > 0 => name[idx + 1..].to_ascii_lowercase(),
        _ => String::new(),
    }
}

fn stem_of(name: &str) -> &str {
    match name.rfind('.') {
        Some(idx) if idx > 0 => &name[..idx],
        _ => name,
    }
}

fn is_ignored_copy_ext(name: &str) -> bool {
    let ext = extension_of(name);
    IGNORED_COPY_EXTENSIONS.contains(&ext.as_str())
}

fn is_package_ext(ext: &str) -> bool {
    PACKAGE_EXTENSIONS.contains(&ext)
}

/// 清理目录名称中的非法 Windows 字符与尾部句点。
pub fn sanitize_directory_name(name: &str) -> String {
    let replaced: String = name
        .chars()
        .map(|ch| {
            if matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
                '_'
            } else {
                ch
            }
        })
        .collect();
    let trimmed = replaced.trim().trim_end_matches('.');
    if trimmed.is_empty() {
        "Imported Mod".to_string()
    } else {
        trimmed.to_string()
    }
}

fn sanitize_file_name(name: &str) -> String {
    let replaced: String = name
        .chars()
        .map(|ch| {
            if matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
                '_'
            } else {
                ch
            }
        })
        .collect();
    replaced.trim_end_matches('.').to_string()
}

fn unique_directory_name(backups_dir: &Path, preferred: &str) -> String {
    let mut candidate = preferred.to_string();
    let mut copy_num = 2u32;
    while backups_dir.join(&candidate).exists() {
        candidate = format!("{preferred} ({copy_num})");
        copy_num += 1;
    }
    candidate
}

fn ensure_writable_dir(dir: &Path, display_name: &str) -> OperationResult {
    if let Err(error) = fs::create_dir_all(dir) {
        return OperationResult::err(format!(
            "无法创建{display_name}：{}：{error}",
            dir.display()
        ));
    }
    let probe = dir.join(format!(".nte-write-test-{}", Uuid::new_v4()));
    if let Err(error) = fs::create_dir(&probe) {
        return OperationResult::err(format!(
            "无法写入{display_name}：{}（{error}）。请检查目录权限或在设置中更换路径。",
            dir.display()
        ));
    }
    let _ = fs::remove_dir_all(&probe);
    OperationResult::ok("")
}

/// 检查备份目录可写并确保游戏 Paks 下的 `~mods` 安装目录就绪。
pub fn initialize(paths: &RepoPaths) -> OperationResult {
    try_operation!(load_manifest(&paths.backups_dir));
    let backup_ok = ensure_writable_dir(&paths.backups_dir, "模组备份目录");
    if !backup_ok.success {
        return backup_ok;
    }
    let Some(paks_dir) = paths.mods_dir.parent() else {
        return OperationResult::err(format!("模组安装路径无效：{}", paths.mods_dir.display()));
    };
    if !paks_dir.exists() {
        return OperationResult::err(format!("找不到游戏 Paks 目录：{}", paks_dir.display()));
    }
    if !paths.mods_dir.exists()
        && let Err(error) = fs::create_dir_all(&paths.mods_dir)
    {
        return OperationResult::err(format!(
            "无法创建模组安装目录：{}：{error}",
            paths.mods_dir.display()
        ));
    }
    OperationResult::ok("")
}

/// 带瞬时占用重试的目录移动（应对 Windows 索引器／杀软短时锁）。
fn move_directory_with_retry(source: &Path, target: &Path) -> OperationResult {
    let mut last_err = None;
    for attempt in 0..3 {
        match fs::rename(source, target) {
            Ok(()) => return OperationResult::ok(""),
            Err(error) => {
                let kind = error.kind();
                last_err = Some(error);
                if matches!(
                    kind,
                    std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::ResourceBusy
                ) && attempt < 2
                {
                    std::thread::sleep(Duration::from_millis(200));
                    continue;
                }
                break;
            }
        }
    }
    let msg = last_err
        .map(|e| e.to_string())
        .unwrap_or_else(|| "未知错误".to_string());
    OperationResult::err(format!("移动文件夹失败：{msg}"))
}

/// 兼容 Windows 大小写不敏感的两步安全改名（失败自动原地回滚）。
fn move_directory_case_safe(source: &Path, target: &Path) -> OperationResult {
    if source == target {
        return OperationResult::ok("");
    }
    let same_ci = source
        .to_string_lossy()
        .eq_ignore_ascii_case(&target.to_string_lossy());
    if !same_ci {
        return move_directory_with_retry(source, target);
    }

    let Some(parent) = source.parent() else {
        return OperationResult::err("无法解析目录父路径。");
    };
    let tmp = parent.join(format!(".case-rename-{}", Uuid::new_v4()));
    let first = move_directory_with_retry(source, &tmp);
    if !first.success {
        return first;
    }
    let second = move_directory_with_retry(&tmp, target);
    if second.success {
        return OperationResult::ok("");
    }
    let rollback = move_directory_with_retry(&tmp, source);
    if rollback.success {
        OperationResult::err(format!("{}，已回滚目录名称", second.message))
    } else {
        OperationResult::err(format!(
            "{}，回滚失败：{}",
            second.message, rollback.message
        ))
    }
}

fn remove_dir_with_retry(path: &Path) -> OperationResult {
    if !path.is_dir() {
        return OperationResult::err(format!("目标不是可删除的模组目录：{}", path.display()));
    }
    let mut last_err = None;
    for attempt in 0..3 {
        match fs::remove_dir_all(path) {
            Ok(()) => return OperationResult::ok(""),
            Err(error) => {
                last_err = Some(error);
                if attempt < 2 {
                    std::thread::sleep(Duration::from_millis(180));
                }
            }
        }
    }
    OperationResult::err(format!(
        "无法删除目录 {}：{}（请确认游戏未运行且文件未被占用）",
        path.display(),
        last_err
            .map(|e| e.to_string())
            .unwrap_or_else(|| "未知错误".to_string())
    ))
}

fn copy_dir_raw(source: &Path, target: &Path) -> OperationResult {
    if !source.is_dir() {
        return OperationResult::err(format!("源文件夹不存在：{}", source.display()));
    }
    if let Err(error) = fs::create_dir_all(target) {
        return OperationResult::err(format!("无法创建目录：{}：{error}", target.display()));
    }
    let entries = match fs::read_dir(source) {
        Ok(rd) => rd,
        Err(error) => {
            return OperationResult::err(format!("无法读取目录：{}：{error}", source.display()));
        }
    };
    for entry in entries {
        let entry = try_operation!(entry);
        let src_path = entry.path();
        let dst_path = target.join(entry.file_name());
        if src_path.is_dir() {
            let res = copy_dir_raw(&src_path, &dst_path);
            if !res.success {
                return res;
            }
        } else if let Err(error) = fs::copy(&src_path, &dst_path) {
            return OperationResult::err(format!("无法复制文件：{}：{error}", src_path.display()));
        }
    }
    OperationResult::ok("")
}

fn merge_directory(source: &Path, target: &Path) -> OperationResult {
    if !source.is_dir() {
        return OperationResult::err(format!("解压后的模组文件夹不存在：{}", source.display()));
    }
    if let Err(error) = fs::create_dir_all(target) {
        return OperationResult::err(format!(
            "无法创建模组源文件夹：{}：{error}",
            target.display()
        ));
    }
    let entries = match fs::read_dir(source) {
        Ok(rd) => rd,
        Err(error) => {
            return OperationResult::err(format!("无法读取目录：{}：{error}", source.display()));
        }
    };
    for entry in entries {
        let entry = try_operation!(entry);
        let src_path = entry.path();
        let dst_path = target.join(entry.file_name());
        if src_path.is_dir() {
            if dst_path.exists() && !dst_path.is_dir() {
                return OperationResult::err(format!(
                    "无法创建目录：目标已是文件 {}",
                    dst_path.display()
                ));
            }
            let res = merge_directory(&src_path, &dst_path);
            if !res.success {
                return res;
            }
        } else {
            if dst_path.is_dir() {
                return OperationResult::err(format!("无法覆盖目录：{}", dst_path.display()));
            }
            if dst_path.exists()
                && let Err(error) = fs::remove_file(&dst_path)
            {
                return OperationResult::err(format!("无法替换 {}：{error}", dst_path.display()));
            }
            if let Err(error) = fs::copy(&src_path, &dst_path) {
                return OperationResult::err(format!(
                    "无法复制文件：{}：{error}",
                    src_path.display()
                ));
            }
        }
    }
    OperationResult::ok("")
}

#[derive(Default)]
pub(crate) struct InstallPlan {
    dirs: Vec<PathBuf>,
    pub packages: Vec<PathBuf>,
    files: Vec<PathBuf>,
}

impl InstallPlan {
    pub fn from_entries(entries: &[ModFileEntry], disabled: &[String]) -> AnyResult<Self> {
        let mut plan = Self::default();
        let children = bundle_children(entries, disabled);
        for entry in entries {
            if !children
                .iter()
                .any(|child| !child.enabled && child.name == entry.name)
            {
                plan.collect(entry, Path::new(""));
            }
        }
        let mut groups = std::collections::HashMap::new();
        for file in &plan.packages {
            let ext = file
                .extension()
                .unwrap()
                .to_string_lossy()
                .to_ascii_lowercase();
            let group = file.with_extension("").to_string_lossy().to_lowercase();
            groups.entry(group).or_insert_with(HashSet::new).insert(ext);
        }
        for (stem, present) in groups {
            if present.len() != PACKAGE_EXTENSIONS.len() {
                bail!("三件套不完整：{stem}，需要同名的 .pak、.ucas 和 .utoc 文件。");
            }
        }
        Ok(plan)
    }

    fn collect(&mut self, entry: &ModFileEntry, parent: &Path) {
        let path = parent.join(&entry.name);
        if entry.directory {
            for child in &entry.children {
                self.collect(child, &path);
            }
            self.dirs.push(path);
        } else if is_package_ext(&extension_of(&entry.name)) {
            self.packages.push(path);
        } else if !is_ignored_copy_ext(&entry.name) {
            self.files.push(path);
        }
    }

    fn stage(&self, source: &Path, target: &Path, mut progress: impl FnMut(u8)) -> AnyResult<bool> {
        fs::create_dir(target)?;
        for dir in &self.dirs {
            fs::create_dir_all(target.join(dir))?;
        }
        let total = (self.packages.len() + self.files.len()).max(1);
        let mut last = 0;
        progress(0);
        let mut report = |done: usize| {
            let pct = (done * 99 / total) as u8;
            if pct > last {
                progress(pct);
                last = pct;
            }
        };
        let mut copied = false;
        for (idx, path) in self.packages.iter().enumerate() {
            if let Err(error) = fs::hard_link(source.join(path), target.join(path)) {
                if !matches!(
                    error.kind(),
                    std::io::ErrorKind::CrossesDevices
                        | std::io::ErrorKind::Unsupported
                        | std::io::ErrorKind::TooManyLinks
                ) && !matches!(error.raw_os_error(), Some(1 | 17 | 50 | 1142))
                {
                    return Err(error)
                        .with_context(|| format!("无法创建硬链接：{}", path.display()));
                }
                // 先解除本轮已创建的链接，避免复制时写回源文件。
                for linked in &self.packages[..idx] {
                    fs::remove_file(target.join(linked))?;
                }
                AppLogger::global().info(format!(
                    "{} 无法使用硬链接，改为复制安装：{error}",
                    source.display()
                ));
                copied = true;
                break;
            }
            report(idx + 1);
        }
        let skip = if copied { 0 } else { self.packages.len() };
        for (idx, path) in self
            .packages
            .iter()
            .chain(&self.files)
            .enumerate()
            .skip(skip)
        {
            fs::copy(source.join(path), target.join(path))
                .with_context(|| format!("无法复制文件：{}", path.display()))?;
            report(idx + 1);
        }
        Ok(copied)
    }
}

fn deploy(
    paths: &RepoPaths,
    item: &ModInfo,
    mut manifest: crate::manifest::Manifest,
    record_install: bool,
    conflicts: &[&ModInfo],
    mut progress: impl FnMut(u8),
) -> AnyResult<String> {
    let source = Path::new(&item.source_path);
    let target = paths.mods_dir.join(&item.name);
    let actual_source = fs::canonicalize(source)?;
    let actual_target = fs::canonicalize(&paths.mods_dir)?.join(&item.name);
    if actual_target.starts_with(&actual_source) || actual_source.starts_with(&actual_target) {
        bail!("模组源目录和安装目录不能重叠。");
    }
    let entry = manifest.mods.entry(item.name.clone()).or_default();
    let (files, _) = read_directory_entries(source).context("无法读取模组源目录")?;
    let plan = InstallPlan::from_entries(&files, &entry.disabled_sub_mods)?;
    let stage = tempfile::Builder::new()
        .prefix(".install-")
        .tempdir_in(&paths.mods_dir)
        .context("无法创建临时安装目录，请检查游戏目录写入权限")?;
    let next = stage.path().join("new");

    let copied = plan.stage(source, &next, &mut progress)?;
    entry.copied_packages = copied;
    if record_install {
        entry.record("installed");
    }
    use std::os::windows::fs::MetadataExt;
    let mut previous = Vec::new();
    for old in conflicts.iter().copied().chain(std::iter::once(item)) {
        let dir = paths.mods_dir.join(&old.name);
        if !dir.try_exists()? {
            continue;
        }
        let metadata = fs::symlink_metadata(&dir)?;
        if !old.installed
            || !metadata.is_dir()
            || metadata.file_attributes() & 0x400 != 0
            || same_file::is_same_file(&old.source_path, &dir)?
        {
            bail!("安装位置已被占用：{}", dir.display());
        }
        if old.name != item.name {
            manifest
                .mods
                .entry(old.name.clone())
                .or_default()
                .record("uninstalled");
        }
        previous.push(dir);
    }
    let mut moved = Vec::new();
    let mut published = false;
    let result = (|| -> AnyResult<()> {
        for dir in previous {
            let backup = stage.path().join(format!("old-{}", moved.len()));
            let result = move_directory_with_retry(&dir, &backup);
            if !result.success {
                bail!("{}", result.message);
            }
            moved.push((dir, backup));
        }
        let result = move_directory_with_retry(&next, &target);
        if !result.success {
            bail!("{}", result.message);
        }
        published = true;
        let saved = save_manifest(&paths.backups_dir, &manifest);
        if !saved.success {
            bail!("{}", saved.message);
        }
        Ok(())
    })();
    if let Err(error) = result {
        let mut failed = published && !move_directory_with_retry(&target, &next).success;
        for (dir, backup) in moved.into_iter().rev() {
            failed |= !move_directory_with_retry(&backup, &dir).success;
        }
        if failed {
            bail!("{error:#}，回滚失败，文件保留在 {}", stage.keep().display());
        }
        return Err(error);
    }
    if let Err(error) = stage.close() {
        AppLogger::global().warning(format!("旧安装文件清理失败：{error}"));
    }
    progress(100);
    let method = if copied {
        "（无法使用硬链接，已复制安装）"
    } else {
        ""
    };
    Ok(format!("已安装 {}{method}", item.name))
}

pub fn install(paths: &RepoPaths, item: &ModInfo, on_progress: impl FnMut(u8)) -> OperationResult {
    install_group(paths, item, &[], on_progress)
}

pub(crate) fn install_group(
    paths: &RepoPaths,
    item: &ModInfo,
    conflicts: &[&ModInfo],
    on_progress: impl FnMut(u8),
) -> OperationResult {
    let _write = crate::LIBRARY_WRITE.lock();
    let init = initialize(paths);
    if !init.success {
        return init;
    }
    if !item.installed && paths.mods_dir.join(&item.name).is_dir() {
        return OperationResult::ok("模组已经安装。");
    }
    let res = match deploy(
        paths,
        item,
        try_operation!(load_manifest(&paths.backups_dir)),
        true,
        conflicts,
        on_progress,
    ) {
        Ok(message) => OperationResult::ok(message),
        Err(error) => OperationResult::err(format!("{error:#}")),
    };
    finalize("安装模组", res)
}

/// 卸载单个模组（安全删除 `~mods/<name>` 并记录状态清单）。
pub fn uninstall(paths: &RepoPaths, mod_info: &ModInfo) -> OperationResult {
    let _write = crate::LIBRARY_WRITE.lock();
    try_operation!(load_manifest(&paths.backups_dir));
    let res = (|| {
        let install_path = paths.mods_dir.join(&mod_info.name);
        if !install_path.exists() {
            return OperationResult::ok("模组未安装。");
        }
        if same_file::is_same_file(&mod_info.source_path, &install_path).unwrap_or(true) {
            return OperationResult::err("无法确认安装目录与模组源目录独立，已取消卸载。");
        }
        let deleted = remove_dir_with_retry(&install_path);
        if !deleted.success {
            return deleted;
        }
        let rec = record_action(&paths.backups_dir, &mod_info.name, "uninstalled");
        if !rec.success {
            return OperationResult::err(format!(
                "已安装的模组文件已删除，但状态记录失败：{}",
                rec.message
            ));
        }
        OperationResult::ok(format!("已卸载 {}", mod_info.name))
    })();
    finalize("卸载模组", res)
}

/// 永久删除模组（已安装时先卸载，再删备份目录并移除清单条目）。
pub fn remove_mod(paths: &RepoPaths, mod_info: &ModInfo) -> OperationResult {
    let _write = crate::LIBRARY_WRITE.lock();
    try_operation!(load_manifest(&paths.backups_dir));
    let res = (|| {
        let install_path = paths.mods_dir.join(&mod_info.name);
        if install_path.exists() {
            let deleted_inst = remove_dir_with_retry(&install_path);
            if !deleted_inst.success {
                return deleted_inst;
            }
        }
        let source = Path::new(&mod_info.source_path);
        if source.is_dir() {
            let deleted_src = remove_dir_with_retry(source);
            if !deleted_src.success {
                return OperationResult::err(format!(
                    "无法删除模组备份文件夹 {}：{}",
                    mod_info.name, deleted_src.message
                ));
            }
        }
        let removed_entry = remove_entry(&paths.backups_dir, &mod_info.name);
        if !removed_entry.success {
            return OperationResult::err(format!(
                "模组文件已删除，但无法更新状态清单：{}",
                removed_entry.message
            ));
        }
        OperationResult::ok(format!("已删除 {}", mod_info.name))
    })();
    finalize("删除模组", res)
}

/// 设置或取消模组失效标记。
pub fn set_invalid(paths: &RepoPaths, mod_info: &ModInfo, invalid: bool) -> OperationResult {
    let _write = crate::LIBRARY_WRITE.lock();
    let res = (|| {
        let mut manifest = try_operation!(load_manifest(&paths.backups_dir));
        let entry = manifest.mods.entry(mod_info.name.clone()).or_default();
        entry.invalid = invalid;
        manifest.version = 1;
        let saved = save_manifest(&paths.backups_dir, &manifest);
        if !saved.success {
            return saved;
        }
        OperationResult::ok(if invalid {
            format!("已将 {} 标记为失效", mod_info.name)
        } else {
            format!("已取消 {} 的失效标记", mod_info.name)
        })
    })();
    finalize("设置失效标记", res)
}

/// 重命名模组（同步更新备份目录、已安装目录与状态清单，任一步失败自动完整回滚）。
pub fn rename_mod(paths: &RepoPaths, mod_info: &ModInfo, new_name: &str) -> OperationResult {
    let _write = crate::LIBRARY_WRITE.lock();
    let res = (|| {
        let trimmed = new_name.trim();
        if trimmed.is_empty() {
            return OperationResult::err("模组名称不能为空。");
        }
        let sanitized = sanitize_directory_name(trimmed);
        if sanitized != trimmed || trimmed == "." || trimmed == ".." {
            return OperationResult::err("模组名称包含无效字符，无法重命名。");
        }
        if sanitized == mod_info.name {
            return OperationResult::ok("模组名称未变更。");
        }
        let old_source = Path::new(&mod_info.source_path);
        if !old_source.is_dir() {
            return OperationResult::err(format!("模组源文件夹不存在：{}", mod_info.name));
        }

        let new_source = paths.backups_dir.join(&sanitized);
        let case_only = old_source
            .to_string_lossy()
            .eq_ignore_ascii_case(&new_source.to_string_lossy());
        if new_source.exists() && !case_only {
            return OperationResult::err(format!("已存在同名模组文件夹：{sanitized}"));
        }
        if !case_only
            && try_operation!(load_manifest(&paths.backups_dir))
                .mods
                .contains_key(&sanitized)
        {
            return OperationResult::err(format!("状态清单中已存在同名模组：{sanitized}"));
        }

        let old_install = paths.mods_dir.join(&mod_info.name);
        let new_install = paths.mods_dir.join(&sanitized);
        let install_case_only = old_install
            .to_string_lossy()
            .eq_ignore_ascii_case(&new_install.to_string_lossy());
        let should_move_install = mod_info.installed && old_install.is_dir();
        if should_move_install && new_install.exists() && !install_case_only {
            return OperationResult::err(format!("安装目录中已存在同名项目：{sanitized}"));
        }

        let moved_src = move_directory_case_safe(old_source, &new_source);
        if !moved_src.success {
            return OperationResult::err(format!("重命名模组失败：{}", moved_src.message));
        }

        if should_move_install {
            let moved_inst = move_directory_case_safe(&old_install, &new_install);
            if !moved_inst.success {
                let _ = move_directory_case_safe(&new_source, old_source);
                return OperationResult::err(format!(
                    "重命名模组失败：无法更新已安装文件：{}",
                    moved_inst.message
                ));
            }
        }

        let manifest_res = rename_entry(&paths.backups_dir, &mod_info.name, &sanitized);
        if !manifest_res.success {
            if should_move_install {
                let _ = move_directory_case_safe(&new_install, &old_install);
            }
            let _ = move_directory_case_safe(&new_source, old_source);
            return OperationResult::err(format!("重命名模组失败：{}", manifest_res.message));
        }

        OperationResult::ok(format!("已将 {} 重命名为 {sanitized}", mod_info.name))
    })();
    finalize("重命名模组", res)
}

/// 切换整合包第一层子模组启用状态（已安装时带旧文件备份与清单写入失败回滚）。
pub fn set_sub_mod_enabled(
    paths: &RepoPaths,
    mod_info: &ModInfo,
    child_name: &str,
    enabled: bool,
) -> OperationResult {
    let _write = crate::LIBRARY_WRITE.lock();
    let res = (|| {
        let valid_child = mod_info
            .sub_mods
            .as_ref()
            .is_some_and(|subs| subs.iter().any(|c| c.name == child_name));
        if !valid_child {
            return OperationResult::err("找不到第一层子模组。");
        }

        let mut manifest = try_operation!(load_manifest(&paths.backups_dir));
        let entry = manifest.mods.entry(mod_info.name.clone()).or_default();
        let mut disabled: HashSet<String> = entry.disabled_sub_mods.iter().cloned().collect();
        if enabled {
            disabled.remove(child_name);
        } else {
            disabled.insert(child_name.to_string());
        }
        let mut disabled_vec: Vec<String> = disabled.into_iter().collect();
        disabled_vec.sort();
        entry.disabled_sub_mods = disabled_vec;

        if mod_info.installed {
            if let Err(error) = deploy(paths, mod_info, manifest, false, &[], |_| {}) {
                return OperationResult::err(format!("{error:#}"));
            }
        } else {
            let saved = save_manifest(&paths.backups_dir, &manifest);
            if !saved.success {
                return saved;
            }
        }

        OperationResult::ok(format!(
            "已{}子模组：{child_name}{}",
            if enabled { "启用" } else { "停用" },
            if mod_info.installed {
                ""
            } else {
                "，安装整合包后生效"
            }
        ))
    })();
    finalize("切换子模组", res)
}

/// 重命名整合包第一层子模组（含大小写敏感处理与源／安装／清单三方回滚）。
pub fn rename_sub_mod(
    paths: &RepoPaths,
    mod_info: &ModInfo,
    child_name: &str,
    new_name: &str,
) -> OperationResult {
    let _write = crate::LIBRARY_WRITE.lock();
    let res = (|| {
        let valid_child = mod_info
            .sub_mods
            .as_ref()
            .is_some_and(|subs| subs.iter().any(|c| c.name == child_name));
        if !valid_child {
            return OperationResult::err("找不到第一层子模组。");
        }
        let trimmed = new_name.trim();
        if trimmed.is_empty() {
            return OperationResult::err("子模组名称不能为空。");
        }
        let sanitized = sanitize_directory_name(trimmed);
        if sanitized != trimmed || trimmed == "." || trimmed == ".." {
            return OperationResult::err("子模组名称包含无效字符，无法重命名。");
        }
        if sanitized == child_name {
            return OperationResult::ok("子模组名称未变更。");
        }

        let old_src = Path::new(&mod_info.source_path).join(child_name);
        let new_src = Path::new(&mod_info.source_path).join(&sanitized);
        if !old_src.is_dir() {
            return OperationResult::err(format!("子模组源文件夹不存在：{child_name}"));
        }
        let src_case_only = old_src
            .to_string_lossy()
            .eq_ignore_ascii_case(&new_src.to_string_lossy());
        if new_src.exists() && !src_case_only {
            return OperationResult::err(format!("模组源文件夹中已存在同名项目：{sanitized}"));
        }

        let old_inst = paths.mods_dir.join(&mod_info.name).join(child_name);
        let new_inst = paths.mods_dir.join(&mod_info.name).join(&sanitized);
        let inst_case_only = old_inst
            .to_string_lossy()
            .eq_ignore_ascii_case(&new_inst.to_string_lossy());
        let move_inst = mod_info.installed && old_inst.exists();
        if move_inst && !old_inst.is_dir() {
            return OperationResult::err("子模组安装位置被同名文件占用。");
        }
        if mod_info.installed && new_inst.exists() && !inst_case_only {
            return OperationResult::err(format!("安装目录中已存在同名项目：{sanitized}"));
        }

        let mut manifest = try_operation!(load_manifest(&paths.backups_dir));
        let moved_src = move_directory_case_safe(&old_src, &new_src);
        if !moved_src.success {
            return OperationResult::err(format!("重命名子模组失败：{}", moved_src.message));
        }

        let mut moved_inst = false;
        if move_inst {
            let inst_res = move_directory_case_safe(&old_inst, &new_inst);
            if !inst_res.success {
                let _ = move_directory_case_safe(&new_src, &old_src);
                return OperationResult::err(format!(
                    "重命名子模组失败：无法更新已安装文件：{}",
                    inst_res.message
                ));
            }
            moved_inst = true;
        }

        if let Some(meta) = manifest.mods.get_mut(&mod_info.name)
            && meta.disabled_sub_mods.iter().any(|n| n == child_name)
        {
            let mut updated: Vec<String> = meta
                .disabled_sub_mods
                .iter()
                .map(|n| {
                    if n == child_name {
                        sanitized.clone()
                    } else {
                        n.clone()
                    }
                })
                .collect();
            updated.sort();
            updated.dedup();
            meta.disabled_sub_mods = updated;
            let saved = save_manifest(&paths.backups_dir, &manifest);
            if !saved.success {
                if moved_inst {
                    let _ = move_directory_case_safe(&new_inst, &old_inst);
                }
                let _ = move_directory_case_safe(&new_src, &old_src);
                return OperationResult::err(format!("重命名子模组失败：{}", saved.message));
            }
        }

        OperationResult::ok(format!("已将子模组 {child_name} 重命名为 {sanitized}"))
    })();
    finalize("重命名子模组", res)
}

/// 按游戏规则校验文件主名，三件套联动改名，失败时回滚。
pub fn rename_mod_file(
    suffix: &str,
    paths: &RepoPaths,
    mod_info: &ModInfo,
    relative_file_path: &str,
    new_file_name: &str,
) -> OperationResult {
    let _write = crate::LIBRARY_WRITE.lock();
    try_operation!(load_manifest(&paths.backups_dir));
    let res = (|| {
        let clean_rel = relative_file_path.replace('\\', "/");
        if clean_rel.trim().is_empty()
            || clean_rel.as_bytes().get(1) == Some(&b':')
            || clean_rel.starts_with('/')
            || clean_rel.split('/').any(|seg| seg == "..")
        {
            return OperationResult::err("无法重命名无效的模组文件路径。");
        }

        let source_root = Path::new(&mod_info.source_path);
        let old_file_path = source_root.join(&clean_rel);
        if !old_file_path.is_file() {
            return OperationResult::err(format!("模组文件不存在：{relative_file_path}"));
        }

        let old_file_name = old_file_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("");
        let mut target_name = new_file_name.trim().to_string();
        if target_name.is_empty() {
            return OperationResult::err("文件名不能为空。");
        }
        if target_name.contains('/') || target_name.contains('\\') {
            return OperationResult::err("文件名不能包含路径。");
        }
        let sanitized = sanitize_file_name(&target_name);
        if sanitized != target_name || target_name == "." || target_name == ".." {
            return OperationResult::err("文件名包含无效字符，无法重命名。");
        }

        let old_ext = extension_of(old_file_name);
        let is_pkg = is_package_ext(&old_ext);
        let entered_ext = extension_of(&target_name);
        if entered_ext.is_empty() && !old_ext.is_empty() {
            let orig_suffix = old_file_name
                .rsplit_once('.')
                .map(|(_, s)| s)
                .unwrap_or(&old_ext);
            target_name = format!("{target_name}.{orig_suffix}");
        } else if is_pkg && !is_package_ext(&entered_ext) {
            return OperationResult::err("pak、ucas 和 utoc 文件只能保留这三种后缀。");
        }

        let target_stem = stem_of(&target_name).to_string();
        if is_pkg && !target_stem.ends_with(suffix) {
            return OperationResult::err(format!("文件主名必须以「{suffix}」结尾，已取消重命名。"));
        }
        if target_name == old_file_name {
            return OperationResult::ok("文件名未变更。");
        }

        let rel_dir = clean_rel.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
        let join_rel = |file_name: String| -> String {
            if rel_dir.is_empty() {
                file_name
            } else {
                format!("{rel_dir}/{file_name}")
            }
        };

        let mut rel_renames: Vec<(String, String)> = Vec::new();
        if is_pkg {
            let old_stem = stem_of(old_file_name);
            for ext in PACKAGE_EXTENSIONS {
                let from = join_rel(format!("{old_stem}.{ext}"));
                if !source_root.join(&from).is_file() {
                    return OperationResult::err(
                        "文件组不完整，必须同时存在同名的 .pak、.ucas 和 .utoc 文件。",
                    );
                }
                rel_renames.push((from, join_rel(format!("{target_stem}.{ext}"))));
            }
        } else {
            rel_renames.push((clean_rel.clone(), join_rel(target_name.clone())));
        }

        let mut ops: Vec<(PathBuf, PathBuf)> = Vec::new();
        let mut collect_ops = |root: &Path, desc: &str, allow_missing: bool| -> OperationResult {
            for (from, to) in &rel_renames {
                let old_p = root.join(from);
                let new_p = root.join(to);
                if !old_p.is_file() {
                    if allow_missing {
                        continue;
                    }
                    return OperationResult::err(format!("{desc}中缺少文件：{from}"));
                }
                let same_ci = old_p
                    .to_string_lossy()
                    .eq_ignore_ascii_case(&new_p.to_string_lossy());
                if new_p.exists() && !same_ci {
                    return OperationResult::err(format!("{desc}中已存在同名文件：{to}"));
                }
                ops.push((old_p, new_p));
            }
            OperationResult::ok("")
        };

        let src_check = collect_ops(source_root, "模组源文件夹", false);
        if !src_check.success {
            return src_check;
        }
        if mod_info.installed {
            let top_seg = clean_rel.split('/').next().unwrap_or("");
            let is_disabled_child = mod_info
                .sub_mods
                .as_ref()
                .is_some_and(|subs| subs.iter().any(|c| !c.enabled && c.name == top_seg));
            if !is_disabled_child {
                let inst_root = paths.mods_dir.join(&mod_info.name);
                let inst_check = collect_ops(&inst_root, "已安装模组文件夹", !is_pkg);
                if !inst_check.success {
                    return inst_check;
                }
            }
        }

        let mut completed: Vec<(PathBuf, PathBuf)> = Vec::new();
        for (old_p, new_p) in ops {
            if let Err(error) = fs::rename(&old_p, &new_p) {
                let mut all_rolled_back = true;
                for (done_old, done_new) in completed.into_iter().rev() {
                    if fs::rename(&done_new, &done_old).is_err() {
                        all_rolled_back = false;
                    }
                }
                return OperationResult::err(format!(
                    "重命名模组文件失败（{error}）。{}",
                    if all_rolled_back {
                        "已回滚已完成的文件操作。"
                    } else {
                        "部分文件无法回滚，请检查源文件夹和安装文件夹。"
                    }
                ));
            }
            completed.push((old_p, new_p));
        }

        let new_display = if is_pkg {
            format!("{target_stem}.{old_ext}")
        } else {
            target_name
        };
        OperationResult::ok(format!("已将 {old_file_name} 重命名为 {new_display}"))
    })();
    finalize("重命名模组文件", res)
}

struct StagingExtract {
    staging_path: PathBuf,
    extracted_root: PathBuf,
}

fn extract_to_staging(
    paths: &RepoPaths,
    archive_path: &Path,
    prefix: &str,
) -> Result<StagingExtract, OperationResult> {
    if !archive_path.is_file() {
        return Err(OperationResult::err(format!(
            "找不到压缩包：{}",
            archive_path.display()
        )));
    }
    if !is_supported_archive(archive_path) {
        return Err(OperationResult::err(format!(
            "只支持 .zip、.rar 和 .7z 压缩包：{}",
            archive_path.display()
        )));
    }
    let Some(seven_zip) = find_7zip_executable() else {
        return Err(OperationResult::err(
            "未找到 7-Zip。请安装 7-Zip，或设置环境变量 NTE_7ZIP_PATH 指向 7z.exe。",
        ));
    };

    let staging_path = paths
        .backups_dir
        .join(format!(".{prefix}-{}", Uuid::new_v4()));
    if let Err(error) = fs::create_dir_all(&staging_path) {
        return Err(OperationResult::err(format!(
            "无法创建临时解压目录：{}：{error}",
            staging_path.display()
        )));
    }

    if let Err(error) = extract_archive(&seven_zip, archive_path, &staging_path) {
        let _ = fs::remove_dir_all(&staging_path);
        return Err(OperationResult::err(format!("{error:#}")));
    }

    let entries = match fs::read_dir(&staging_path).and_then(|rd| {
        rd.map(|e| e.map(|e| e.path()))
            .collect::<std::io::Result<Vec<_>>>()
    }) {
        Ok(entries) => entries,
        Err(error) => {
            let _ = fs::remove_dir_all(&staging_path);
            return Err(OperationResult::err(format!("无法读取解压结果：{error}")));
        }
    };
    if entries.is_empty() {
        let _ = fs::remove_dir_all(&staging_path);
        return Err(OperationResult::err("压缩包中没有可导入的文件。"));
    }

    let extracted_root = if entries.len() == 1 && entries[0].is_dir() {
        entries[0].clone()
    } else {
        staging_path.clone()
    };

    Ok(StagingExtract {
        staging_path,
        extracted_root,
    })
}

#[derive(Debug)]
pub struct ImportedMod {
    pub name: String,
    pub path: PathBuf,
    pub warning: Option<String>,
}

fn publish_import(
    paths: &RepoPaths,
    staging: StagingExtract,
    preferred: &str,
) -> AnyResult<ImportedMod> {
    let _write = crate::LIBRARY_WRITE.lock();
    let result = (|| {
        let mut manifest = load_manifest(&paths.backups_dir)?;
        let name = unique_directory_name(&paths.backups_dir, &sanitize_directory_name(preferred));
        let path = paths.backups_dir.join(&name);
        let moved = move_directory_with_retry(&staging.extracted_root, &path);
        if !moved.success {
            bail!("{}", moved.message);
        }
        manifest
            .mods
            .entry(name.clone())
            .or_default()
            .record("imported");
        let saved = save_manifest(&paths.backups_dir, &manifest);
        if !saved.success {
            let rolled_back = move_directory_with_retry(&path, &staging.extracted_root);
            if !rolled_back.success {
                bail!("{}，回滚失败，文件保留在 {}", saved.message, path.display());
            }
            bail!("{}", saved.message);
        }
        Ok(ImportedMod {
            name,
            path,
            warning: None,
        })
    })();
    if staging.staging_path.exists() {
        let _ = fs::remove_dir_all(staging.staging_path);
    }
    result
}

fn cleanup_archive(imported: &mut ImportedMod, archive: &Path) {
    if let Err(e) = fs::remove_file(archive) {
        let msg = format!("未能删除压缩包 {}（{e}）", archive.display());
        AppLogger::global().warning(&msg);
        imported.warning = Some(msg);
    }
}

pub fn import_archive(
    paths: &RepoPaths,
    archive: &Path,
    preferred: Option<&str>,
    keep: bool,
) -> AnyResult<ImportedMod> {
    ensure_backup(paths)?;
    let staging =
        extract_to_staging(paths, archive, "import").map_err(|e| anyhow::anyhow!(e.message))?;
    let name = preferred
        .filter(|s| !s.trim().is_empty())
        .or_else(|| archive.file_stem()?.to_str())
        .unwrap_or("Imported Mod");
    let mut imported = publish_import(paths, staging, name)?;
    if !keep {
        cleanup_archive(&mut imported, archive);
    }
    Ok(imported)
}

fn ensure_backup(paths: &RepoPaths) -> AnyResult<()> {
    load_manifest(&paths.backups_dir)?;
    let writable = ensure_writable_dir(&paths.backups_dir, "模组备份目录");
    if !writable.success {
        bail!("{}", writable.message);
    }
    Ok(())
}

pub fn import_download(
    source: &AppConfigData,
    archive: &Path,
    preferred: &str,
    auto_install: bool,
    on_install: impl FnOnce(),
) -> AnyResult<(ImportedMod, Option<OperationResult>)> {
    loop {
        let config = source.reload()?;
        anyhow::ensure!(
            config.library_ready(),
            "所属游戏的模组路径或适配规则不完整。"
        );
        let paths = RepoPaths::from_config(&config);
        ensure_backup(&paths)?;
        let copy = tempfile::Builder::new()
            .prefix(".download-")
            .tempdir_in(&paths.backups_dir)?;
        let local = copy
            .path()
            .join(archive.file_name().context("缺少下载文件名")?);
        fs::copy(archive, &local).context("复制下载文件失败")?;
        let staging =
            extract_to_staging(&paths, &local, "import").map_err(|e| anyhow::anyhow!(e.message))?;
        let _write = crate::LIBRARY_WRITE.lock();
        let latest = source.reload();
        if !latest.as_ref().is_ok_and(|cfg| {
            cfg.library_ready() && Path::new(&cfg.backups_directory) == paths.backups_dir
        }) {
            let _ = fs::remove_dir_all(&staging.staging_path);
            latest?;
            continue;
        }
        let mut imported = publish_import(&paths, staging, preferred)?;
        cleanup_archive(&mut imported, archive);
        let config = latest?;
        let install = auto_install.then(|| {
            if let Some(name) = crate::operations::detect_running_game_process(&config.game) {
                return OperationResult::err(format!("游戏进程「{name}」仍在运行。"));
            }
            on_install();
            crate::operations::install_mod_exclusively(
                &RepoPaths::from_config(&config),
                &imported.name,
                &config.categories,
                &config.exclusive_install_exempt_groups,
                |_, _| {},
            )
        });
        return Ok((imported, install));
    }
}

/// 从本地文件夹导入模组。
pub fn import_folder(
    paths: &RepoPaths,
    folder_path: &Path,
    preferred_name: Option<&str>,
) -> OperationResult {
    let _write = crate::LIBRARY_WRITE.lock();
    let res = (|| {
        if !folder_path.is_dir() {
            return OperationResult::err(format!(
                "找不到待导入的文件夹：{}",
                folder_path.display()
            ));
        }
        let init = initialize(paths);
        if !init.success {
            return init;
        }
        let raw_name = preferred_name
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| {
                folder_path
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| "Imported Mod".to_string())
            });
        let mod_name =
            unique_directory_name(&paths.backups_dir, &sanitize_directory_name(&raw_name));
        let target_path = paths.backups_dir.join(&mod_name);

        let copied = copy_dir_raw(folder_path, &target_path);
        if !copied.success {
            let _ = fs::remove_dir_all(&target_path);
            return copied;
        }
        let rec = record_action(&paths.backups_dir, &mod_name, "imported");
        if !rec.success {
            return OperationResult::err(format!("模组已导入，但状态记录失败：{}", rec.message));
        }
        OperationResult::ok(format!("已导入 {mod_name}"))
    })();
    finalize("导入文件夹", res)
}

/// 从压缩包向现有模组增量合并文件（若已安装则同步重铺）。
fn switch_source(paths: &RepoPaths, mod_info: &ModInfo, next: &Path) -> OperationResult {
    let source = Path::new(&mod_info.source_path);
    let manifest = try_operation!(load_manifest(&paths.backups_dir));
    let disabled = manifest
        .mods
        .get(&mod_info.name)
        .map(|m| m.disabled_sub_mods.as_slice())
        .unwrap_or_default();
    let (entries, _) = try_operation!(read_directory_entries(next));
    try_operation!(InstallPlan::from_entries(&entries, disabled));
    let previous_path = paths
        .backups_dir
        .join(format!(".replace-old-{}", Uuid::new_v4()));
    let stash_old = move_directory_with_retry(source, &previous_path);
    if !stash_old.success {
        return OperationResult::err(format!("无法移走原模组源文件夹：{}", stash_old.message));
    }

    let moved_new = move_directory_with_retry(next, source);

    if !moved_new.success {
        let rb = move_directory_with_retry(&previous_path, source);
        if rb.success {
            return moved_new;
        }
        return OperationResult::err(format!(
            "替换失败且旧文件夹回滚失败，原内容保留在：{}",
            previous_path.display()
        ));
    }
    if mod_info.installed {
        let installed = install(paths, mod_info, |_| {});
        if !installed.success {
            let failed = paths
                .backups_dir
                .join(format!(".replace-failed-{}", Uuid::new_v4()));
            if !move_directory_with_retry(source, &failed).success
                || !move_directory_with_retry(&previous_path, source).success
            {
                return OperationResult::err(format!(
                    "{}，旧源文件保留在 {}",
                    installed.message,
                    previous_path.display()
                ));
            }
            let _ = fs::remove_dir_all(failed);
            return installed;
        }
    }
    let _ = fs::remove_dir_all(&previous_path);
    OperationResult::ok("")
}

fn update_source(
    paths: &RepoPaths,
    item: &ModInfo,
    edit: impl FnOnce(&Path) -> OperationResult,
) -> OperationResult {
    let stage = try_operation!(
        tempfile::Builder::new()
            .prefix(".update-")
            .tempdir_in(&paths.backups_dir)
    );
    let next = stage.path().join("new");
    let copy = copy_dir_raw(Path::new(&item.source_path), &next);
    if !copy.success {
        return copy;
    }
    let result = edit(&next);
    if !result.success {
        return result;
    }
    switch_source(paths, item, &next)
}

pub fn add_from_archive(
    paths: &RepoPaths,
    mod_info: &ModInfo,
    archive_path: &Path,
    keep_archive: bool,
) -> OperationResult {
    let res = (|| {
        let source = Path::new(&mod_info.source_path);
        if !source.is_dir() {
            return OperationResult::err(format!("模组源文件夹不存在：{}", mod_info.source_path));
        }
        let init = initialize(paths);
        if !init.success {
            return init;
        }
        let staging = match extract_to_staging(paths, archive_path, "add") {
            Ok(s) => s,
            Err(err) => return err,
        };
        let _write = crate::LIBRARY_WRITE.lock();
        let merged = update_source(paths, mod_info, |next| {
            merge_directory(&staging.extracted_root, next)
        });
        let _ = fs::remove_dir_all(&staging.staging_path);
        if !merged.success {
            return merged;
        }
        if !keep_archive {
            let _ = fs::remove_file(archive_path);
        }
        OperationResult::ok(format!("已向 {} 添加文件", mod_info.name))
    })();
    finalize("向模组添加文件", res)
}

/// 从压缩包整体替换现有模组源文件（旧目录移走备份、失败原地回滚、已安装同步重铺）。
pub fn replace_from_archive(
    paths: &RepoPaths,
    mod_info: &ModInfo,
    archive_path: &Path,
    keep_archive: bool,
) -> OperationResult {
    let res = (|| {
        let source = Path::new(&mod_info.source_path);
        if !source.is_dir() {
            return OperationResult::err(format!("模组源文件夹不存在：{}", mod_info.source_path));
        }
        let init = initialize(paths);
        if !init.success {
            return init;
        }
        let staging = match extract_to_staging(paths, archive_path, "replace") {
            Ok(s) => s,
            Err(err) => return err,
        };
        let _write = crate::LIBRARY_WRITE.lock();

        let result = switch_source(paths, mod_info, &staging.extracted_root);
        let _ = fs::remove_dir_all(&staging.staging_path);
        if !result.success {
            return result;
        }
        if !keep_archive {
            let _ = fs::remove_file(archive_path);
        }
        OperationResult::ok(format!("已更新 {} 的源文件", mod_info.name))
    })();
    finalize("更新模组源文件", res)
}

/// 将模组备份目录导出为 ZIP 压缩包（支持百分比进度回调）。
pub fn export_archive<F>(mod_info: &ModInfo, dest_zip: &Path, on_progress: F) -> OperationResult
where
    F: FnMut(u8),
{
    let res = (|| {
        let Some(seven_zip) = find_7zip_executable() else {
            return OperationResult::err(
                "未找到 7-Zip。请安装 7-Zip，或设置环境变量 NTE_7ZIP_PATH 指向 7z.exe。",
            );
        };
        match create_zip_archive(
            &seven_zip,
            Path::new(&mod_info.source_path),
            dest_zip,
            on_progress,
        ) {
            Ok(()) => {
                OperationResult::ok(format!("已导出 {}：{}", mod_info.name, dest_zip.display()))
            }
            Err(error) => OperationResult::err(format!("{error:#}")),
        }
    })();
    finalize("导出模组", res)
}

/// 导入原生打包器产出的三件套为新模组。
pub fn import_packaged_mod(
    paths: &RepoPaths,
    mod_name: &str,
    package_dir: &Path,
    suffix: &str,
) -> OperationResult {
    let _write = crate::LIBRARY_WRITE.lock();
    let res = (|| {
        let trimmed = mod_name.trim();
        if trimmed.is_empty() {
            return OperationResult::err("模组名称不能为空。");
        }
        let sanitized = sanitize_directory_name(trimmed);
        if sanitized != trimmed {
            return OperationResult::err("模组名称包含无效字符。");
        }
        let init = initialize(paths);
        if !init.success {
            return init;
        }
        let target_path = paths.backups_dir.join(&sanitized);
        if target_path.exists() {
            return OperationResult::err(format!("已存在同名模组文件夹：{sanitized}"));
        }
        for file_name in PACKAGED_MOD_FILES {
            if !package_dir.join(file_name).is_file() {
                return OperationResult::err(format!(
                    "找不到打包产物：{}",
                    package_dir.join(file_name).display()
                ));
            }
        }
        if let Err(error) = fs::create_dir_all(&target_path) {
            return OperationResult::err(format!("无法创建目标模组目录：{error}"));
        }
        for (file_name, ext) in PACKAGED_MOD_FILES.into_iter().zip(PACKAGE_EXTENSIONS) {
            if let Err(error) = fs::copy(
                package_dir.join(file_name),
                target_path.join(format!("Mod{suffix}.{ext}")),
            ) {
                let _ = fs::remove_dir_all(&target_path);
                return OperationResult::err(format!("无法复制打包产物 {file_name}：{error}"));
            }
        }
        let rec = record_action(&paths.backups_dir, &sanitized, "imported");
        if !rec.success {
            let _ = fs::remove_dir_all(&target_path);
            return OperationResult::err(format!(
                "模组文件已复制，但状态记录失败：{}",
                rec.message
            ));
        }
        OperationResult::ok(format!("已打包并导入 {sanitized}"))
    })();
    finalize("导入打包模组", res)
}

/// 使用新打包的三件套原子替换现有模组源目录中的 `.pak`/`.ucas`/`.utoc`。
pub fn replace_packaged_mod(
    paths: &RepoPaths,
    mod_info: &ModInfo,
    package_dir: &Path,
) -> OperationResult {
    let _write = crate::LIBRARY_WRITE.lock();
    let res = (|| {
        let source = Path::new(&mod_info.source_path);
        if !source.is_dir() {
            return OperationResult::err(format!("模组源文件夹不存在：{}", mod_info.source_path));
        }
        let entries: Vec<_> = try_operation!(read_directory_entries(source))
            .0
            .into_iter()
            .filter(|e| !e.directory)
            .map(|e| e.name)
            .collect();
        let mut targets = Vec::with_capacity(3);
        for ext in PACKAGE_EXTENSIONS {
            let matches: Vec<&String> = entries.iter().filter(|n| extension_of(n) == ext).collect();
            if matches.is_empty() {
                return OperationResult::err(format!("模组源文件夹中找不到对应的 .{ext} 文件。"));
            }
            if matches.len() > 1 {
                return OperationResult::err(format!(
                    "模组源文件夹中存在多个 .{ext} 文件，无法确定替换目标。"
                ));
            }
            targets.push(matches[0].clone());
        }

        for file in PACKAGED_MOD_FILES {
            if !package_dir.join(file).is_file() {
                return OperationResult::err(format!("找不到打包产物：{file}"));
            }
        }
        let updated = update_source(paths, mod_info, |next| {
            for (name, target) in PACKAGED_MOD_FILES.iter().zip(targets) {
                try_operation!(fs::copy(package_dir.join(name), next.join(target)));
            }
            OperationResult::ok("")
        });
        if !updated.success {
            return updated;
        }
        OperationResult::ok(format!("已重新打包并替换 {} 的源文件", mod_info.name))
    })();
    finalize("替换打包模组源文件", res)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Installation;
    use crate::scanner::scan_mod_library;

    #[test]
    fn hard_links_survive_failed_updates_and_repair_replaced_packages() {
        let (_tmp, paths) = setup_repo();
        let src = paths.backups_dir.join("角色");
        let dst = paths.mods_dir.join("角色");
        write_triplet(&src, "A_P", "old");
        fs::write(src.join("A.sig"), "sig").unwrap();
        let scan = || {
            scan_mod_library(&paths.backups_dir, &paths.mods_dir)
                .unwrap()
                .remove(0)
        };
        assert!(install(&paths, &scan(), |_| {}).success);
        assert_eq!(scan().installation, Some(Installation::HardLink));
        assert!(!same_file::is_same_file(src.join("A.sig"), dst.join("A.sig")).unwrap());
        fs::remove_file(src.join("A_P.ucas")).unwrap();
        assert_eq!(scan().installation, Some(Installation::NeedsRepair));
        assert!(!install(&paths, &scan(), |_| {}).success);
        assert_eq!(fs::read(dst.join("A_P.ucas")).unwrap(), b"old");
        fs::write(src.join("A_P.ucas"), "new").unwrap();
        assert_eq!(scan().installation, Some(Installation::NeedsRepair));
        assert!(install(&paths, &scan(), |_| {}).success);
        assert_eq!(scan().installation, Some(Installation::HardLink));
        assert_eq!(fs::read(dst.join("A_P.ucas")).unwrap(), b"new");
        assert!(uninstall(&paths, &scan()).success);
        assert_eq!(fs::read(src.join("A_P.ucas")).unwrap(), b"new");
    }

    #[test]
    fn manifest_error_restores_the_installed_directory() {
        let (_tmp, paths) = setup_repo();
        let src = paths.backups_dir.join("M");
        let dst = paths.mods_dir.join("M");
        write_triplet(&src, "A_P", "old");
        let scan = || {
            scan_mod_library(&paths.backups_dir, &paths.mods_dir)
                .unwrap()
                .remove(0)
        };
        assert!(install(&paths, &scan(), |_| {}).success);
        fs::remove_file(src.join("A_P.pak")).unwrap();
        fs::write(src.join("A_P.pak"), "new").unwrap();
        let manifest = paths.backups_dir.join(crate::logic::MANIFEST_FILE_NAME);
        let item = scan();
        fs::remove_file(&manifest).unwrap();
        fs::create_dir(&manifest).unwrap();
        assert!(!install(&paths, &item, |_| {}).success);
        assert_eq!(fs::read(dst.join("A_P.pak")).unwrap(), b"old");
        assert_eq!(fs::read_dir(&paths.mods_dir).unwrap().count(), 1);
    }

    #[test]
    fn failed_repack_keeps_source_and_installed_triplet() {
        let (tmp, p) = setup_repo();
        let dir = p.backups_dir.join("M");
        write_triplet(&dir, "A_P", "old");
        fs::write(dir.join("info.txt"), "doc").unwrap();
        let scan = || {
            scan_mod_library(&p.backups_dir, &p.mods_dir)
                .unwrap()
                .remove(0)
        };
        assert!(install(&p, &scan(), |_| {}).success);
        for file in PACKAGED_MOD_FILES {
            assert!(!replace_packaged_mod(&p, &scan(), tmp.path()).success);
            assert_eq!(fs::read(dir.join("A_P.pak")).unwrap(), b"old");
            fs::write(tmp.path().join(file), "new").unwrap();
        }
        let item = scan();
        let manifest = p.backups_dir.join(crate::logic::MANIFEST_FILE_NAME);

        use std::os::windows::fs::OpenOptionsExt;
        let lock = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(manifest)
            .unwrap();
        assert!(!replace_packaged_mod(&p, &item, tmp.path()).success);
        drop(lock);
        assert_eq!(scan().installation, Some(Installation::HardLink));
        for ext in PACKAGE_EXTENSIONS {
            assert_eq!(fs::read(dir.join(format!("A_P.{ext}"))).unwrap(), b"old");
        }
        assert!(replace_packaged_mod(&p, &item, tmp.path()).success);
        assert_eq!(fs::read(dir.join("info.txt")).unwrap(), b"doc");
        assert_eq!(fs::read(p.mods_dir.join("M/A_P.pak")).unwrap(), b"new");
    }

    #[test]
    fn concurrent_imports_return_actual_paths() {
        let (_tmp, p) = setup_repo();
        std::thread::scope(|scope| {
            let mut jobs = vec![];
            for idx in 0..2 {
                let stage = p.backups_dir.join(format!(".stage-{idx}"));
                fs::create_dir(&stage).unwrap();
                fs::write(stage.join("data"), [idx]).unwrap();
                let paths = &p;
                jobs.push(scope.spawn(move || {
                    publish_import(
                        paths,
                        StagingExtract {
                            extracted_root: stage.clone(),
                            staging_path: stage,
                        },
                        "M",
                    )
                    .unwrap()
                }));
            }
            let a = jobs.remove(0).join().unwrap();
            let b = jobs.remove(0).join().unwrap();
            assert_ne!(a.name, b.name);
            assert_eq!(fs::read(a.path.join("data")).unwrap(), [0]);
            assert_eq!(fs::read(b.path.join("data")).unwrap(), [1]);
            assert_eq!(load_manifest(&p.backups_dir).unwrap().mods.len(), 2);
        });
    }

    fn setup_repo() -> (tempfile::TempDir, RepoPaths) {
        let tmp = tempfile::tempdir().unwrap();
        let backups = tmp.path().join("Backups");
        let mods = tmp.path().join("Paks").join("~mods");
        fs::create_dir_all(&backups).unwrap();
        fs::create_dir_all(&mods).unwrap();
        (
            tmp,
            RepoPaths {
                backups_dir: backups,
                mods_dir: mods,
            },
        )
    }

    fn write_triplet(dir: &Path, stem: &str, content: &str) {
        fs::create_dir_all(dir).unwrap();
        for ext in PACKAGE_EXTENSIONS {
            fs::write(dir.join(format!("{stem}.{ext}")), content).unwrap();
        }
    }

    #[test]
    fn install_ignores_docs_and_respects_disabled_submods() {
        let (_tmp, paths) = setup_repo();
        let mod_dir = paths.backups_dir.join("黑羽-整合包");
        write_triplet(&mod_dir.join("款式A"), "A_P", "data-a");
        write_triplet(&mod_dir.join("款式B"), "B_P", "data-b");
        fs::write(mod_dir.join("readme.txt"), "ignore-me").unwrap();

        let mods = scan_mod_library(&paths.backups_dir, &paths.mods_dir).unwrap();
        assert_eq!(mods.len(), 1);
        assert!(mods[0].sub_mods.as_ref().is_some_and(|s| s.len() == 2));

        // 停用款式 B 再安装
        assert!(set_sub_mod_enabled(&paths, &mods[0], "款式B", false).success);
        let mods = scan_mod_library(&paths.backups_dir, &paths.mods_dir).unwrap();
        let mut last_pct = 0;
        let res = install(&paths, &mods[0], |pct| last_pct = pct);
        assert!(res.success, "{}", res.message);
        assert_eq!(last_pct, 100);
        assert!(
            paths
                .mods_dir
                .join("黑羽-整合包")
                .join("款式A")
                .join("A_P.pak")
                .is_file()
        );
        assert!(!paths.mods_dir.join("黑羽-整合包").join("款式B").exists());
        assert!(
            !paths
                .mods_dir
                .join("黑羽-整合包")
                .join("readme.txt")
                .exists()
        );

        // 运行中启用款式 B
        let mods = scan_mod_library(&paths.backups_dir, &paths.mods_dir).unwrap();
        assert!(set_sub_mod_enabled(&paths, &mods[0], "款式B", true).success);
        assert!(
            paths
                .mods_dir
                .join("黑羽-整合包")
                .join("款式B")
                .join("B_P.pak")
                .is_file()
        );

        assert!(
            same_file::is_same_file(
                mod_dir.join("款式B/B_P.pak"),
                paths.mods_dir.join("黑羽-整合包/款式B/B_P.pak")
            )
            .unwrap()
        );
        assert!(set_sub_mod_enabled(&paths, &mods[0], "款式B", false).success);
        assert!(!paths.mods_dir.join("黑羽-整合包/款式B").exists());
        assert!(mod_dir.join("款式B/B_P.pak").is_file());
        // 卸载后目录被清除
        let mods = scan_mod_library(&paths.backups_dir, &paths.mods_dir).unwrap();
        assert!(uninstall(&paths, &mods[0]).success);
        assert!(!paths.mods_dir.join("黑羽-整合包").exists());
    }

    #[test]
    fn triplet_rename_updates_source_and_installed_and_rejects_missing_suffix() {
        let (_tmp, paths) = setup_repo();
        let mod_dir = paths.backups_dir.join("灵可-默认");
        write_triplet(&mod_dir, "OldMod_P", "pkg");

        let mods = scan_mod_library(&paths.backups_dir, &paths.mods_dir).unwrap();
        assert!(install(&paths, &mods[0], |_| {}).success);
        let mods = scan_mod_library(&paths.backups_dir, &paths.mods_dir).unwrap();

        // 缺少 _P 必须拒绝
        let rejected = rename_mod_file("_P", &paths, &mods[0], "OldMod_P.pak", "BadName.pak");
        assert!(!rejected.success);

        // 路径遍历必须拒绝
        let traversal = rename_mod_file("_P", &paths, &mods[0], "../escape.pak", "Good_P.pak");
        assert!(!traversal.success);

        // 合法 _P 联动三件套重命名
        let ok = rename_mod_file("_P", &paths, &mods[0], "OldMod_P.pak", "NewMod_P");
        assert!(ok.success, "{}", ok.message);
        for ext in PACKAGE_EXTENSIONS {
            assert!(mod_dir.join(format!("NewMod_P.{ext}")).is_file());
            assert!(
                paths
                    .mods_dir
                    .join("灵可-默认")
                    .join(format!("NewMod_P.{ext}"))
                    .is_file()
            );
        }
    }

    #[test]
    fn rename_mod_and_remove_mod_sync_manifest_and_installed() {
        let (_tmp, paths) = setup_repo();
        write_triplet(&paths.backups_dir.join("薄荷-旧名"), "M_P", "x");
        let mods = scan_mod_library(&paths.backups_dir, &paths.mods_dir).unwrap();
        assert!(install(&paths, &mods[0], |_| {}).success);

        let mods = scan_mod_library(&paths.backups_dir, &paths.mods_dir).unwrap();
        let renamed = rename_mod(&paths, &mods[0], "薄荷-新名");
        assert!(renamed.success, "{}", renamed.message);
        assert!(paths.backups_dir.join("薄荷-新名").is_dir());
        assert!(paths.mods_dir.join("薄荷-新名").is_dir());
        assert!(
            load_manifest(&paths.backups_dir)
                .unwrap()
                .mods
                .contains_key("薄荷-新名")
        );

        let mods = scan_mod_library(&paths.backups_dir, &paths.mods_dir).unwrap();
        assert!(remove_mod(&paths, &mods[0]).success);
        assert!(!paths.backups_dir.join("薄荷-新名").exists());
        assert!(!paths.mods_dir.join("薄荷-新名").exists());
        assert!(load_manifest(&paths.backups_dir).unwrap().mods.is_empty());
    }
}
