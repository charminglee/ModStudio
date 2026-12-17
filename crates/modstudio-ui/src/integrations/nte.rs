use std::ffi::OsString;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::os::windows::ffi::OsStringExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use modstudio_core::logger::AppLogger;
use modstudio_mods::operations::find_running_process;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, RECT, WAIT_OBJECT_0, WPARAM};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::Threading::{
    GetExitCodeProcess, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    WaitForSingleObject,
};
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext};
use windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
use windows::Win32::UI::Shell::{
    IsUserAnAdmin, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetClientRect, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, SW_HIDE, SW_SHOWNORMAL,
    ShowWindowAsync, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
};
use windows::core::{HSTRING, PCWSTR, PWSTR, w};

const CLICK_ARG: &str = "--nte-click-start";

pub(crate) fn supports(game_id: &str, launcher: &Path) -> bool {
    game_id == "nte"
        && launcher
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("NTELauncher.exe"))
}

fn game_running() -> bool {
    find_running_process(|name| name.eq_ignore_ascii_case("HTGame.exe")).is_some()
}

struct Launcher {
    hwnd: HWND,
    pid: u32,
    thread: u32,
    path: PathBuf,
}

impl Launcher {
    fn find() -> Result<Self> {
        let hwnd = unsafe { FindWindowW(None, w!("异环启动器")) }?;
        let mut pid = 0;
        let thread = unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        ensure!(thread != 0, "异环启动器窗口已关闭。");
        let mut buf = vec![0; 32768];
        let mut len = buf.len() as u32;
        unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)?;
            let result = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len);
            let _ = CloseHandle(process);
            result?;
        }
        let path = PathBuf::from(OsString::from_wide(&buf[..len as usize]));
        ensure!(
            path.to_string_lossy()
                .to_ascii_lowercase()
                .ends_with(r"\ntelauncher\ntegame.exe"),
            "异环启动器窗口所属程序不匹配。"
        );
        Ok(Self {
            hwnd: hwnd,
            pid: pid,
            thread: thread,
            path: path,
        })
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

    fn still_current(&self) -> bool {
        let mut pid = 0;
        let thread = unsafe { GetWindowThreadProcessId(self.hwnd, Some(&mut pid)) };
        pid == self.pid && thread == self.thread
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

    fn click(&self) -> Result<(), u32> {
        let result = self.click_once();
        if result == Err(PROMPT) && self.still_current() {
            unsafe {
                let _ = ShowWindowAsync(self.hwnd, SW_SHOWNORMAL);
            }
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
        if game_running() {
            return Err(ALREADY_RUNNING);
        }
        // 只重试点击前的检查，按下后不再重发。
        for (message, buttons) in [(WM_MOUSEMOVE, 0), (WM_LBUTTONDOWN, 1), (WM_LBUTTONUP, 0)] {
            unsafe { PostMessageW(Some(self.hwnd), message, WPARAM(buttons), point) }.map_err(|_| SEND_FAILED)?;
            if message != WM_LBUTTONUP {
                sleep(Duration::from_millis(55));
            }
        }
        // Qt 把确认框绘制在主窗口内。只在本次点击触发提示时恢复窗口，交给用户处理。
        let deadline = Instant::now() + Duration::from_secs(15);
        while Instant::now() < deadline {
            if game_running() {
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

// 提权助手通过退出码把具体失败阶段传回主进程。
const WINDOW_CHANGED: u32 = 2;
const BLOCKED: u32 = 3;
const STILL_VISIBLE: u32 = 4;
const BAD_LAYOUT: u32 = 5;
const LOG_UNAVAILABLE: u32 = 6;
const NOT_READY: u32 = 7;
const ALREADY_RUNNING: u32 = 8;
const SEND_FAILED: u32 = 9;
const PROMPT: u32 = 10;
const NO_GAME: u32 = 11;
const PATH_MISMATCH: u32 = 12;

fn click_result(code: u32) -> Result<()> {
    match code {
        0 => Ok(()),
        1 => bail!("未取得点击异环启动器所需的管理员权限。"),
        WINDOW_CHANGED => bail!("异环启动器窗口已关闭或更换。"),
        BLOCKED => bail!("异环启动器窗口不可用，请检查是否有待处理的弹窗。"),
        STILL_VISIBLE => bail!("无法隐藏异环启动器窗口，已取消点击。"),
        BAD_LAYOUT => bail!("异环启动器窗口尺寸异常，无法定位“开始游戏”。"),
        LOG_UNAVAILABLE => bail!("无法读取异环启动器的就绪状态。"),
        NOT_READY => bail!("异环启动器的资源检查尚未完成。"),
        ALREADY_RUNNING => bail!("异环已经在运行。"),
        SEND_FAILED => bail!("向异环启动器发送点击消息失败。"),
        NO_GAME => bail!("已点击“开始游戏”，但官方启动器没有创建游戏进程。"),
        PATH_MISMATCH => bail!("正在运行的异环启动器与当前配置的路径不一致。"),
        _ => bail!("异环启动辅助进程意外退出，退出码为 {code}。"),
    }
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

fn wait_and_click(expected: &str) -> u32 {
    let deadline = Instant::now() + Duration::from_secs(20);
    while Instant::now() < deadline {
        if let Ok(target) = Launcher::find() {
            if !target.path.to_string_lossy().eq_ignore_ascii_case(expected) {
                return PATH_MISMATCH;
            }
            return target.click().err().unwrap_or(0);
        }
        sleep(Duration::from_millis(10));
    }
    WINDOW_CHANGED
}

/// 提权助手只匹配官方窗口和进程路径。外部程序始终由普通权限的主进程启动。
pub fn run_nte_click_helper() -> Option<i32> {
    let mut args = std::env::args_os().skip(1);
    if args.next()? != CLICK_ARG {
        return None;
    }
    let Some(expected) = args.next().and_then(|path| path.into_string().ok()) else {
        return Some(1);
    };
    if args.next().is_some()
        || !expected.to_ascii_lowercase().ends_with(r"\ntelauncher\ntegame.exe")
        || !unsafe { IsUserAnAdmin().as_bool() }
    {
        return Some(1);
    }
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    Some(wait_and_click(&expected) as i32)
}

fn execute_hidden(info: &mut SHELLEXECUTEINFOW) -> windows::core::Result<()> {
    info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
    info.fMask |= SEE_MASK_NOASYNC;
    info.nShow = SW_HIDE.0;
    unsafe {
        let initialized = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let result = ShellExecuteExW(info);
        if initialized {
            CoUninitialize();
        }
        result
    }
}

fn start_helper(expected: &str) -> Result<OwnedHandle> {
    let exe = HSTRING::from(std::env::current_exe()?.as_os_str());
    let args = HSTRING::from(format!("{CLICK_ARG} \"{expected}\""));
    let mut info = SHELLEXECUTEINFOW {
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(exe.as_ptr()),
        lpParameters: PCWSTR(args.as_ptr()),
        ..Default::default()
    };
    execute_hidden(&mut info).context("未取得点击异环启动器所需的管理员权限")?;
    ensure!(!info.hProcess.is_invalid(), "无法获取异环启动辅助进程。");
    Ok(unsafe { OwnedHandle::from_raw_handle(info.hProcess.0) })
}

pub(crate) fn launch(launcher: &Path) -> Result<()> {
    ensure!(!game_running(), "异环已经在运行。");
    let dir = launcher.parent().context("异环启动器路径无效。")?;
    let expected = dir
        .join(r"NTELauncher\NTEGame.exe")
        .to_string_lossy()
        .replace('/', "\\");
    let running = find_running_process(|name| {
        name.eq_ignore_ascii_case("NTEGame.exe") || name.eq_ignore_ascii_case("NTELauncher.exe")
    });
    // 冷启动时先让助手等候窗口，避免等资源检查结束才开始隐藏。
    let helper = if unsafe { IsUserAnAdmin().as_bool() } {
        None
    } else {
        AppLogger::global().info("正在申请临时权限以点击异环启动器的“开始游戏”。");
        Some(start_helper(&expected)?)
    };
    if running.is_none() {
        AppLogger::global().info("正在后台启动异环官方启动器。");
        let startup = dir.join(r"NTELauncher\NTELauncher.exe");
        let entry = if startup.is_file() { startup.as_path() } else { launcher };
        let exe = HSTRING::from(entry.to_string_lossy().replace('/', "\\"));
        let cwd = HSTRING::from(entry.parent().unwrap_or(dir).to_string_lossy().replace('/', "\\"));
        execute_hidden(&mut SHELLEXECUTEINFOW {
            lpVerb: w!("open"),
            lpFile: PCWSTR(exe.as_ptr()),
            lpDirectory: PCWSTR(cwd.as_ptr()),
            lpParameters: w!("/autorun"),
            ..Default::default()
        })
        .context("无法在后台打开异环启动器")?;
    }
    AppLogger::global().info("正在等待异环启动器完成资源检查并启动游戏。");
    let code = if let Some(helper) = helper {
        let process = HANDLE(helper.as_raw_handle());
        let mut code = 1;
        unsafe {
            ensure!(
                WaitForSingleObject(process, 100_000) == WAIT_OBJECT_0,
                "等待异环启动辅助进程超时。"
            );
            GetExitCodeProcess(process, &mut code).context("无法取得异环启动辅助进程结果")?;
        }
        code
    } else {
        wait_and_click(&expected)
    };
    if code == PROMPT {
        AppLogger::global().warning("异环官方启动器需要确认，请处理弹窗。");
        let deadline = Instant::now() + Duration::from_secs(300);
        while !game_running() {
            if Instant::now() >= deadline || Launcher::find().is_err() {
                bail!("官方启动器提示尚未处理或已取消，未检测到异环游戏进程。");
            }
            sleep(Duration::from_millis(400));
        }
    } else {
        click_result(code)?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/integrations/nte.rs"]
mod tests;
