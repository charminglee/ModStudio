//! 应用磁盘缓存体积统计与按类别清理（严格对齐原版管理器语义）。

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::logger::AppLogger;
use crate::paths::{cache_dir, modstudio_data_dir};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CacheKind {
    Runtime,
    Translation,
    Image,
}

impl CacheKind {
    /// 与原版设置页清除缓存对话框一致的展示顺序。
    pub const ALL: [Self; 3] = [Self::Runtime, Self::Translation, Self::Image];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Runtime => "运行数据",
            Self::Translation => "翻译缓存",
            Self::Image => "图片缓存",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CacheSizes {
    pub runtime_bytes: u64,
    pub translation_bytes: u64,
    pub image_bytes: u64,
}

impl CacheSizes {
    pub const fn get(self, kind: CacheKind) -> u64 {
        match kind {
            CacheKind::Runtime => self.runtime_bytes,
            CacheKind::Translation => self.translation_bytes,
            CacheKind::Image => self.image_bytes,
        }
    }

    pub const fn total(self) -> u64 {
        self.runtime_bytes
            .saturating_add(self.translation_bytes)
            .saturating_add(self.image_bytes)
    }
}

/// 按类别执行缓存清理后的汇总报告。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClearCacheReport {
    pub cleared: Vec<CacheKind>,
    pub failures: Vec<String>,
}

impl ClearCacheReport {
    pub fn error_message(&self) -> Option<String> {
        if self.failures.is_empty() {
            None
        } else {
            Some(self.failures.join("；"))
        }
    }
}

fn runtime_cache_path(data_root: &Path) -> PathBuf {
    data_root.join("gamebanana-download-marks.json")
}

fn translation_cache_dir(cache_root: &Path) -> PathBuf {
    cache_root.join("gamebanana-translations")
}

fn image_cache_dir(cache_root: &Path) -> PathBuf {
    cache_root.join("gamebanana-images")
}

/// 严格匹配原版翻译缓存文件名：`^[a-f0-9]{64}\.json(?:\.[a-f0-9-]{36}\.tmp)?$`。
fn is_translation_cache_file_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    if bytes.len() < 69 {
        return false;
    }
    if !bytes[..64]
        .iter()
        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b))
    {
        return false;
    }
    let rest = &name[64..];
    if rest == ".json" {
        return true;
    }
    let Some(middle) = rest
        .strip_prefix(".json.")
        .and_then(|s| s.strip_suffix(".tmp"))
    else {
        return false;
    };
    middle.len() == 36
        && middle
            .as_bytes()
            .iter()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b) || *b == b'-')
}

fn list_translation_cache_paths(dir: &Path) -> Result<Vec<PathBuf>> {
    let meta = match fs::symlink_metadata(dir) {
        Ok(meta) => meta,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(err).context("读取翻译缓存目录状态失败"),
    };
    if !meta.is_dir() {
        bail!("翻译缓存路径不是普通目录。");
    }
    let mut paths = Vec::new();
    for entry in fs::read_dir(dir).context("遍历翻译缓存目录失败")? {
        let entry = entry.context("读取翻译缓存目录条目失败")?;
        if let Some(name) = entry.file_name().to_str()
            && is_translation_cache_file_name(name)
        {
            paths.push(entry.path());
        }
    }
    Ok(paths)
}

fn measure_runtime_cache(data_root: &Path) -> Result<u64> {
    let path = runtime_cache_path(data_root);
    match fs::symlink_metadata(&path) {
        Ok(meta) => Ok(if meta.is_file() { meta.len() } else { 0 }),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(0),
        Err(err) => Err(err).context("读取 GameBanana 下载标记缓存大小失败"),
    }
}

fn measure_translation_cache(cache_root: &Path) -> Result<u64> {
    let dir = translation_cache_dir(cache_root);
    let mut total = 0u64;
    for path in list_translation_cache_paths(&dir)? {
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_file() => total = total.saturating_add(meta.len()),
            Ok(_) => {}
            Err(err) if err.kind() == ErrorKind::NotFound => {}
            Err(err) => return Err(err).context("读取翻译缓存文件大小失败"),
        }
    }
    Ok(total)
}

