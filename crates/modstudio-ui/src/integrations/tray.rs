use std::mem::size_of;

use anyhow::Result;
use nyui::gpui::{self, Bounds, DevicePixels, DisplayId, Pixels, Window, point, px, size};
use tokio::sync::mpsc::UnboundedSender;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromPoint};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Shell::{
    DefSubclassProc,
    NIF_ICON,
    NIF_MESSAGE,
    NIF_TIP,
    NIM_ADD,
    NIM_DELETE,
    NIM_MODIFY,
    NOTIFYICONDATAW,
    RemoveWindowSubclass,
    SetWindowSubclass,
    Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow,
    CreateWindowExW,
    DestroyWindow,
    FindWindowW,
    GWL_STYLE,
    GetCursorPos,
    GetWindowLongW,
    GetWindowThreadProcessId,
    IDI_APPLICATION,
    IsIconic,
    LoadIconW,
    PostMessageW,
    RegisterWindowMessageW,
    SW_HIDE,
    SW_RESTORE,
    SW_SHOW,
    SWP_FRAMECHANGED,
    SWP_NOACTIVATE,
    SWP_NOZORDER,
    SetForegroundWindow,
    SetWindowLongW,
    SetWindowPos,
    ShowWindow,
    ShowWindowAsync,
    WM_APP,
    WM_CLOSE,
    WM_LBUTTONUP,
    WM_RBUTTONUP,
    WS_CAPTION,
    WS_EX_TOOLWINDOW,
    WS_POPUP,
};
use windows::core::{HSTRING, PCWSTR, w};
use wry::raw_window_handle::{HasWindowHandle, RawWindowHandle};

use crate::WINDOW_TITLE;

const ICON_MESSAGE: u32 = WM_APP + 1;
const WAKE_MESSAGE: u32 = WM_APP + 2;

#[derive(Clone, Copy)]
pub(crate) enum TrayEvent {
    Show,
    Menu,
    Exit,
    TaskbarCreated,
}

struct Callback {
    taskbar_created: u32,
    sender:          UnboundedSender<TrayEvent>,
}

pub(crate) struct TrayIcon {
    data:     NOTIFYICONDATAW,
    callback: Box<Callback>,
}

impl TrayIcon {
    pub(crate) fn new(name: &str, sender: UnboundedSender<TrayEvent>) -> Result<Self> {
        unsafe {
            let module = GetModuleHandleW(None)?;
            let icon = LoadIconW(Some(module.into()), PCWSTR(1 as _)).or_else(|_| LoadIconW(None, IDI_APPLICATION))?;
            // 独立的隐藏顶层窗口在主窗口释放后仍可接收托盘消息和资源管理器重启广播。
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                w!("STATIC"),
                &HSTRING::from(name),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(module.into()),
                None,
            )?;
            let mut tray = Self {
                data:     NOTIFYICONDATAW {
                    cbSize: size_of::<NOTIFYICONDATAW>() as u32,
                    hWnd: hwnd,
                    uID: 1,
                    uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
                    uCallbackMessage: ICON_MESSAGE,
                    hIcon: icon,
                    ..Default::default()
                },
                callback: Box::new(Callback {
                    taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
                    sender,
                }),
            };
            for (slot, unit) in tray.data.szTip.iter_mut().zip(WINDOW_TITLE.encode_utf16()) {
                *slot = unit;
            }
            let callback = std::ptr::from_ref(tray.callback.as_ref()) as usize;
            SetWindowSubclass(hwnd, Some(handle_message), 1, callback).ok()?;
            if !tray.ensure_icon() {
                modstudio_core::logger::AppLogger::global().warning("添加托盘图标失败，隐藏前将重试。");
            }
            Ok(tray)
        }
    }

    pub(crate) fn ensure_icon(&self) -> bool {
        unsafe {
            Shell_NotifyIconW(NIM_MODIFY, &self.data).as_bool() || Shell_NotifyIconW(NIM_ADD, &self.data).as_bool()
        }
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &self.data);
            let _ = RemoveWindowSubclass(self.data.hWnd, Some(handle_message), 1);
            let _ = DestroyWindow(self.data.hWnd);
        }
    }
}

