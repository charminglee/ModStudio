use std::collections::HashMap;
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::Path;
use std::sync::Mutex;
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result};
use tempfile::NamedTempFile;

const FILE_NAME: &str = "gamebanana-view-marks.json";

pub fn load_view_marks(root: &Path) -> Result<HashMap<u64, u64>> {
    match fs::read(root.join(FILE_NAME)) {
        Ok(bytes) => serde_json::from_slice(&bytes).context("解析 GameBanana 浏览记录失败"),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(HashMap::new()),
        Err(error) => Err(error).context("读取 GameBanana 浏览记录失败"),
    }
}

pub fn record_view(root: &Path, id: u64, revision: u64) -> Result<()> {
    // 快速划过多张卡片时，后台任务可能乱序执行。
    static WRITE: Mutex<()> = Mutex::new(());
    let _guard = WRITE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut marks = load_view_marks(root)?;
    if marks.get(&id).is_some_and(|&seen| seen >= revision) {
        return Ok(());
    }
    marks.insert(id, revision);
    fs::create_dir_all(root).context("创建浏览记录目录失败")?;
    let mut temp = NamedTempFile::new_in(root).context("创建浏览记录临时文件失败")?;
    temp.write_all(&serde_json::to_vec(&marks)?)
        .context("写入浏览记录临时文件失败")?;
    let path = root.join(FILE_NAME);
    let mut delays = [25, 50].into_iter();
    loop {
        match temp.persist(&path) {
            Ok(_) => return Ok(()),
            Err(error) => {
                let Some(delay) = delays.next() else {
                    return Err(error.error).context("替换浏览记录文件失败");
                };
                temp = error.file;
                thread::sleep(Duration::from_millis(delay));
            },
        }
    }
}

#[cfg(test)]
#[path = "tests/view_marks.rs"]
mod tests;
