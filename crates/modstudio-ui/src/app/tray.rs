#[cfg(test)]
#[path = "../tests/app/tray.rs"]
mod tests;

use std::time::Duration;

use anyhow::Context as _;
use gpui::{
    AnyWindowHandle,
    App,
    AppContext as _,
    Bounds,
    Context,
    DevicePixels,
    Global,
    InteractiveElement as _,
    IntoElement,
    ParentElement as _,
    QuitMode,
    Render,
    StatefulInteractiveElement as _,
    Styled as _,
    WeakEntity,
    Window,
    WindowBackgroundAppearance,
    WindowBounds,
    WindowKind,
    WindowOptions,
    div,
    point,
};
use modstudio_core::logger::AppLogger;
use modstudio_ui_kit::dropdown::{ContextMenu, dismiss_dropdown};
use modstudio_ui_kit::theme::ThemeManager;
use tokio::sync::mpsc::{self, UnboundedSender};

use super::navigation::HistoryEntry;
use super::{AppPage, ModStudioApp, Session};
use crate::integrations::tray::{self, TrayEvent, TrayIcon};

struct Tray {
    icon:     Option<TrayIcon>,
    location: Option<HistoryEntry>,
}

impl Global for Tray {}

pub(super) fn take_location(cx: &mut App) -> Option<HistoryEntry> {
    cx.try_global::<Tray>()?;
    cx.global_mut::<Tray>().location.take()
}

pub(crate) fn start(instance: &str, cx: &mut App) {
    let (sender, mut events) = mpsc::unbounded_channel();
    let icon = TrayIcon::new(instance, sender.clone())
        .inspect_err(|error| AppLogger::global().warning(format!("创建托盘图标失败：{error:#}")))
        .ok();
    cx.set_global(Tray { icon, location: None });
    cx.set_quit_mode(QuitMode::Explicit);
    cx.on_app_quit(|cx| {
        cx.global_mut::<Tray>().icon = None;
        async {}
    })
    .detach();

    let _ = sender.send(TrayEvent::Show);
    cx.spawn(async move |cx| {
        // 串行处理唤起请求。只保留弱引用，释放窗口后不再持有页面或 WebView。
        let mut main: Option<(AnyWindowHandle, WeakEntity<ModStudioApp>)> = None;
        let mut menu: Option<AnyWindowHandle> = None;
        while let Some(event) = events.recv().await {
            if let Some(handle) = menu.take() {
                let _ = handle.update(cx, |_, window, _| window.remove_window());
            }
            match event {
                TrayEvent::Menu => {
                    let Some((options, bounds)) = cx.update(TrayMenu::options) else {
                        continue;
                    };
                    let sender = sender.clone();
                    let task = cx.update(|cx| {
                        cx.open_window(options, move |window, cx| {
                            cx.new(|cx| TrayMenu::new(sender, window, cx))
                        })
                    });
                    match task.await {
                        Ok(handle) => {
                            let result = handle
                                .update(cx, |_, window, _| tray::hwnd(window))
                                .and_then(|hwnd| hwnd.context("无法获取托盘菜单窗口句柄"))
                                .and_then(|hwnd| tray::show_menu(hwnd, bounds));
                            if let Err(error) = result {
                                let _ = handle.update(cx, |_, window, _| window.remove_window());
                                AppLogger::global().error(format!("显示托盘菜单失败：{error:#}"));
                            } else {
                                menu = Some(handle.into());
                            }
                        },
                        Err(error) => AppLogger::global().error(format!("打开托盘菜单失败：{error:#}")),
                    }
                    continue;
                },
                TrayEvent::Exit => {
                    if let Some((handle, app)) = &main {
                        let _ = handle.update(cx, |_, window, cx| {
                            let _ = app.update(cx, |app, cx| app.prepare_close(window, cx));
                        });
                    }
                    cx.update(|cx| cx.quit());
                    break;
                },
                TrayEvent::TaskbarCreated => {
                    if cx.update(|cx| cx.global::<Tray>().icon.as_ref().is_some_and(TrayIcon::ensure_icon)) {
                        continue;
                    }
                    AppLogger::global().warning("恢复托盘图标失败，重新显示主窗口。");
                },
                TrayEvent::Show => {},
            }

            if let Some((handle, app)) = &main
                && let Ok(Some(hwnd)) = handle.update(cx, |_, window, cx| {
                    let _ = app.update(cx, |app, cx| app.restore_from_tray(window, cx));
                    tray::hwnd(window)
                })
            {
                tray::show(hwnd);
                continue;
            }
            match cx.update(crate::open_main_window).await {
                Ok((handle, view)) => main = Some((handle, view.downgrade())),
                Err(error) => {
                    AppLogger::global().error(format!("打开主窗口失败：{error:#}"));
                    if main.is_none() {
                        cx.update(|cx| cx.quit());
                        break;
                    }
                },
            }
        }
    })
    .detach();
}

