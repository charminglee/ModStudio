use std::collections::{HashMap, HashSet};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::Duration;
use std::{fs, io};

use anyhow::{Context, Result, ensure};
use md5::{Digest, Md5};
use modstudio_core::logger::AppLogger;
use parking_lot::Mutex;

use super::{InstallPlan, sanitize_directory_name};
use crate::manifest::{PackageMd5, load_manifest};
use crate::scanner::read_directory_entries;

pub(super) fn regular_dir(path: &Path) -> Result<()> {

    let meta = fs::symlink_metadata(path)?;

    ensure!(
        meta.is_dir() && meta.file_attributes() & 0x400 == 0,
        "模组目录无效：{}",
        path.display()
    );

    Ok(())
}

pub(super) fn file_md5(path: &Path) -> io::Result<String> {

    let file = fs::File::open(path).or_else(|error| {
        if matches!(error.raw_os_error(), Some(32 | 33)) {

            std::thread::sleep(Duration::from_millis(100));

            fs::File::open(path)
        } else {

            Err(error)
        }
    })?;

    let mut digest = Md5::new();

    io::copy(&mut io::BufReader::with_capacity(128 * 1024, file), &mut digest)?;

    Ok(format!("{:x}", digest.finalize()))
}

pub(super) fn package_md5(root: &Path) -> Result<PackageMd5> {

    read_packages(root, file_md5)
}

fn read_packages(root: &Path, mut digest: impl FnMut(&Path) -> io::Result<String>) -> Result<PackageMd5> {

    regular_dir(root)?;

    let (files, _) = read_directory_entries(root)?;

    let mut plan = InstallPlan::default();

    for file in &files {

        plan.collect(file, Path::new(""));
    }

    let mut hashes = PackageMd5::new();

    for relative in plan.packages {

        let path = root.join(&relative);

        let hash = digest(&path).with_context(|| format!("无法计算文件的 MD5：{}", path.display()))?;

        hashes.insert(PathBuf::from(relative.to_string_lossy().to_lowercase()), hash);
    }

    Ok(hashes)
}

struct CachedFile {
    created:   u64,
    written:   u64,
    size:      u64,
    update_id: Option<String>,
    md5:       String,
}

/// 仅在同一会话的自动刷新之间复用。导入、手动重扫与更新均读取实际文件。
#[derive(Default)]

pub struct PackageCache {
    files: Mutex<HashMap<PathBuf, CachedFile>>,
}

#[derive(Default)]

pub struct ModifiedMods(HashMap<String, HashSet<String>>);

impl ModifiedMods {
    pub fn contains(&self, name: &str) -> bool {

        self.0.contains_key(name)
    }

    pub fn contains_child(&self, name: &str, child: &str) -> bool {

        self.0
            .get(name)
            .is_some_and(|children| children.contains(&child.to_lowercase()))
    }
}

impl PackageCache {
    fn digest(&self, path: &Path, update_id: Option<&str>, force: bool) -> io::Result<String> {

        let meta = fs::metadata(path)?;

        if !force
            && let Some(file) = self.files.lock().get(path)
            && file.update_id.as_deref() == update_id
            && file.created == meta.creation_time()
            && file.written == meta.last_write_time()
            && file.size == meta.len()
        {

            return Ok(file.md5.clone());
        }

        let md5 = file_md5(path)?;

        self.files.lock().insert(
            path.to_owned(),
            CachedFile {
                update_id: update_id.map(str::to_owned),
                created:   meta.creation_time(),
                written:   meta.last_write_time(),
                size:      meta.len(),
                md5:       md5.clone(),
            },
        );

        Ok(md5)
    }

    pub fn scan(&self, backups: &Path, force: bool) -> Result<ModifiedMods> {

        let manifest = load_manifest(backups)?;

        let mut modified = ModifiedMods::default();

        let logger = AppLogger::global();

        logger.info(format!("正在校验模组三件套的 MD5：{}", backups.display()));

        for (name, entry) in manifest.mods {

            let Some(original) = entry.package_md5 else {

                continue;
            };

            if name.starts_with('.') || sanitize_directory_name(&name) != name {

                continue;
            }

            let root = backups.join(&name);

            let current = match read_packages(&root, |path| self.digest(path, entry.update_id.as_deref(), force)) {
                Ok(current) => current,
                Err(error) => {

                    logger.warning(format!("无法校验模组「{name}」的三件套：{error:#}"));

                    continue;
                },
            };

            if current != original {

                let children = current
                    .keys()
                    .chain(original.keys())
                    .filter(|path| current.get(*path) != original.get(*path))
                    .filter_map(|path| path.iter().next()?.to_str().map(str::to_owned))
                    .collect();

                modified.0.insert(name, children);
            }
        }

        logger.info(format!("模组三件套校验完成，{} 个模组已修改。", modified.0.len()));

        Ok(modified)
    }
}

#[cfg(test)]
#[path = "../tests/repository/packages.rs"]
mod tests;