unsafe extern "system" fn handle_message(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    data: usize,
) -> LRESULT {
    // 回调与托盘窗口同属主线程，移除子类后才释放固定地址的 Callback。
    let callback = unsafe { &*(data as *const Callback) };
    let event = match message {
        ICON_MESSAGE => match lparam.0 as u32 {
            WM_LBUTTONUP => TrayEvent::Show,
            WM_RBUTTONUP => TrayEvent::Menu,
            _ => return LRESULT(0),
        },
        WAKE_MESSAGE => TrayEvent::Show,
        WM_CLOSE => return LRESULT(0),
        id if id != 0 && id == callback.taskbar_created => TrayEvent::TaskbarCreated,
        _ => return unsafe { DefSubclassProc(hwnd, message, wparam, lparam) },
    };
    let _ = callback.sender.send(event);
    LRESULT(0)
}

pub fn wake_instance(name: &str) {
    unsafe {
        if let Ok(hwnd) = FindWindowW(w!("STATIC"), &HSTRING::from(name)) {
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            let _ = AllowSetForegroundWindow(pid);
            let _ = PostMessageW(Some(hwnd), WAKE_MESSAGE, WPARAM(0), LPARAM(0));
        } else if let Ok(hwnd) = FindWindowW(None, &HSTRING::from(WINDOW_TITLE)) {
            show(hwnd);
        }
    }
}

pub(crate) fn hwnd(window: &Window) -> Option<HWND> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(HWND(handle.hwnd.get() as _)),
        _ => None,
    }
}

pub(crate) fn hide(window: &Window) -> bool {
    hwnd(window).is_some_and(|hwnd| unsafe { ShowWindowAsync(hwnd, SW_HIDE).as_bool() })
}

pub(crate) fn show_menu(hwnd: HWND, bounds: Bounds<DevicePixels>) -> Result<()> {
    unsafe {
        let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        let popup = (style & !WS_CAPTION.0) | WS_POPUP.0;
        if style != popup && SetWindowLongW(hwnd, GWL_STYLE, popup as i32) == 0 {
            return Err(windows::core::Error::from_thread().into());
        }
        // GPUI 延迟应用隐藏窗口的位置。首次显示前一并设置无框样式和实际尺寸，避免闪出系统边框。
        SetWindowPos(
            hwnd,
            None,
            bounds.origin.x.0,
            bounds.origin.y.0,
            bounds.size.width.0,
            bounds.size.height.0,
            SWP_FRAMECHANGED | SWP_NOACTIVATE | SWP_NOZORDER,
        )?;
    }
    show(hwnd);
    Ok(())
}

pub(crate) fn show(hwnd: HWND) {
    unsafe {
        let command = if IsIconic(hwnd).as_bool() { SW_RESTORE } else { SW_SHOW };
        let _ = ShowWindow(hwnd, command);
        let _ = SetForegroundWindow(hwnd);
    }
}

pub(crate) fn menu_bounds(width: f32, height: f32, cx: &gpui::App) -> Option<(DisplayId, Bounds<Pixels>, f32)> {
    let mut cursor = POINT::default();
    let mut dpi = 96;
    let mut dpi_y = 96;
    let monitor = unsafe {
        GetCursorPos(&mut cursor).ok()?;
        let monitor = MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST);
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y);
        monitor
    };
    let id = DisplayId::new(monitor.0 as u64);
    let area = cx.displays().into_iter().find(|d| d.id() == id)?.visible_bounds();
    let scale = dpi as f32 / 96.;
    let x = px(cursor.x as f32 / scale);
    let y = px(cursor.y as f32 / scale);
    let left = (x - px(width / 2.)).min(area.right() - px(width)).max(area.left());
    let top = if y - px(height) >= area.top() {
        y - px(height)
    } else {
        y.max(area.top())
    };
    Some((id, Bounds::new(point(left, top), size(px(width), px(height))), scale))
}
