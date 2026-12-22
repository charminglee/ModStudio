use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use modstudio_core::config::AppConfigData;
use modstudio_core::logger::AppLogger;
use modstudio_core::release::GameBananaRelease;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::packages::{package_md5, regular_dir};
use super::{
    ImportSource,
    InstallPlan,
    RepoPaths,
    archive_md5,
    extract_to_staging,
    move_directory_with_retry,
    publish_import,
    remove_dir_with_retry,
    sanitize_directory_name,
};
use crate::logic::bundle_children;
use crate::manifest::{Manifest, PackageMd5, load_manifest, save_manifest};
use crate::operations::detect_running_game_process;
use crate::scanner::{InstallationCheck, check_installation, read_directory_entries};
use crate::{Installation, ModInfo, OperationResult};

fn check(result: OperationResult) -> Result<()> {
    ensure!(result.success, "{}", result.message);
    Ok(())
}

fn checked_manifest(paths: &RepoPaths, item: &ModInfo) -> Result<Manifest> {
    let source = paths.backups_dir.join(&item.name);
    ensure!(
        source == Path::new(&item.source_path)
            && !item.name.starts_with('.')
            && sanitize_directory_name(&item.name) == item.name,
        "模组位置已变化，请刷新后重试。"
    );
    regular_dir(&source)?;
    let manifest = load_manifest(&paths.backups_dir)?;
    let entry = manifest.mods.get(&item.name);
    ensure!(
        entry.and_then(|m| m.source_url.as_ref()) == item.source_url.as_ref()
            && entry.and_then(|m| m.archive_md5.as_ref()) == item.archive_md5.as_ref()
            && entry.and_then(|m| m.gamebanana.as_ref()) == item.gamebanana.as_ref()
            && entry
                .and_then(|m| m.imported_at.as_ref())
                .is_none_or(|at| *at == item.imported_at),
        "「{}」的来源或版本已变化，请刷新后重试。",
        item.name
    );
    Ok(manifest)
}

pub fn set_association(paths: &RepoPaths, item: &ModInfo, release: Option<GameBananaRelease>) -> Result<()> {
    let _write = crate::LIBRARY_WRITE.lock();
    let mut manifest = checked_manifest(paths, item)?;
    let entry = manifest.mods.entry(item.name.clone()).or_default();
    entry.source_url = release
        .as_ref()
        .map(|file| format!("https://gamebanana.com/mods/{}", file.mod_id));
    entry.gamebanana = release;
    check(save_manifest(&paths.backups_dir, &manifest))
}

pub fn ignore_release(paths: &RepoPaths, item: &ModInfo, key: Option<String>) -> Result<()> {
    let _write = crate::LIBRARY_WRITE.lock();
    let mut manifest = checked_manifest(paths, item)?;
    let release = manifest
        .mods
        .get_mut(&item.name)
        .and_then(|m| m.gamebanana.as_mut())
        .context("请先关联当前版本。")?;
    release.ignored_release = key;
    check(save_manifest(&paths.backups_dir, &manifest))
}

const PREFIX: &str = ".community-update-";

/// 清单中的提交标识是唯一提交点。中断时按原路径恢复两个目录，跨卷时也只在各自卷内改名。
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Journal {
    name:        String,
    mods_dir:    Option<PathBuf>,
    previous_id: Option<String>,
}

fn restore(dir: &Path, stage: &Path) -> Result<()> {
    let old = stage.join("old");
    if !old.try_exists()? {
        return Ok(());
    }
    regular_dir(&old)?;
    if dir.try_exists()? {
        regular_dir(dir)?;
        ensure!(!stage.join("new").try_exists()?, "恢复位置已被占用：{}", dir.display());
        check(move_directory_with_retry(dir, &stage.join("new")))?;
    }
    check(move_directory_with_retry(&old, dir))
}

fn cleanup(path: &Path) {
    if path.exists()
        && let Err(error) = check(remove_dir_with_retry(path))
    {
        AppLogger::global().warning(format!("清理更新临时目录失败：{error:#}"));
    }
}

