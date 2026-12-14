//! 窗口尺寸与最大化状态持久化（独立保存于 ~/.ntemm/modstudio/window-state.json）。

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::paths::modstudio_data_dir;

pub const DEFAULT_WINDOW_WIDTH: f32 = 1315.0;
pub const DEFAULT_WINDOW_HEIGHT: f32 = 1000.0;
pub const MIN_WINDOW_WIDTH: f32 = 940.0;
pub const MIN_WINDOW_HEIGHT: f32 = 600.0;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SavedWindowState {
    pub width: f32,
    pub height: f32,
    pub maximized: bool,
}

impl Default for SavedWindowState {
    fn default() -> Self {
        Self {
            width: DEFAULT_WINDOW_WIDTH,
            height: DEFAULT_WINDOW_HEIGHT,
            maximized: false,
        }
    }
}

fn state_path() -> PathBuf {
    modstudio_data_dir().join("window-state.json")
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
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(&state) {
        let tmp = path.with_extension(format!("json.{}.tmp", std::process::id()));
        if fs::write(&tmp, json).is_ok() {
            let _ = fs::rename(&tmp, &path);
        }
    }
}