fn measure_image_cache(cache_root: &Path) -> Result<u64> {
    let dir = image_cache_dir(cache_root);
    let meta = match fs::symlink_metadata(&dir) {
        Ok(meta) => meta,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(0),
        Err(err) => return Err(err).context("读取图片缓存目录状态失败"),
    };
    if !meta.is_dir() {
        bail!("图片缓存路径不是普通目录。");
    }

    let mut total = 0u64;
    let mut stack = vec![dir];
    while let Some(current) = stack.pop() {
        for entry in fs::read_dir(&current).context("遍历图片缓存目录失败")? {
            let entry = entry.context("读取图片缓存条目失败")?;
            let path = entry.path();
            match fs::symlink_metadata(&path) {
                Ok(entry_meta) if entry_meta.is_dir() => stack.push(path),
                Ok(entry_meta) if entry_meta.is_file() => {
                    total = total.saturating_add(entry_meta.len());
                }
                Ok(_) => {}
                Err(err) if err.kind() == ErrorKind::NotFound => {}
                Err(err) => return Err(err).context("读取图片缓存文件大小失败"),
            }
        }
    }
    Ok(total)
}

fn clear_runtime_cache(data_root: &Path) -> Result<()> {
    let path = runtime_cache_path(data_root);
    match fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err).context("清除 GameBanana 下载标记缓存失败"),
    }
}

fn clear_translation_cache(cache_root: &Path) -> Result<()> {
    let dir = translation_cache_dir(cache_root);
    for path in list_translation_cache_paths(&dir)? {
        match fs::remove_file(&path) {
            Ok(()) => {}
            Err(err) if err.kind() == ErrorKind::NotFound => {}
            Err(err) => return Err(err).context("清除 GameBanana 翻译缓存失败"),
        }
    }
    Ok(())
}

fn clear_image_cache(cache_root: &Path) -> Result<()> {
    let dir = image_cache_dir(cache_root);
    let meta = match fs::symlink_metadata(&dir) {
        Ok(meta) => meta,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err).context("读取图片缓存目录状态失败"),
    };
    if !meta.is_dir() {
        bail!("图片缓存路径不是普通目录。");
    }

    for entry in fs::read_dir(&dir).context("遍历图片缓存目录失败")? {
        let entry = entry.context("读取图片缓存条目失败")?;
        let path = entry.path();
        let entry_meta = match fs::symlink_metadata(&path) {
            Ok(meta) => meta,
            Err(err) if err.kind() == ErrorKind::NotFound => continue,
            Err(err) => return Err(err).context("读取图片缓存条目状态失败"),
        };
        let remove_res = if entry_meta.is_dir() {
            fs::remove_dir_all(&path)
        } else {
            fs::remove_file(&path)
        };
        if let Err(err) = remove_res
            && err.kind() != ErrorKind::NotFound
        {
            return Err(err).context("清除图片缓存文件失败");
        }
    }
    Ok(())
}

fn measure_cache_sizes_in(cache_root: &Path, data_root: &Path) -> Result<CacheSizes> {
    let runtime_bytes = measure_runtime_cache(data_root)?;
    let translation_bytes = measure_translation_cache(cache_root)?;
    let image_bytes = measure_image_cache(cache_root)?;
    Ok(CacheSizes {
        runtime_bytes,
        translation_bytes,
        image_bytes,
    })
}

fn clear_cache_in(
    kinds: &[CacheKind],
    cache_root: &Path,
    data_root: &Path,
) -> Result<ClearCacheReport> {
    if kinds.is_empty() {
        bail!("请选择有效的缓存清理项目。");
    }

    let mut unique = Vec::with_capacity(kinds.len());
    for &kind in kinds {
        if !unique.contains(&kind) {
            unique.push(kind);
        }
    }

    let mut report = ClearCacheReport::default();
    for kind in unique {
        let res = match kind {
            CacheKind::Runtime => clear_runtime_cache(data_root),
            CacheKind::Translation => clear_translation_cache(cache_root),
            CacheKind::Image => clear_image_cache(cache_root),
        };
        match res {
            Ok(()) => {
                AppLogger::global().info(format!("已清理应用缓存中的{}。", kind.label()));
                report.cleared.push(kind);
            }
            Err(error) => {
                let message = format!("{}：{error:#}", kind.label());
                AppLogger::global().error(format!("清理应用缓存失败：{message}"));
                report.failures.push(message);
            }
        }
    }
    Ok(report)
}

/// 统计运行数据、翻译缓存与图片缓存的当前磁盘占用。
pub fn measure_cache_sizes() -> Result<CacheSizes> {
    measure_cache_sizes_in(&cache_dir(), &modstudio_data_dir()).inspect_err(|error| {
        AppLogger::global().warning(format!("读取应用缓存大小失败：{error:#}"));
    })
}

