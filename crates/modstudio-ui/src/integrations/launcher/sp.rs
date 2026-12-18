use std::path::Path;
use std::thread::sleep;
use std::time::{Duration, Instant};

use modstudio_mods::operations::find_running_process;
use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject,
    GdiFlush, HGDIOBJ, SelectObject,
};
use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PW_CLIENTONLY, PrintWindow};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationInvokePattern, TreeScope_Descendants, UIA_ButtonControlTypeId,
    UIA_InvokePatternId,
};
use windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetClientRect, GetLastActivePopup, IsWindowVisible, PW_RENDERFULLCONTENT, SW_HIDE, ShowWindowAsync,
};
use windows::core::{HSTRING, Result, w};

use super::{
    ALREADY_RUNNING, BUTTON_UNAVAILABLE, GameLauncher, Launcher, NO_GAME, PATH_MISMATCH, PROMPT, SEND_FAILED,
    WINDOW_CHANGED,
};

const PROCESS: &str = "SilverPalaceLauncherCN.exe";

pub(super) fn starting() -> bool {
    find_running_process(|name| name.eq_ignore_ascii_case("SilverPalaceClient.exe")).is_some()
}

pub(super) fn launcher_running() -> bool {
    find_running_process(|name| name.eq_ignore_ascii_case(PROCESS)).is_some()
}

fn is_version(dir: &Path) -> bool {
    let Some(version) = dir.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    version.split('.').count() == 4
        && version
            .split('.')
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
}

pub(super) fn installed(launcher: &Path) -> bool {
    let Some(dir) = launcher.parent() else { return false };
    let Ok(entries) = dir.read_dir() else { return false };
    entries.flatten().any(|entry| {
        let path = entry.path();
        is_version(&path) && path.join(PROCESS).is_file()
    })
}

fn matches_installation(launcher: &Path, running: &Path) -> bool {
    let Some(version) = running.parent() else { return false };
    let (Some(expected), Some(root)) = (launcher.parent(), version.parent()) else {
        return false;
    };
    running
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case(PROCESS))
        && is_version(version)
        && root.as_os_str().eq_ignore_ascii_case(expected.as_os_str())
}

fn start_label(text: &str) -> bool {
    matches!(
        text.split_whitespace().collect::<String>().as_str(),
        "开始游戏" | "启动游戏" | "进入游戏"
    )
}

fn has_prompt(hwnd: HWND) -> bool {
    unsafe {
        let popup = GetLastActivePopup(hwnd);
        !IsWindowEnabled(hwnd).as_bool() || (popup != hwnd && IsWindowVisible(popup).as_bool())
    }
}

pub(super) fn wait_and_click(expected: &str) -> u32 {
    let deadline = Instant::now() + Duration::from_secs(30);
    let target = loop {
        if let Ok(hwnd) = unsafe { FindWindowW(None, w!("白银之城")) }
            && let Ok(window) = Launcher::from_window(hwnd)
        {
            if !matches_installation(Path::new(expected), &window.path) {
                return PATH_MISMATCH;
            }
            break window;
        }
        if Instant::now() >= deadline {
            return WINDOW_CHANGED;
        }
        sleep(Duration::from_millis(10));
    };
    if GameLauncher::SilverPalace.game_running() || starting() {
        return ALREADY_RUNNING;
    }
    if !has_prompt(target.hwnd) && unsafe { IsWindowVisible(target.hwnd).as_bool() } {
        unsafe {
            let _ = ShowWindowAsync(target.hwnd, SW_HIDE);
        }
    }
    let code = if unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_ok() {
        let code = click(&target);
        unsafe { RoUninitialize() };
        code
    } else {
        BUTTON_UNAVAILABLE
    };
    if matches!(code, PROMPT | BUTTON_UNAVAILABLE | NO_GAME | SEND_FAILED) {
        target.restore();
    }
    code
}

