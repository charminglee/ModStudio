use std::fs::File;
use std::io::Read;
use std::path::Path;

use anyhow::{Result, ensure};
use md5::Md5;
use modstudio_core::release::GameBananaRelease;
use sha2::{Digest, Sha256};
use url::Url;

use crate::{GameBananaFile, GameBananaMod};

pub fn mod_id_from_url(value: &str) -> Option<u64> {
    let url = Url::parse(value.trim()).ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || !matches!(url.host_str(), Some("gamebanana.com" | "www.gamebanana.com"))
    {
        return None;
    }
    let id = url.path().trim_end_matches('/').strip_prefix("/mods/")?;
    id.parse::<u64>().ok().filter(|&n| n != 0)
}

fn checksum(value: Option<&str>) -> Option<&str> {
    value
        .map(str::trim)
        .filter(|s| s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit()))
}

impl GameBananaFile {
    pub fn release(&self, mod_id: u64) -> GameBananaRelease {
        GameBananaRelease {
            mod_id,
            file_id: self.id.clone(),
            file_name: self.name.clone(),
            version: self.version.trim().to_owned(),
            uploaded_at: self.uploaded_at,
            md5: checksum(self.md5.as_deref()).map(str::to_ascii_lowercase),
            ..Default::default()
        }
    }

    pub fn matches_archive(&self, archive_md5: Option<&str>) -> bool {

        checksum(archive_md5)
            .zip(checksum(self.md5.as_deref()))
            .is_some_and(|(local, remote)| local.eq_ignore_ascii_case(remote))
    }

    pub fn release_key(&self) -> String {
        match checksum(self.md5.as_deref()) {
            Some(md5) => format!("{}:{}", self.id, md5.to_ascii_lowercase()),
            None => format!("{}:{}:{}", self.id, self.uploaded_at, self.size_bytes),
        }
    }

    pub fn verify_archive(&self, mod_id: u64, path: &Path) -> Result<GameBananaRelease> {
        let mut file = File::open(path)?;
        let size = file.metadata()?.len();
        ensure!(
            size != 0 && (self.size_bytes == 0 || size == self.size_bytes),
            "下载文件大小与社区记录不一致。"
        );
        let mut release = self.release(mod_id);
        let mut md5 = Md5::new();
        let mut sha = Sha256::new();
        let mut buf = vec![0; 128 * 1024];
        loop {
            let n = file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            md5.update(&buf[..n]);
            sha.update(&buf[..n]);
        }
        let digest = format!("{:x}", md5.finalize());
        ensure!(
            release.md5.as_ref().is_none_or(|expected| expected == &digest),
            "下载文件校验失败，请重新检查更新。"
        );
        release.md5 = Some(digest);
        release.archive_hash = Some(format!("{:x}", sha.finalize()));
        Ok(release)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateStatus<'a> {
    Current,
    Available(&'a GameBananaFile),
    Ignored(&'a GameBananaFile),
    NewFiles,
    Unavailable,
}

fn version_parts(value: &str) -> Option<Vec<u64>> {
    let value = value.trim().strip_prefix(['v', 'V']).unwrap_or(value.trim());
    let mut parts = value
        .split('.')
        .map(|part| part.parse::<u64>().ok())
        .collect::<Option<Vec<_>>>()?;
    while parts.last() == Some(&0) && parts.len() > 1 {
        parts.pop();
    }
    Some(parts)
}

fn without_upload_suffix(stem: &str) -> Option<&str> {

    stem.rsplit_once('_')
        .filter(|(prefix, suffix)| {

            !prefix.is_empty()
                && (suffix.len() == 5 && suffix.bytes().all(|b| b.is_ascii_hexdigit())
                    || suffix.len() == 7
                        && suffix.starts_with('-')
                        && suffix[1..].bytes().all(|b| b.is_ascii_alphanumeric()))
        })
        .map(|(prefix, _)| prefix)
}

fn variant(name: &str, version: &str) -> String {
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    let ver = version.trim().trim_start_matches(['v', 'V']);
    let mut base = stem;
    if version_parts(ver).is_some() {

        for candidate in without_upload_suffix(stem).into_iter().chain([stem]) {

            let compact = ver.replace('.', "");
            if let Some(prefix) = candidate.strip_suffix(ver).or_else(|| candidate.strip_suffix(&compact)) {
                let prefix = prefix.strip_suffix(['v', 'V']).unwrap_or(prefix);
                if prefix.ends_with(['-', '_', ' ', '.']) {
                    base = prefix.trim_end_matches(['-', '_', ' ', '.']);
                    break;
                }
            }
        }
    }
    base.to_lowercase()
}

pub fn compare_release<'a>(local: &GameBananaRelease, profile: &'a GameBananaMod) -> UpdateStatus<'a> {
    if local.mod_id != profile.id || profile.files.is_empty() {
        return UpdateStatus::Unavailable;
    }
    let status = |file: &'a GameBananaFile| {
        if local.ignored_release.as_ref() == Some(&file.release_key()) {
            UpdateStatus::Ignored(file)
        } else {
            UpdateStatus::Available(file)
        }
    };
    let old_md5 = checksum(local.md5.as_deref());
    let current = profile.files.iter().find(|file| file.id == local.file_id);
    if let Some(file) = current
        && let Some((old, new)) = old_md5.zip(checksum(file.md5.as_deref()))
        && !old.eq_ignore_ascii_case(new)
    {
        return status(file);
    }
    let archived = profile.archived_files.iter().any(|file| file.id == local.file_id);
    let old_variant = variant(&local.file_name, &local.version);
    let old_version = version_parts(&local.version);
    let mut candidate = None;
    let mut changed = false;
    let mut identical = current.is_some();
    for file in &profile.files {
        if file.id == local.file_id {
            continue;
        }
        if file.matches_archive(old_md5) {
            identical = true;
            continue;
        }
        let newer = local.uploaded_at != 0 && file.uploaded_at > local.uploaded_at;
        let comparison = version_parts(&file.version)
            .zip(old_version.as_ref())
            .map(|(new, old)| new.cmp(old));
        let upgrade = comparison.is_some_and(|order| order.is_gt());

        let new_variant = variant(&file.name, &file.version);

        // 文件名不含版本号时，仅在旧包已归档且只有一个更高版本的新包时容许重名后缀变化。
        let replacement = archived
            && profile.files.len() == 1
            && newer
            && upgrade
            && without_upload_suffix(&new_variant).unwrap_or(&new_variant)
                == without_upload_suffix(&old_variant).unwrap_or(&old_variant);

        let same_variant = !old_variant.is_empty() && (new_variant == old_variant || replacement);

        changed |= newer || (same_variant && upgrade);
        if same_variant
            && (upgrade || (archived && newer && comparison.is_none()))
            && (file.uploaded_at == 0 || file.uploaded_at >= local.uploaded_at)
        {
            if candidate.is_some() {
                return UpdateStatus::NewFiles;
            }
            candidate = Some(file);
        }
    }
    if let Some(file) = candidate {
        status(file)
    } else if changed || !identical {
        UpdateStatus::NewFiles
    } else {
        UpdateStatus::Current
    }
}

#[cfg(test)]
#[path = "tests/updates.rs"]
mod tests;
