//! 应用磁盘缓存体积统计与按类别清理。

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::Result;

use crate::paths::{cache_dir, modstudio_data_dir};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CacheKind {
    Runtime,
    Translation,
    Image,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CacheSizes {
    pub runtime_bytes: u64,
    pub translation_bytes: u64,
    pub image_bytes: u64,
}

fn cache_targets(kind: CacheKind) -> Vec<PathBuf> {
    let root = cache_dir();
    match kind {
        CacheKind::Runtime => vec![
            root.join("assets"),
            root.join("ayakamods-downloads"),
            modstudio_data_dir().join("webview2"),
        ],
        CacheKind::Translation => vec![root.join("gamebanana-translations")],
        CacheKind::Image => vec![root.join("gamebanana-images")],
    }
}

fn dir_size(path: &Path) -> u64 {
    if !path.exists() {
        return 0;
    }
    let mut total = 0u64;
    let mut stack = vec![path.to_path_buf()];
    while let Some(current) = stack.pop() {
        let Ok(entries) = fs::read_dir(&current) else {
            continue;
        };
        for entry in entries.flatten() {
            let entry_path = entry.path();
            if let Ok(meta) = entry.metadata() {
                if meta.is_dir() {
                    stack.push(entry_path);
                } else {
                    total = total.saturating_add(meta.len());
                }
            }
        }
    }
    total
}

pub fn measure_cache_sizes() -> CacheSizes {
    CacheSizes {
        runtime_bytes: cache_targets(CacheKind::Runtime)
            .iter()
            .map(|p| dir_size(p))
            .sum(),
        translation_bytes: cache_targets(CacheKind::Translation)
            .iter()
            .map(|p| dir_size(p))
            .sum(),
        image_bytes: cache_targets(CacheKind::Image)
            .iter()
            .map(|p| dir_size(p))
            .sum(),
    }
}

pub fn clear_cache(kinds: &[CacheKind]) -> Result<CacheSizes> {
    for &kind in kinds {
        for target in cache_targets(kind) {
            if target.exists() {
                let _ = fs::remove_dir_all(&target);
            }
        }
    }
    Ok(measure_cache_sizes())
}

/// 将字节数格式化为易读中文体积文本。
pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let value = bytes as f64;
    if value >= GB {
        format!("{:.2} GB", value / GB)
    } else if value >= MB {
        format!("{:.1} MB", value / MB)
    } else if value >= KB {
        format!("{:.1} KB", value / KB)
    } else {
        format!("{bytes} B")
    }
}
