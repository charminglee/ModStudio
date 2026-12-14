//! GameBanana 译文磁盘缓存（兼容缓存键策略，支持强制刷新与原子落盘）。

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Result, bail};
use modstudio_core::logger::AppLogger;
use modstudio_core::paths::cache_dir;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use uuid::Uuid;

use crate::youdao::translate_youdao_html;

const CACHE_VERSION: u32 = 3;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CachedTranslation {
    version: u32,
    updated_at: u64,
    source_hash: String,
    translated_html: String,
}

fn cache_directory() -> PathBuf {
    cache_dir().join("gamebanana-translations")
}

fn sha256_hex(text: &str) -> String {
    let digest = Sha256::digest(text.as_bytes());
    let mut out = String::with_capacity(64);
    for b in digest {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

fn read_cached(path: &Path, updated_at: u64, source_hash: &str) -> Option<String> {
    let raw = fs::read_to_string(path).ok()?;
    let entry: CachedTranslation = serde_json::from_str(&raw).ok()?;
    if entry.version == CACHE_VERSION
        && entry.updated_at == updated_at
        && entry.source_hash == source_hash
        && !entry.translated_html.trim().is_empty()
    {
        Some(entry.translated_html)
    } else {
        None
    }
}

fn write_cached(path: &Path, entry: &CachedTranslation) {
    if let Some(parent) = path.parent()
        && let Err(error) = fs::create_dir_all(parent)
    {
        AppLogger::global().warning(format!("创建翻译缓存目录失败：{error}"));
        return;
    }
    let Ok(body) = serde_json::to_string(entry) else {
        return;
    };
    let tmp = path.with_extension(format!("json.{}.tmp", Uuid::new_v4()));
    if let Err(error) = fs::write(&tmp, body.as_bytes()) {
        AppLogger::global().warning(format!("写入翻译缓存临时文件失败：{error}"));
        return;
    }
    if let Err(error) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        AppLogger::global().warning(format!("保存翻译缓存失败：{error}"));
    }
}

/// 翻译 GameBanana 模组内容区块（优先读取磁盘缓存，支持 `bypass_cache` 强制重译）。
pub async fn translate_section(
    mod_id: u64,
    section: &str,
    html: &str,
    updated_at: u64,
    bypass_cache: bool,
) -> Result<String> {
    if html.trim().is_empty() {
        bail!("没有可翻译的原文 HTML。");
    }
    let key_json = serde_json::to_string(&(mod_id, section)).unwrap_or_default();
    let cache_path = cache_directory().join(format!("{}.json", sha256_hex(&key_json)));
    let source_hash = sha256_hex(html);

    if !bypass_cache
        && let Some(hit) = read_cached(&cache_path, updated_at, &source_hash)
        && hit.trim() != html.trim()
    {
        return Ok(hit);
    }

    let translated_html = translate_youdao_html(html).await?;
    write_cached(
        &cache_path,
        &CachedTranslation {
            version: CACHE_VERSION,
            updated_at,
            source_hash,
            translated_html: translated_html.clone(),
        },
    );
    Ok(translated_html)
}
