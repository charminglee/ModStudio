use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use modstudio_core::logger::AppLogger;
use modstudio_mods::operations::find_running_process;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, WAIT_OBJECT_0, WPARAM};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::Threading::{
    GetExitCodeProcess, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    WaitForSingleObject,
};
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext};
use windows::Win32::UI::Shell::{
    IsUserAnAdmin, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowThreadProcessId, PostMessageW, SW_HIDE, SW_SHOWNORMAL, ShowWindowAsync, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE,
};
use windows::core::{HSTRING, PCWSTR, PWSTR, w};

mod nte;
mod sp;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GameLauncher {
    Nte,
    SilverPalace,
}

impl GameLauncher {
    pub(crate) fn detect(game_id: &str, path: &Path) -> Option<Self> {
        let name = path.file_name()?;
        match game_id {
            "nte" if name.eq_ignore_ascii_case("NTELauncher.exe") => Some(Self::Nte),
            "sp" if name.eq_ignore_ascii_case("Launcher.exe") && sp::installed(path) => Some(Self::SilverPalace),
            _ => None,
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Nte => "异环",
            Self::SilverPalace => "白银之城",
        }
    }

    fn helper_arg(self) -> &'static str {
        match self {
            Self::Nte => "--nte-click-start",
            Self::SilverPalace => "--sp-click-start",
        }
    }

    fn game_running(self) -> bool {
        let process = match self {
            Self::Nte => "HTGame.exe",
            Self::SilverPalace => "SilverPalaceClient-Win64-Shipping.exe",
        };
        find_running_process(|name| name.eq_ignore_ascii_case(process)).is_some()
    }

    fn wait_and_click(self, expected: &str) -> u32 {
        match self {
            Self::Nte => nte::wait_and_click(expected),
            Self::SilverPalace => sp::wait_and_click(expected),
        }
    }
}

struct Launcher {
    hwnd: HWND,
    pid: u32,
    thread: u32,
    path: PathBuf,
}

impl Launcher {
    fn from_window(hwnd: HWND) -> Result<Self> {
        let mut pid = 0;
        let thread = unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        ensure!(thread != 0, "启动器窗口已关闭。");
        let mut buf = vec![0; 32768];
        let mut len = buf.len() as u32;
        unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)?;
            let result = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len);
            let _ = CloseHandle(process);
            result?;
        }
        let path = PathBuf::from(OsString::from_wide(&buf[..len as usize]));
        Ok(Self {
            hwnd: hwnd,
            pid: pid,
            thread: thread,
            path: path,
        })
    }

    fn still_current(&self) -> bool {
        let mut pid = 0;
        let thread = unsafe { GetWindowThreadProcessId(self.hwnd, Some(&mut pid)) };
        pid == self.pid && thread == self.thread
    }

    fn restore(&self) {
        if self.still_current() {
            unsafe {
                let _ = ShowWindowAsync(self.hwnd, SW_SHOWNORMAL);
            }
        }
    }

    // 只重试点击前的检查，按下后不再重发。
    fn post_click(&self, point: LPARAM) -> Result<(), u32> {
        for (message, buttons) in [(WM_MOUSEMOVE, 0), (WM_LBUTTONDOWN, 1), (WM_LBUTTONUP, 0)] {
            if !self.still_current() {
                return Err(WINDOW_CHANGED);
            }
            unsafe { PostMessageW(Some(self.hwnd), message, WPARAM(buttons), point) }.map_err(|_| SEND_FAILED)?;
            if message != WM_LBUTTONUP {
                sleep(Duration::from_millis(55));
            }
        }
        Ok(())
    }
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
const BUTTON_UNAVAILABLE: u32 = 13;

fn click_result(name: &str, code: u32) -> Result<()> {
    match code {
        0 => Ok(()),
        1 => bail!("未取得点击{name}启动器所需的管理员权限。"),
        WINDOW_CHANGED => bail!("{name}启动器窗口已关闭或更换。"),
        BLOCKED => bail!("{name}启动器窗口不可用，请检查是否有待处理的弹窗。"),
        STILL_VISIBLE => bail!("无法隐藏{name}启动器窗口，已取消点击。"),
        BAD_LAYOUT => bail!("{name}启动器窗口尺寸异常，无法定位“开始游戏”。"),
        LOG_UNAVAILABLE => bail!("无法读取{name}启动器的就绪状态。"),
        NOT_READY => bail!("{name}启动器的资源检查尚未完成。"),
        ALREADY_RUNNING => bail!("{name}已经在运行。"),
        SEND_FAILED => bail!("向{name}启动器发送点击消息失败。"),
        NO_GAME => bail!("已点击“开始游戏”，但官方启动器没有创建游戏进程。"),
        PATH_MISMATCH => bail!("正在运行的{name}启动器与当前配置的路径不一致。"),
        BUTTON_UNAVAILABLE => bail!("未识别到可用的“开始游戏”按钮，请在{name}启动器中查看当前状态。"),
        _ => bail!("{name}启动辅助进程意外退出，退出码为 {code}。"),
    }
}