/// 按所选类别逐项清理缓存；单项失败不中断其余类别，全部结果汇总在 `ClearCacheReport` 中返回。
pub fn clear_cache(kinds: &[CacheKind]) -> Result<ClearCacheReport> {
    clear_cache_in(kinds, &cache_dir(), &modstudio_data_dir())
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_root(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "modstudio-cache-test-{tag}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("create temp test dir");
        dir
    }

    #[test]
    fn validates_translation_cache_file_names() {
        let hex64 = "0123456789abcdef".repeat(4);
        assert!(is_translation_cache_file_name(&format!("{hex64}.json")));
        assert!(is_translation_cache_file_name(&format!(
            "{hex64}.json.12345678-1234-5678-9abc-def012345678.tmp"
        )));
        assert!(!is_translation_cache_file_name(&format!(
            "{}.json",
            hex64.to_ascii_uppercase()
        )));
        assert!(!is_translation_cache_file_name("short.json"));
        assert!(!is_translation_cache_file_name("notes.txt"));
        assert!(!is_translation_cache_file_name(&format!(
            "{hex64}.json.bad.tmp"
        )));
    }

    #[test]
    fn measures_and_clears_selected_kinds_only() {
        let root = unique_temp_root("selective");
        let cache_root = root.join("cache");
        let data_root = root.join("data");
        fs::create_dir_all(cache_root.join("gamebanana-translations")).unwrap();
        fs::create_dir_all(cache_root.join("gamebanana-images")).unwrap();
        fs::create_dir_all(cache_root.join("assets")).unwrap();
        fs::create_dir_all(data_root.join("webview2")).unwrap();

        let runtime_file = data_root.join("gamebanana-download-marks.json");
        fs::write(&runtime_file, b"{\"1\":\"2\"}").unwrap();

        let hex64 = "a".repeat(64);
        let trans_file = cache_root
            .join("gamebanana-translations")
            .join(format!("{hex64}.json"));
        let unrelated_trans = cache_root
            .join("gamebanana-translations")
            .join("keep-me.txt");
        fs::write(&trans_file, vec![b't'; 128]).unwrap();
        fs::write(&unrelated_trans, vec![b'x'; 64]).unwrap();

        let img_file = cache_root.join("gamebanana-images").join("preview.jpg");
        fs::write(&img_file, vec![b'i'; 256]).unwrap();

        let snapshot_file = cache_root.join("assets").join("keep.snapshot.json");
        let webview_file = data_root.join("webview2").join("Cookies");
        fs::write(&snapshot_file, vec![b's'; 512]).unwrap();
        fs::write(&webview_file, vec![b'w'; 512]).unwrap();

        let sizes = measure_cache_sizes_in(&cache_root, &data_root).unwrap();
        assert_eq!(sizes.runtime_bytes, 9);
        assert_eq!(sizes.translation_bytes, 128);
        assert_eq!(sizes.image_bytes, 256);

        let report = clear_cache_in(
            &[CacheKind::Image, CacheKind::Image],
            &cache_root,
            &data_root,
        )
        .unwrap();
        assert_eq!(report.cleared, vec![CacheKind::Image]);
        assert!(report.failures.is_empty());
        assert!(!img_file.exists());
        assert!(runtime_file.exists());
        assert!(trans_file.exists());

        let report = clear_cache_in(
            &[CacheKind::Runtime, CacheKind::Translation],
            &cache_root,
            &data_root,
        )
        .unwrap();
        assert_eq!(
            report.cleared,
            vec![CacheKind::Runtime, CacheKind::Translation]
        );
        assert!(report.failures.is_empty());
        assert!(!runtime_file.exists());
        assert!(!trans_file.exists());
        assert!(unrelated_trans.exists());
        assert!(snapshot_file.exists());
        assert!(webview_file.exists());

        let after = measure_cache_sizes_in(&cache_root, &data_root).unwrap();
        assert_eq!(after, CacheSizes::default());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn rejects_empty_selection_and_continues_on_partial_failure() {
        let root = unique_temp_root("partial");
        let cache_root = root.join("cache");
        let data_root = root.join("data");
        fs::create_dir_all(&cache_root).unwrap();
        fs::create_dir_all(&data_root).unwrap();

        assert!(clear_cache_in(&[], &cache_root, &data_root).is_err());

        // 让翻译缓存路径成为普通文件以模拟异常目录状态，同时图片缓存正常可清理。
        fs::write(cache_root.join("gamebanana-translations"), b"not-a-dir").unwrap();
        fs::create_dir_all(cache_root.join("gamebanana-images")).unwrap();
        let img_file = cache_root.join("gamebanana-images").join("a.png");
        fs::write(&img_file, b"png").unwrap();

        assert!(measure_cache_sizes_in(&cache_root, &data_root).is_err());

        let report = clear_cache_in(
            &[CacheKind::Translation, CacheKind::Image],
            &cache_root,
            &data_root,
        )
        .unwrap();
        assert_eq!(report.cleared, vec![CacheKind::Image]);
        assert_eq!(report.failures.len(), 1);
        assert!(report.failures[0].starts_with("翻译缓存："));
        assert!(!img_file.exists());

        let _ = fs::remove_dir_all(&root);
    }
}