enum Action {
    Invoke(IUIAutomationInvokePattern),
    Click(LPARAM),
    Wait,
    Confirm,
}

fn find_button(automation: &IUIAutomation, target: &Launcher) -> Result<Option<Action>> {
    unsafe {
        let root = automation.ElementFromHandle(target.hwnd)?;
        let elements = root.FindAll(TreeScope_Descendants, &automation.CreateTrueCondition()?)?;
        let mut action = None;
        for i in 0..elements.Length()? {
            let el = elements.GetElement(i)?;
            if el.CurrentControlType()? != UIA_ButtonControlTypeId || el.CurrentProcessId()? != target.pid as i32 {
                continue;
            }
            let name = el.CurrentName()?.to_string();
            if !start_label(&name) {
                continue;
            }
            if !el.CurrentIsEnabled()?.as_bool() || action.is_some() {
                return Ok(Some(Action::Wait));
            }
            let pattern = el.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)?;
            action = Some(Action::Invoke(pattern));
        }
        Ok(action)
    }
}

fn click(target: &Launcher) -> u32 {
    let hwnd = target.hwnd;
    let automation: Option<IUIAutomation> =
        unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }.ok();
    let engine = Language::CreateLanguage(&HSTRING::from("zh-CN"))
        .and_then(|lang| OcrEngine::TryCreateFromLanguage(&lang))
        .ok();
    let started = Instant::now();
    let mut stable = None;
    let action = loop {
        if !target.still_current() {
            return WINDOW_CHANGED;
        }
        if has_prompt(hwnd) {
            return PROMPT;
        }
        if started.elapsed() >= Duration::from_secs(60) {
            return BUTTON_UNAVAILABLE;
        }
        if unsafe { IsWindowVisible(hwnd).as_bool() } {
            unsafe {
                let _ = ShowWindowAsync(hwnd, SW_HIDE);
            }
            stable = None;
            sleep(Duration::from_millis(25));
            continue;
        }
        let action = automation
            .as_ref()
            .and_then(|uia| find_button(uia, target).ok().flatten())
            .or_else(|| engine.as_ref().and_then(|ocr| read_button(ocr, hwnd).ok()))
            .unwrap_or(Action::Wait);
        // 两次检查之间如果窗口重显、按钮变更或资源仍在检查，重新等待就绪。
        let key = match action {
            Action::Invoke(_) => Some(0),
            Action::Click(point) => Some(point.0),
            Action::Confirm => return PROMPT,
            Action::Wait => None,
        };
        if key.is_some() && key == stable && started.elapsed() < Duration::from_secs(60) {
            break action;
        }
        stable = key;
        sleep(Duration::from_millis(500));
    };
    if GameLauncher::SilverPalace.game_running() || starting() {
        return ALREADY_RUNNING;
    }
    if !target.still_current() {
        return WINDOW_CHANGED;
    }
    if has_prompt(hwnd) || unsafe { IsWindowVisible(hwnd).as_bool() } {
        return PROMPT;
    }
    match action {
        Action::Invoke(pattern) => {
            if unsafe { pattern.Invoke() }.is_err() {
                return SEND_FAILED;
            }
        },
        Action::Click(point) => {
            if let Err(code) = target.post_click(point) {
                return code;
            }
        },
        _ => return BUTTON_UNAVAILABLE,
    }
    let deadline = Instant::now() + Duration::from_secs(18);
    while Instant::now() < deadline {
        if GameLauncher::SilverPalace.game_running() {
            return 0;
        }
        if target.still_current()
            && (has_prompt(hwnd)
                || unsafe { IsWindowVisible(hwnd).as_bool() }
                || engine
                    .as_ref()
                    .is_some_and(|ocr| matches!(read_button(ocr, hwnd), Ok(Action::Confirm))))
        {
            return PROMPT;
        }
        sleep(Duration::from_millis(500));
    }
    NO_GAME
}