/// 提权助手只操作指定的官方启动器窗口，不执行参数指定的程序。
pub fn run_launcher_click_helper() -> Option<i32> {
    let mut args = std::env::args_os().skip(1);
    let arg = args.next()?;
    let game = [GameLauncher::Nte, GameLauncher::SilverPalace]
        .into_iter()
        .find(|game| arg == game.helper_arg())?;
    let Some(expected) = args.next().and_then(|path| path.into_string().ok()) else {
        return Some(1);
    };
    let suffix = match game {
        GameLauncher::Nte => r"\ntelauncher\ntegame.exe",
        GameLauncher::SilverPalace => r"\launcher.exe",
    };
    if args.next().is_some()
        || !Path::new(&expected).is_absolute()
        || !expected.to_ascii_lowercase().ends_with(suffix)
        || !unsafe { IsUserAnAdmin().as_bool() }
    {
        return Some(1);
    }
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    Some(game.wait_and_click(&expected) as i32)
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

fn start_helper(game: GameLauncher, expected: &str) -> Result<OwnedHandle> {
    let exe = HSTRING::from(std::env::current_exe()?.as_os_str());
    let args = HSTRING::from(format!("{} \"{expected}\"", game.helper_arg()));
    let mut info = SHELLEXECUTEINFOW {
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(exe.as_ptr()),
        lpParameters: PCWSTR(args.as_ptr()),
        ..Default::default()
    };
    execute_hidden(&mut info).context("未取得点击游戏启动器所需的管理员权限")?;
    ensure!(!info.hProcess.is_invalid(), "无法获取游戏启动辅助进程。");
    Ok(unsafe { OwnedHandle::from_raw_handle(info.hProcess.0) })
}

impl GameLauncher {
    pub(crate) fn launch(self, launcher: &Path) -> Result<()> {
        let name = self.name();
        ensure!(!self.game_running(), "{name}已经在运行。");
        let dir = launcher.parent().context("启动器路径无效。")?;
        let (expected, running) = match self {
            Self::Nte => (
                dir.join(r"NTELauncher\NTEGame.exe"),
                find_running_process(|exe| {
                    exe.eq_ignore_ascii_case("NTEGame.exe") || exe.eq_ignore_ascii_case("NTELauncher.exe")
                })
                .is_some(),
            ),
            Self::SilverPalace => {
                ensure!(!sp::starting(), "白银之城正在启动，请勿重复启动。");
                (launcher.to_path_buf(), sp::launcher_running())
            },
        };
        let expected = expected.to_string_lossy().replace('/', "\\");
        let helper = if unsafe { IsUserAnAdmin().as_bool() } {
            None
        } else {
            AppLogger::global().info(format!("正在申请临时权限以点击{name}启动器的“开始游戏”。"));
            Some(start_helper(self, &expected)?)
        };
        if !running {
            AppLogger::global().info(format!("正在后台启动{name}官方启动器。"));
            let startup = dir.join(r"NTELauncher\NTELauncher.exe");
            let entry = if self == Self::Nte && startup.is_file() {
                startup.as_path()
            } else {
                launcher
            };
            let exe = HSTRING::from(entry.to_string_lossy().replace('/', "\\"));
            let cwd = HSTRING::from(entry.parent().unwrap_or(dir).to_string_lossy().replace('/', "\\"));
            execute_hidden(&mut SHELLEXECUTEINFOW {
                lpVerb: w!("open"),
                lpFile: PCWSTR(exe.as_ptr()),
                lpDirectory: PCWSTR(cwd.as_ptr()),
                lpParameters: match self {
                    Self::Nte => w!("/autorun"),
                    Self::SilverPalace => PCWSTR::null(),
                },
                ..Default::default()
            })
            .with_context(|| format!("无法在后台打开{name}启动器"))?;
        }
        AppLogger::global().info(format!("正在等待{name}启动器完成资源检查并启动游戏。"));
        let code = if let Some(helper) = helper {
            let process = HANDLE(helper.as_raw_handle());
            let mut code = 1;
            unsafe {
                ensure!(
                    WaitForSingleObject(process, 120_000) == WAIT_OBJECT_0,
                    "等待游戏启动辅助进程超时。"
                );
                GetExitCodeProcess(process, &mut code).context("无法取得游戏启动辅助进程结果")?;
            }
            code
        } else {
            self.wait_and_click(&expected)
        };
        if code == PROMPT {
            AppLogger::global().warning(format!("{name}官方启动器需要确认，请处理弹窗。"));
            let deadline = Instant::now() + Duration::from_secs(300);
            while !self.game_running() {
                if Instant::now() >= deadline
                    || match self {
                        Self::Nte => nte::closed(),
                        Self::SilverPalace => !sp::launcher_running(),
                    }
                {
                    bail!("官方启动器提示尚未处理或已取消，未检测到{name}游戏进程。");
                }
                sleep(Duration::from_millis(400));
            }
        } else {
            click_result(name, code)?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../tests/integrations/launcher/mod.rs"]
mod tests;