impl ModStudioApp {
    fn prepare_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.active_page == AppPage::Settings {
            self.flush_current_settings_section(window, cx);
        }
        self.persist_window_state(window, cx);
    }

    pub(super) fn request_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.in_tray {
            return false;
        }
        self.prepare_close(window, cx);
        if !Session::config(cx).close_to_tray || !cx.has_global::<Tray>() {
            cx.quit();
            return true;
        }
        if !cx.global::<Tray>().icon.as_ref().is_some_and(TrayIcon::ensure_icon) || !tray::hide(window) {
            self.show_toast(false, "无法隐藏到托盘，已最小化到任务栏。", cx);
            window.minimize_window();
            return false;
        }
        dismiss_dropdown(window, cx);
        self.schedule_release(window, cx);
        false
    }

    fn schedule_release(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.in_tray = true;
        let Some(delay) = Session::config(cx).tray_memory_release.delay() else {
            return;
        };
        self.release_task = Some(cx.spawn_in(window, async move |this, cx| {
            if !delay.is_zero() {
                cx.background_executor().timer(delay).await;
            }
            loop {
                let retry = this.update_in(cx, |app, window, cx| {
                    if !app.in_tray {
                        return false;
                    }
                    if app.release_blocked(cx) {
                        return true;
                    }
                    let location = app.current_location(cx);
                    cx.global_mut::<Tray>().location = Some(location);
                    cx.global_mut::<Session>().bg_connected = false;
                    window.remove_window();
                    AppLogger::global().info("已释放托盘中的主窗口和网页资源。");
                    false
                });
                if !matches!(retry, Ok(true)) {
                    break;
                }
                cx.background_executor().timer(Duration::from_secs(2)).await;
            }
        }));
    }

    fn release_blocked(&self, cx: &App) -> bool {
        let session = cx.global::<Session>();
        session.busy_activity.is_some()
            || session.file_dialog_open
            || session.gamebanana_account.pending.is_some()
            || self.webview_building
            || self.modal.is_open()
            || self
                .pages
                .settings
                .as_ref()
                .is_some_and(|page| page.read(cx).ini_dirty(cx))
            || self.pages.workbench.as_ref().is_some_and(|page| {
                let page = page.read(cx);
                page.project_busy() || page.asset_job_running() || page.spine_job_running()
            })
            || self
                .pages
                .community
                .iter()
                .chain(self.communities.values())
                .any(|page| page.read(cx).has_unfinished_downloads())
    }

    fn restore_from_tray(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.in_tray {
            return;
        }
        self.in_tray = false;
        self.release_task = None;
        self.set_chrome_hidden(false, cx);
        let page = AppPage::for_open(Session::config(cx), Some(self.active_page));
        self.switch_page(page, window, cx);
        cx.notify();
    }
}

struct TrayMenu {
    sender: UnboundedSender<TrayEvent>,
    focus:  gpui::FocusHandle,
}

impl TrayMenu {
    const WIDTH: f32 = 160.;

    fn options(cx: &mut App) -> Option<(WindowOptions, Bounds<DevicePixels>)> {
        let d = ThemeManager::current(cx).dimensions;
        let width = Self::WIDTH + f32::from(d.gap) * 2.;
        let height = f32::from(d.control_height + d.gap + d.compact_gap + d.border) * 2.;
        let (display, bounds, scale) = tray::menu_bounds(width, height, cx)?;
        let options = WindowOptions {
            show: false,
            focus: false,
            display_id: Some(display),
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: None,
            kind: WindowKind::PopUp,
            window_background: WindowBackgroundAppearance::Transparent,
            is_resizable: false,
            is_minimizable: false,
            is_movable: false,
            ..Default::default()
        };
        Some((options, bounds.to_device_pixels(scale)))
    }

    fn new(sender: UnboundedSender<TrayEvent>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        cx.observe_window_activation(window, |_, window, _| {
            if !window.is_window_active() {
                window.remove_window();
            }
        })
        .detach();
        Self { sender, focus }
    }
}

impl Render for TrayMenu {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = ThemeManager::current(cx);
        let d = theme.dimensions;
        let colors = theme.colors;
        let items = div().on_mouse_down_out(|_, window, _| window.remove_window()).children(
            [
                ("tray-show", "显示主界面", TrayEvent::Show),
                ("tray-exit", "退出", TrayEvent::Exit),
            ]
            .into_iter()
            .map(|(id, label, event)| {
                div()
                    .id(id)
                    .debug_selector(move || id.to_owned())
                    .role(gpui::Role::MenuItem)
                    .aria_label(label)
                    .flex()
                    .items_center()
                    .h(d.control_height)
                    .mx(d.compact_gap)
                    .px(d.gap)
                    .rounded(d.control_radius)
                    .text_size(theme.typography.label)
                    .cursor_pointer()
                    .hover(|s| s.bg(colors.highlight).text_color(colors.on_highlight))
                    .child(label)
                    .on_click(cx.listener(move |this, _, window, _| {
                        let _ = this.sender.send(event);
                        window.remove_window();
                    }))
            }),
        );
        div()
            .size_full()
            .track_focus(&self.focus)
            .on_key_down(|event, window, _| {
                if event.keystroke.key == "escape" {
                    window.remove_window();
                }
            })
            .child(ContextMenu::new("tray-menu", point(d.gap, d.gap), Self::WIDTH, items).shadow(false))
    }
}