fn read_button(engine: &OcrEngine, hwnd: HWND) -> Result<Action> {
    let mut rect = RECT::default();
    unsafe { GetClientRect(hwnd, &mut rect) }?;
    let (width, height) = (rect.right, rect.bottom);
    if !(800..=3840).contains(&width) || !(450..=2160).contains(&height) {
        return Ok(Action::Wait);
    }
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = std::ptr::null_mut();
    let writer = DataWriter::new()?;
    unsafe {
        let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
        let dc = CreateCompatibleDC(None);
        if bits.is_null() || dc.is_invalid() {
            let _ = DeleteDC(dc);
            let _ = DeleteObject(HGDIOBJ(bitmap.0));
            return Ok(Action::Wait);
        }
        let old = SelectObject(dc, HGDIOBJ(bitmap.0));
        if old.is_invalid() {
            let _ = DeleteDC(dc);
            let _ = DeleteObject(HGDIOBJ(bitmap.0));
            return Ok(Action::Wait);
        }
        // 仅在内存中读取启动器客户区，包含 Qt 绘制的确认框。
        let flags = PRINT_WINDOW_FLAGS(PW_CLIENTONLY.0 | PW_RENDERFULLCONTENT);
        let copied = PrintWindow(hwnd, dc, flags).ok().and_then(|_| {
            GdiFlush().ok()?;
            writer.WriteBytes(std::slice::from_raw_parts(
                bits.cast::<u8>(),
                (width * height * 4) as usize,
            ))
        });
        let _ = SelectObject(dc, old);
        let _ = DeleteDC(dc);
        let _ = DeleteObject(HGDIOBJ(bitmap.0));
        copied?;
    }
    let image = SoftwareBitmap::CreateCopyWithAlphaFromBuffer(
        &writer.DetachBuffer()?,
        BitmapPixelFormat::Bgra8,
        width,
        height,
        BitmapAlphaMode::Ignore,
    )?;
    recognize_button(engine, &image)
}

fn recognize_button(engine: &OcrEngine, image: &SoftwareBitmap) -> Result<Action> {
    let width = image.PixelWidth()?;
    let height = image.PixelHeight()?;
    let result = engine.RecognizeAsync(image)?.join()?;
    let mut point = None;
    for line in result.Lines()? {
        let label = line.Text()?.to_string().split_whitespace().collect::<String>();
        if matches!(
            label.as_str(),
            "登录"
                | "立即登录"
                | "扫码登录"
                | "重新登录"
                | "立即更新"
                | "更新游戏"
                | "下载游戏"
                | "确认"
                | "确定"
        ) {
            return Ok(Action::Confirm);
        }
        if !start_label(&label) {
            continue;
        }
        let words = line.Words()?;
        if words.Size()? == 0 {
            continue;
        }
        let first = words.GetAt(0)?.BoundingRect()?;
        let last = words.GetAt(words.Size()? - 1)?.BoundingRect()?;
        let x = ((first.X + last.X + last.Width) / 2.0).round() as i32;
        let y = (first.Y + first.Height / 2.0).round() as i32;
        if let Some(center) = button_point(width, height, x, y) {
            if point.is_some() {
                return Ok(Action::Wait);
            }
            point = Some(center);
        }
    }
    Ok(point.map_or(Action::Wait, Action::Click))
}

fn button_point(width: i32, height: i32, x: i32, y: i32) -> Option<LPARAM> {
    // 1296 × 736 的客户区中，主按钮为右下角的 240 × 60 区域。只接受中心附近的完整标签。
    let center_x = width * 1115 / 1296;
    let center_y = height * 590 / 736;
    if width <= 0
        || height <= 0
        || (width * 736 - height * 1296).abs() > height * 24
        || (x - center_x).abs() > width * 40 / 1296
        || (y - center_y).abs() > height * 20 / 736
    {
        return None;
    }
    Some(LPARAM(((center_y << 16) | center_x) as isize))
}

#[cfg(test)]
#[path = "../../tests/integrations/launcher/sp.rs"]
mod tests;
