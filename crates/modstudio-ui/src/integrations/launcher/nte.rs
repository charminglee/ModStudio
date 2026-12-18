use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{Result, ensure};
use windows::Win32::Foundation::{LPARAM, RECT};
use windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetClientRect, IsWindowVisible, SW_HIDE, ShowWindowAsync};
use windows::core::w;

use super::{
    ALREADY_RUNNING, BAD_LAYOUT, BLOCKED, GameLauncher, LOG_UNAVAILABLE, Launcher, NO_GAME, NOT_READY, PATH_MISMATCH,
    PROMPT, STILL_VISIBLE, WINDOW_CHANGED,
};

pub(super) fn closed() -> bool {
    Launcher::find_nte().is_err()
}

impl Launcher {
    fn find_nte() -> Result<Self> {
        let hwnd = unsafe { FindWindowW(None, w!("异环启动器")) }?;
        let launcher = Self::from_window(hwnd)?;
        ensure!(
            launcher
                .path
                .to_string_lossy()
                .to_ascii_lowercase()
                .ends_with(r"\ntelauncher\ntegame.exe"),
            "异环启动器窗口所属程序不匹配。"
        );
        Ok(launcher)
    }

    fn log_tail(&self, from: u64) -> Result<(String, u64)> {
        let mut file = File::open(self.path.with_file_name(r"UserData\Log\NTEGame.log"))?;
        let len = file.metadata()?.len();
        let offset = len.saturating_sub(128 * 1024).max(if from <= len { from } else { 0 });
        file.seek(SeekFrom::Start(offset))?;
        let mut buf = Vec::new();
        file.take(len - offset).read_to_end(&mut buf)?;
        Ok((String::from_utf8_lossy(&buf).into_owned(), len))
    }

    fn prepare(&self) -> Result<(LPARAM, u64), u32> {
        if !self.still_current() {
            return Err(WINDOW_CHANGED);
        }
        let state = self.log_tail(0);
        if state.as_ref().is_ok_and(|(log, _)| prompt_pending(log, self.thread)) {
            return Err(PROMPT);
        }
        if !unsafe { IsWindowEnabled(self.hwnd).as_bool() } {
            return Err(BLOCKED);
        }
        if unsafe { IsWindowVisible(self.hwnd).as_bool() } {
            unsafe {
                let _ = ShowWindowAsync(self.hwnd, SW_HIDE);
            }
            return Err(STILL_VISIBLE);
        }
        let mut rect = RECT::default();
        unsafe { GetClientRect(self.hwnd, &mut rect) }.map_err(|_| BAD_LAYOUT)?;
        let point = button_point(rect.right, rect.bottom).ok_or(BAD_LAYOUT)?;
        let (log, offset) = state.map_err(|_| LOG_UNAVAILABLE)?;
        if !ready_from_log(&log, self.thread) {
            return Err(NOT_READY);
        }
        Ok((point, offset))
    }

    fn click_nte(&self) -> Result<(), u32> {
        let result = self.click_once();
        if result == Err(PROMPT) {
            self.restore();
        }
        result
    }

    fn click_once(&self) -> Result<(), u32> {
        let start = Instant::now();
        let mut stable = None;
        let (point, offset) = loop {
            match self.prepare() {
                Ok((point, offset)) => {
                    let (previous, since) = stable.get_or_insert((point, Instant::now()));
                    if *previous != point {
                        stable = None;
                    } else if since.elapsed() >= Duration::from_millis(500) {
                        break (point, offset);
                    }
                },
                Err(code) if matches!(code, WINDOW_CHANGED | PROMPT) || start.elapsed() >= Duration::from_secs(60) => {
                    return Err(code);
                },
                Err(_) => stable = None,
            }
            if start.elapsed() >= Duration::from_secs(60) {
                return Err(NOT_READY);
            }
            sleep(if start.elapsed() < Duration::from_secs(3) {
                Duration::from_millis(10)
            } else {
                Duration::from_millis(100)
            });
        };
        if GameLauncher::Nte.game_running() {
            return Err(ALREADY_RUNNING);
        }
        self.post_click(point)?;
        // Qt 把确认框绘制在主窗口内。只在本次点击触发提示时恢复窗口，交给用户处理。
        let deadline = Instant::now() + Duration::from_secs(15);
        while Instant::now() < deadline {
            if GameLauncher::Nte.game_running() {
                return Ok(());
            }
            if !self.still_current() {
                return Err(WINDOW_CHANGED);
            }
            if let Ok((log, _)) = self.log_tail(offset)
                && prompt_pending(&log, self.thread)
            {
                return Err(PROMPT);
            }
            sleep(Duration::from_millis(150));
        }
        Err(NO_GAME)
    }
}

