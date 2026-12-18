//! 窗口位置、尺寸与最大化状态持久化（独立保存于 ~/.mod_studio/window-state.json）。

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::logger::AppLogger;
use crate::paths::config_root;

pub const DEFAULT_WINDOW_WIDTH: f32 = 1315.0;
pub const DEFAULT_WINDOW_HEIGHT: f32 = 1000.0;
pub const MIN_WINDOW_WIDTH: f32 = 940.0;
pub const MIN_WINDOW_HEIGHT: f32 = 600.0;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WindowPosition {
    pub display: [u8; 16],
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SavedWindowState {
    #[serde(default)]
    pub position: Option<WindowPosition>,
    pub width: f32,
    pub height: f32,
    pub maximized: bool,
}

impl Default for SavedWindowState {
    fn default() -> Self {
        Self {
            position: None,
            width: DEFAULT_WINDOW_WIDTH,
            height: DEFAULT_WINDOW_HEIGHT,
            maximized: false,
        }
    }
}

fn state_path() -> PathBuf {
    config_root().join("window-state.json")
}

pub fn load_window_state() -> SavedWindowState {
    let path = state_path();
    let Ok(raw) = fs::read_to_string(&path) else {
        return SavedWindowState::default();
    };
    let Ok(mut state) = serde_json::from_str::<SavedWindowState>(&raw) else {
        return SavedWindowState::default();
    };
    if !state.width.is_finite() || state.width < MIN_WINDOW_WIDTH || state.width > 7680.0 {
        state.width = DEFAULT_WINDOW_WIDTH;
    }
    if !state.height.is_finite() || state.height < MIN_WINDOW_HEIGHT || state.height > 4320.0 {
        state.height = DEFAULT_WINDOW_HEIGHT;
    }
    state
}

pub fn save_window_state(state: SavedWindowState) {
    let path = state_path();
    let tmp = path.with_extension(format!("json.{}.tmp", std::process::id()));
    let write = || -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&tmp, serde_json::to_vec_pretty(&state)?)?;
        fs::rename(&tmp, &path)
    };
    let mut delays = [8, 16].into_iter();
    while let Err(error) = write() {
        let _ = fs::remove_file(&tmp);
        let retryable = matches!(
            error.kind(),
            std::io::ErrorKind::Interrupted | std::io::ErrorKind::WouldBlock | std::io::ErrorKind::PermissionDenied
        ) || matches!(error.raw_os_error(), Some(32 | 33));
        let Some(delay) = delays.next().filter(|_| retryable) else {
            AppLogger::global().error(format!("保存窗口状态失败：{}，{error}", path.display()));
            break;
        };
        AppLogger::global().warning("窗口状态文件暂时被占用，正在重试保存。");
        std::thread::sleep(std::time::Duration::from_millis(delay));
    }
}