pub fn recover_updates(paths: &RepoPaths) -> Result<()> {
    let _write = crate::LIBRARY_WRITE.lock();
    if !paths.backups_dir.try_exists()? {
        return Ok(());
    }
    for dir in fs::read_dir(&paths.backups_dir)? {
        let dir = dir?;
        let name = dir.file_name();
        let Some(id) = name
            .to_str()
            .and_then(|s| s.strip_prefix(PREFIX))
            .filter(|s| Uuid::parse_str(s).is_ok())
        else {
            continue;
        };
        let stage = dir.path();
        regular_dir(&stage)?;
        let record = stage.join("transaction.json");
        if !record.try_exists()? {
            continue;
        }
        let journal: Journal = serde_json::from_slice(&fs::read(&record)?)?;
        ensure!(
            !journal.name.starts_with('.') && sanitize_directory_name(&journal.name) == journal.name,
            "更新记录中的模组名称无效。"
        );
        let manifest = load_manifest(&paths.backups_dir)?;
        let committed = manifest.mods.get(&journal.name).and_then(|m| m.update_id.as_deref());
        let install_stage = paths.mods_dir.join(&name);
        if let Some(dir) = &journal.mods_dir {
            ensure!(*dir == paths.mods_dir, "请恢复原安装目录后重试：{}", dir.display());
            if install_stage.try_exists()? {
                regular_dir(&install_stage)?;
            }
        }
        if committed != Some(id) {
            ensure!(
                committed == journal.previous_id.as_deref(),
                "「{}」已再次变化，更新临时文件保留在 {}",
                journal.name,
                stage.display()
            );
            if journal.mods_dir.is_some() {
                restore(&paths.mods_dir.join(&journal.name), &install_stage)?;
            }
            restore(&paths.backups_dir.join(&journal.name), &stage)?;
            AppLogger::global().warning(format!("已恢复「{}」未完成的更新。", journal.name));
        }
        if journal.mods_dir.is_some() {
            cleanup(&install_stage);
        }
        cleanup(&stage);
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateChoice {
    Replace,
    ImportCopy,
    Skip,
}

fn check_config(config: &AppConfigData, installed: bool) -> Result<()> {
    let latest = config.reload()?;
    ensure!(
        latest.library_ready()
            && config.backups_directory == latest.backups_directory
            && config.mods_directory == latest.mods_directory,
        "模组目录已变化，请刷新后重试。"
    );
    if installed && let Some(game) = detect_running_game_process(&config.game) {
        bail!("游戏「{game}」正在运行，请关闭游戏后重新更新。");
    }
    Ok(())
}

pub struct UpdateBaseline {
    current:     PackageMd5,
    update_id:   Option<String>,
    pub warning: Option<&'static str>,
}

pub fn update_baseline(config: &AppConfigData, item: &ModInfo) -> Result<UpdateBaseline> {
    check_config(config, item.installed)?;
    let paths = RepoPaths::from_config(config);

    let manifest = checked_manifest(&paths, item)?;

    let entry = manifest.mods.get(&item.name);

    let current = package_md5(Path::new(&item.source_path))?;

    let warning = match entry.and_then(|m| m.package_md5.as_ref()) {
        None => Some("缺少导入时的三件套 MD5 记录，无法判断本地文件是否已修改。"),
        Some(original) if original != &current => Some("本地源文件已修改，三件套与导入时不一致。"),
        Some(_) => None,
    };

    Ok(UpdateBaseline {
        current,
        update_id: entry.and_then(|m| m.update_id.clone()),
        warning,
    })
}

pub fn update_archive(
    config: &AppConfigData,
    item: &ModInfo,
    archive: &Path,
    before: &UpdateBaseline,
    release: Option<GameBananaRelease>,
    review: impl FnOnce(String) -> UpdateChoice,
) -> Result<Option<String>> {
    check_config(config, item.installed)?;
    let paths = RepoPaths::from_config(config);

    let staging = extract_to_staging(&paths, archive, "replace").map_err(|e| anyhow::anyhow!(e.message))?;

    regular_dir(&staging.extracted_root)?;

    let (files, _) = read_directory_entries(&staging.extracted_root)?;

    let md5 = archive_md5(archive, release.as_ref())?;

    let source = Path::new(&item.source_path);

    let mut warnings = Vec::new();

    if let Some(warning) = before.warning {

        warnings.push(warning);
    }

    let children = bundle_children(&files, &[]);

    if children
        .iter()
        .map(|m| &m.name)
        .ne(item.sub_mods.iter().flatten().map(|m| &m.name))
    {

        warnings.push("子模组结构已变化。同名子模组保留开关，新增子模组默认启用。");
    }

    if item.installed {

        let disabled: Vec<_> = item
            .sub_mods
            .iter()
            .flatten()
            .filter(|m| !m.enabled)
            .map(|m| m.name.clone())
            .collect();

        let install = paths.mods_dir.join(&item.name);

        regular_dir(&install)?;

        let installed = InstallPlan::from_entries(&item.files, &disabled).and_then(|plan| {

            check_installation(
                source,
                &install,
                &plan,
                item.installation == Some(Installation::Copy),
                InstallationCheck::Packages,
            )
        });

        if !installed.is_ok_and(|state| state != Installation::NeedsRepair) {

            warnings.push("游戏目录中的模组文件与模组库不一致。");
        }
    }

    let choice = if warnings.is_empty() {

        UpdateChoice::Replace
    } else {

        review(warnings.join("\n"))
    };

    if choice == UpdateChoice::Skip {

        return Ok(None);
    }

    let prepared = ImportSource::prepare(&staging.extracted_root, Some(md5))?;

    if choice == UpdateChoice::ImportCopy {

        let _write = crate::LIBRARY_WRITE.lock();

        check_config(config, false)?;

        let url = release
            .as_ref()
            .map(|file| format!("https://gamebanana.com/mods/{}", file.mod_id));

        let copy = publish_import(&paths, prepared, &item.name, url, release)?;

        return Ok(Some(format!("已另存为「{}」。", copy.name)));
    }

    publish_update(config, item, prepared, before, release)?;

    Ok(Some(format!("已更新「{}」。", item.name)))
}

fn publish_update(
    config: &AppConfigData,
    item: &ModInfo,
    prepared: ImportSource<'_>,
    before: &UpdateBaseline,
    release: Option<GameBananaRelease>,
) -> Result<()> {

    let next = prepared.root;

    let _write = crate::LIBRARY_WRITE.lock();

    let paths = RepoPaths::from_config(config);

    recover_updates(&paths)?;

    check_config(config, item.installed)?;

    let mut manifest = checked_manifest(&paths, item)?;
    let entry = manifest.mods.entry(item.name.clone()).or_default();
    let source = paths.backups_dir.join(&item.name);
    let target = paths.mods_dir.join(&item.name);

    ensure!(
        entry.update_id == before.update_id && package_md5(&source)? == before.current,
        "确认期间本地文件已变化，请重新更新。"
    );
    ensure!(
        target.try_exists()? == item.installed,
        "模组安装状态已变化，请刷新后重试。"
    );
    if item.installed {
        regular_dir(&target)?;
        let src = fs::canonicalize(&source)?;
        let dst = fs::canonicalize(&target)?;
        ensure!(
            !src.starts_with(&dst) && !dst.starts_with(&src),
            "模组源目录和安装目录不能重叠。"
        );
    }
    let (files, _) = read_directory_entries(next)?;
    let children = bundle_children(&files, &[]);
    entry
        .disabled_sub_mods
        .retain(|name| children.iter().any(|m| m.name == *name));
    let plan = InstallPlan::from_entries(&files, &entry.disabled_sub_mods)?;
    ensure!(
        !plan.packages.is_empty() || !plan.files.is_empty(),
        "新版没有可安装的模组文件。"
    );
    let id = Uuid::new_v4().to_string();
    let name = format!("{PREFIX}{id}");
    let stage = paths.backups_dir.join(&name);
    let install_stage = paths.mods_dir.join(&name);
    let journal = Journal {
        name:        item.name.clone(),
        mods_dir:    item.installed.then(|| paths.mods_dir.clone()),
        previous_id: entry.update_id.replace(id),
    };

    entry.package_md5 = Some(prepared.hashes);

    entry.archive_md5 = prepared.archive_md5;

    if let Some(release) = release {

        entry.source_url = Some(format!("https://gamebanana.com/mods/{}", release.mod_id));

        entry.gamebanana = Some(release);
    }
    fs::create_dir(&stage)?;
    let mut prepared = false;
    let mut install_created = false;
    let result = (|| -> Result<()> {
        let record = stage.join("transaction.tmp");
        fs::write(&record, serde_json::to_vec(&journal)?)?;
        fs::rename(record, stage.join("transaction.json"))?;
        check(move_directory_with_retry(next, &stage.join("new")))?;
        if item.installed {
            fs::create_dir(&install_stage)?;
            install_created = true;
            let entry = manifest.mods.get_mut(&item.name).unwrap();
            entry.copied_packages = plan.stage(&stage.join("new"), &install_stage.join("new"), |_| {})?;
            entry.record("installed");
        }
        prepared = true;
        check(move_directory_with_retry(&source, &stage.join("old")))?;
        check(move_directory_with_retry(&stage.join("new"), &source))?;
        if item.installed {
            check(move_directory_with_retry(&target, &install_stage.join("old")))?;
            check(move_directory_with_retry(&install_stage.join("new"), &target))?;
        }
        check(save_manifest(&paths.backups_dir, &manifest))
    })();
    if let Err(error) = &result
        && prepared
    {
        let restored = if item.installed {
            restore(&target, &install_stage)
        } else {
            Ok(())
        };
        if let Err(rollback) = restored.and_then(|_| restore(&source, &stage)) {
            bail!("{error:#}，恢复失败：{rollback:#}，原文件保留在 {}", stage.display());
        }
    }
    if install_created {
        cleanup(&install_stage);
    }
    cleanup(&stage);
    result
}

#[cfg(test)]
#[path = "../tests/repository/updates.rs"]
mod tests;