fn prompt_pending(log: &str, thread: u32) -> bool {
    let tag = format!("[{thread}]:");
    for line in log.lines().rev().filter(|line| line.contains(&tag)) {
        if line.contains("[GameClientAgent::launchGame]")
            || line.contains("[GameClientAgent::onGameElementUpdateFinished]")
            || line.contains("[QGameCoverWndController::onClose]")
            || line.contains("[GameCustomMessageBoxController::onClose]")
        {
            return false;
        }
        if line.contains("[GameCustomMessageBoxController::showMessageBox]") {
            return true;
        }
    }
    false
}

// 更新完成和游戏退出后，启动器分别记录版本比对结果和资源就绪通知。
fn ready_from_log(log: &str, thread: u32) -> bool {
    let tag = format!("[{thread}]: [DEBUG] [GameClientAgent::");
    let events = log
        .lines()
        .rev()
        .filter_map(|line| line.split_once(&tag).map(|(_, event)| event));
    // 当前画质就绪后，启动器还会查询其他画质包的版本。
    let active = events.clone().find_map(|event| {
        let (name, rest) = event.split_once(']')?;
        if !matches!(name, "onGameElementUpdateFinished" | "setStatus") {
            return None;
        }
        rest.rsplit_once('[')?.1.split_once(']').map(|(pack, _)| pack)
    });
    let mut versions_match = false;
    for event in events {
        if let Some(rest) = event.strip_prefix("patcherVersionInfoGetted]") {
            let Some((pack, versions)) = rest.trim_start().strip_prefix('[').and_then(|s| s.split_once(']')) else {
                return false;
            };
            if active.is_some_and(|active| active != pack) {
                continue;
            }
            if !versions.split_once("-->").is_some_and(|(local, remote)| {
                let version = local.trim();
                version.split('.').count() >= 3
                    && version.split('.').all(|n| n.parse::<u32>().is_ok())
                    && version == remote.trim()
            }) {
                return false;
            }
            versions_match = true;
            continue;
        }
        if event.starts_with("onGameElementUpdateFinished]") {
            return event.contains("all ready, wait for start game");
        }
        if event.starts_with("setStatus]") {
            // 更新完成后可能只有版本复核。冷启动的初次版本比对之后仍有本地资源检查。
            return versions_match && event.trim_end().ends_with("status 20 --> 7");
        }
        if event.starts_with("launchGame]")
            || event.starts_with("setGameRunning]")
            || event.starts_with("onBeginCheckGameResVersion]")
            || event.starts_with("_setWorkingStatus]") && !event.trim_end().ends_with("-- > 0")
        {
            return false;
        }
    }
    false
}

fn button_point(width: i32, height: i32) -> Option<LPARAM> {
    if !(960..=3840).contains(&width) || !(540..=2160).contains(&height) || (width * 9 - height * 16).abs() > 16 {
        return None;
    }
    let x = width * 1120 / 1280;
    let y = height * 636 / 720;
    Some(LPARAM(((y << 16) | x) as isize))
}

pub(super) fn wait_and_click(expected: &str) -> u32 {
    let deadline = Instant::now() + Duration::from_secs(20);
    while Instant::now() < deadline {
        if let Ok(target) = Launcher::find_nte() {
            if !target.path.to_string_lossy().eq_ignore_ascii_case(expected) {
                return PATH_MISMATCH;
            }
            return target.click_nte().err().unwrap_or(0);
        }
        sleep(Duration::from_millis(10));
    }
    WINDOW_CHANGED
}

#[cfg(test)]
#[path = "../../tests/integrations/launcher/nte.rs"]
mod tests;
