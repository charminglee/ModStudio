//! GameBanana 模组上次下载文件标记持久化（与原版 `gamebanana-download-marks.json` 语义完全一致）。

use std::collections::HashMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use modstudio_core::logger::AppLogger;
use serde_json::Value;
use uuid::Uuid;

fn marks_path(data_root: &Path) -> PathBuf {
    data_root.join("gamebanana-download-marks.json")
}

fn load_download_marks_in(data_root: &Path) -> Result<HashMap<u64, String>> {
    let path = marks_path(data_root);
    let raw = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(HashMap::new()),
        Err(err) => return Err(err).context("读取 GameBanana 下载标记缓存失败"),
    };
    let parsed: Value = serde_json::from_str(&raw).context("解析 GameBanana 下载标记缓存失败")?;
    let map = parsed.as_object().context("模组文件标记格式无效。")?;
    let mut marks = HashMap::with_capacity(map.len());
    for (key, value) in map {
        if key.starts_with('0') || !key.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let Ok(mod_id) = key.parse::<u64>() else {
            continue;
        };
        if mod_id == 0 {
            continue;
        }
        if let Some(file_id) = value.as_str()
            && !file_id.is_empty()
        {
            marks.insert(mod_id, file_id.to_string());
        }
    }
    Ok(marks)
}

fn record_download_mark_in(
    data_root: &Path,
    mod_id: u64,
    file_id: &str,
) -> Result<HashMap<u64, String>> {
    if mod_id == 0 || file_id.trim().is_empty() {
        bail!("模组或文件标识无效。");
    }
    let path = marks_path(data_root);
    // 多个下载可同时完成，读旧值和替换文件必须串行。
    static WRITE: Mutex<()> = Mutex::new(());
    let _guard = WRITE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut marks = load_download_marks_in(data_root)?;
    marks.insert(mod_id, file_id.to_string());

    let serialized_map: serde_json::Map<String, Value> = marks
        .iter()
        .map(|(k, v)| (k.to_string(), Value::String(v.clone())))
        .collect();
    let payload =
        serde_json::to_string(&Value::Object(serialized_map)).context("序列化下载标记失败")?;

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).context("创建下载标记缓存目录失败")?;
    }
    let tmp = path.with_extension(format!("json.{}.tmp", Uuid::new_v4()));
    if let Err(err) = fs::write(&tmp, payload.as_bytes()) {
        let _ = fs::remove_file(&tmp);
        AppLogger::global().warning(format!("写入 GameBanana 下载标记临时文件失败：{err}"));
        return Err(err).context("写入下载标记临时文件失败");
    }

    let mut last_err = None;
    for attempt in 0..3 {
        match fs::rename(&tmp, &path) {
            Ok(()) => {
                last_err = None;
                break;
            }
            Err(err) => {
                last_err = Some(err);
                if attempt < 2 {
                    thread::sleep(Duration::from_millis(25 * (attempt as u64 + 1)));
                }
            }
        }
    }
    if let Some(err) = last_err {
        let _ = fs::remove_file(&tmp);
        AppLogger::global().warning(format!("保存 GameBanana 下载标记缓存失败：{err}"));
        return Err(err).context("保存 GameBanana 下载标记缓存失败");
    }
    Ok(marks)
}

/// 读取已记录的 GameBanana 模组上次下载文件映射（`mod_id -> file_id`）。
pub fn load_download_marks(root: &Path) -> HashMap<u64, String> {
    load_download_marks_in(root).unwrap_or_else(|error| {
        AppLogger::global().warning(format!("{error:#}"));
        HashMap::new()
    })
}

/// 原子记录指定 GameBanana 模组最新下载的文件 ID，并返回更新后的完整映射。
pub fn record_download_mark(
    root: &Path,
    mod_id: u64,
    file_id: &str,
) -> Result<HashMap<u64, String>> {
    record_download_mark_in(root, mod_id, file_id)
}

#[cfg(test)]
#[path = "tests/download_marks.rs"]
mod tests;
