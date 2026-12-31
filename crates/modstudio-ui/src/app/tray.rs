#[cfg(test)]
#[path = "../tests/app/tray.rs"]
mod tests;

use std::time::Duration;

use modstudio_core::logger::AppLogger;
use modstudio_mods::operations::detect_running_game_process;
use nyui::components::select::dismiss_select;
use nyui::components::{ContextMenu, IconSource, popup_menu_separator};
use nyui::gpui::prelude::FluentBuilder as _;
use nyui::gpui::{
    self,
    AnyWindowHandle,
    App,
    AppContext as _,
    Context,
    Global,
    InteractiveElement as _,
    IntoElement,
    ParentElement as _,
    Pixels,
    QuitMode,
    Render,
    Size,
    StatefulInteractiveElement as _,
    Styled as _,
    WeakEntity,
    Window,
    div,
    point,
    px,
    size,
};
use nyui::theme::ThemeManager;
use nyui::tokens::Metrics;
use nyui::windows_shell::tray::{self, TrayConfig, TrayEvent, TrayHandle, TrayWindow};
use tokio::sync::mpsc::{self, UnboundedSender};

use super::launch::{GameLaunch, LaunchUpdate};
use super::navigation::HistoryEntry;
use super::session::GameChoice;
use super::{AppPage, ModStudioApp, Session};
use crate::WINDOW_TITLE;
use crate::features::library::BusyActivity;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TrayCommand {
    Show,
    Menu,
    Launch(usize),
    Exit,
}

#[derive(Default)]
struct Tray {
    icon:     Option<TrayHandle>,
    location: Option<HistoryEntry>,
    main:     Option<(AnyWindowHandle, WeakEntity<ModStudioApp>)>,
}

impl Global for Tray {}

impl Tray {
    fn launch(index: usize, cx: &mut App) {
        let session = cx.global::<Session>();
        let Some(choice) = session.games.get(index) else {
            return;
        };
        let title = format!("启动{}", choice.rules.name);
        let notify = move |message: &str, cx: &App| {
            AppLogger::global().warning(format!("{title}：{message}"));
            if let Some(icon) = &cx.global::<Tray>().icon {
                icon.notify(&title, message);
            }
        };
        if session.busy_activity.is_some() {
            notify("请等待当前操作完成后再启动游戏。", cx);
            return;
        }
        if detect_running_game_process(&choice.rules).is_some() {
            notify("游戏已在运行。", cx);
            return;
        }
        // 只读取目标游戏的路径和规则，避免切换主窗口或写回上次选择。
        let mut config = session.config.clone();
        if index != session.game {
            config.game = choice.rules.clone();
            config = match config.reload() {
                Ok(config) => config,
                Err(error) => {
                    notify(&format!("读取游戏配置失败：{error:#}"), cx);
                    return;
                },
            };
        }
        let launch = match GameLaunch::new(config, cx) {
            Ok(launch) => launch,
            Err(message) => {
                notify(&message, cx);
                return;
            },
        };
        Self::set_launch_activity(Some(launch.initial_activity()), cx);
        cx.spawn(async move |cx| {
            let result = launch
                .run(|update| {
                    cx.update(|cx| match update {
                        LaunchUpdate::Progress(activity) => Self::set_launch_activity(Some(activity), cx),
                        LaunchUpdate::Prepared { .. } => {
                            if index == cx.global::<Session>().game
                                && let Some((_, app)) = cx.global::<Tray>().main.clone()
                            {
                                let _ = app.update(cx, |app, cx| app.refresh_mod_library(None, cx));
                            }
                        },
                    });
                })
                .await;
            cx.update(|cx| {
                Self::set_launch_activity(None, cx);
                match result {
                    Ok((_, Some(warning))) | Err(warning) => notify(&warning, cx),
                    Ok((success, None)) => AppLogger::global().info(success),
                }
            });
        })
        .detach();
    }

    fn set_launch_activity(activity: Option<BusyActivity>, cx: &mut App) {
        if let Some((_, view)) = &cx.global::<Tray>().main
            && let Some(app) = view.upgrade()
        {
            app.update(cx, |app, cx| app.set_busy_activity(activity, cx));
        } else {
            cx.global_mut::<Session>().busy_activity = activity;
        }
    }
}

pub(super) fn take_location(cx: &mut App) -> Option<HistoryEntry> {
    cx.try_global::<Tray>()?;
    cx.global_mut::<Tray>().location.take()
}

pub(crate) fn start(instance: &str, cx: &mut App) {
    let (sender, mut events) = mpsc::unbounded_channel();
    let (icon, native) = match TrayHandle::create(TrayConfig::new(instance, WINDOW_TITLE)) {
        Ok((icon, native)) => {
            if !icon.is_registered() {
                AppLogger::global().warning("添加托盘图标失败，隐藏前将重试。");
            }
            (Some(icon), Some(native))
        },
        Err(error) => {
            AppLogger::global().warning(format!("创建托盘图标失败：{error:#}"));
            (None, None)
        },
    };
    cx.set_global(Tray {
        icon,
        ..Default::default()
    });
    cx.set_quit_mode(QuitMode::Explicit);
    cx.on_app_quit(|cx| {
        cx.global_mut::<Tray>().icon = None;
        async {}
    })
    .detach();

    let _ = sender.send(TrayCommand::Show);
    cx.spawn(async move |cx| {
        // 串行处理唤起请求。只保留弱引用，释放窗口后不再持有页面或 WebView。
        let mut menu: Option<AnyWindowHandle> = None;
        loop {
            let event = tokio::select! {
                biased;
                Some(command) = events.recv() => command,
                Some(event) = async { native.as_ref()?.recv().await.ok() } => match event {
                    TrayEvent::PrimaryClick | TrayEvent::WakeRequested => TrayCommand::Show,
                    TrayEvent::ContextMenu => TrayCommand::Menu,
                    TrayEvent::TaskbarCreated => {
                        if cx.update(|cx| cx.global::<Tray>().icon.as_ref().is_some_and(TrayHandle::is_registered)) {
                            continue;
                        }
                        AppLogger::global().warning("恢复托盘图标失败，重新显示主窗口。");
                        TrayCommand::Show
                    },
                    _ => continue,
                },
                else => break,
            };
            if let Some(handle) = menu.take() {
                let _ = handle.update(cx, |_, window, _| window.remove_window());
            }
            let main = cx.update(|cx| cx.global::<Tray>().main.clone());
            match event {
                TrayCommand::Launch(index) => {
                    cx.update(|cx| Tray::launch(index, cx));
                    continue;
                },
                TrayCommand::Menu => {
                    let Some((options, bounds)) = cx.update(|cx| {
                        let size = TrayMenu::size(cx);
                        tray::popup_menu_options(size.width, size.height, cx)
                    }) else {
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
                                .update(cx, |_, window, _| TrayWindow::capture(window))
                                .and_then(|target| Ok(target?.show_popup_menu(bounds)?));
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
                TrayCommand::Exit => {
                    if let Some((handle, app)) = &main {
                        let _ = handle.update(cx, |_, window, cx| {
                            let _ = app.update(cx, |app, cx| app.prepare_close(window, cx));
                        });
                    }
                    cx.update(|cx| cx.quit());
                    break;
                },
                TrayCommand::Show => {},
            }

            if let Some((handle, app)) = &main
                && let Ok(Ok(target)) = handle.update(cx, |_, window, cx| {
                    let _ = app.update(cx, |app, cx| app.restore_from_tray(window, cx));
                    TrayWindow::capture(window)
                })
            {
                if !target.show() {
                    AppLogger::global().warning("恢复主窗口失败。");
                }
                continue;
            }
            match cx.update(crate::open_main_window).await {
                Ok((handle, view)) => {
                    cx.update(|cx| cx.global_mut::<Tray>().main = Some((handle, view.downgrade())));
                },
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
        if !cx.global::<Tray>().icon.as_ref().is_some_and(TrayHandle::ensure_icon) || !tray::hide_window(window) {
            self.show_toast(false, "无法隐藏到托盘，已最小化到任务栏。", cx);
            window.minimize_window();
            return false;
        }
        dismiss_select(window, cx);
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
    sender: UnboundedSender<TrayCommand>,
    focus:  gpui::FocusHandle,
}

impl TrayMenu {
    const WIDTH: f32 = 160.;

    fn games(cx: &App) -> impl Iterator<Item=(usize, &GameChoice)> {
        cx.global::<Session>()
            .games
            .iter()
            .enumerate()
            .filter(|(_, game)| game.rules.id != "unconfigured" || game.rules.config_path().is_some())
    }

    fn row_height(m: &Metrics) -> Pixels {
        (m.control_height - m.spacing.xxs * 2.).max(m.control_height_sm)
    }

    fn size(cx: &App) -> Size<Pixels> {
        let m = ThemeManager::current(cx).metrics;
        let games = Self::games(cx).count();
        let padding = (m.spacing.md + m.spacing.xs + m.border) * 2.;
        let separators = if games == 0 {
            px(0.)
        } else {
            (m.spacing.xs * 2. + m.border) * 2.
        };
        size(
            px(Self::WIDTH) + m.spacing.md * 2.,
            Self::row_height(&m) * (games + 2) as f32 + padding + separators,
        )
    }

    fn new(sender: UnboundedSender<TrayCommand>, window: &mut Window, cx: &mut Context<Self>) -> Self {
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
        let m = theme.metrics;
        let colors = theme.colors;
        let item = |id: String, label: String, icon: Option<IconSource>, event| {
            let id = gpui::SharedString::from(id);
            div()
                .id(id.clone())
                .debug_selector(|| id.to_string())
                .role(gpui::Role::MenuItem)
                .aria_label(label.clone())
                .flex()
                .items_center()
                .gap(m.spacing.md)
                .h(Self::row_height(&m))
                .mx(m.spacing.xs)
                .px(m.spacing.md)
                .rounded(m.radius.sm)
                .text_size(theme.typography.label.size)
                .line_height(theme.typography.label.line_height)
                .cursor_pointer()
                .hover(|s| s.bg(colors.highlight).text_color(colors.on_highlight))
                .when_some(icon, |row, icon| {
                    row.group("tray-game").child(
                        div()
                            .debug_selector(|| format!("{id}-icon"))
                            .size(m.icon_size)
                            .flex_shrink_0()
                            .child(match icon {
                                IconSource::Path(path) => gpui::svg()
                                    .path(path)
                                    .size(m.icon_size)
                                    .text_color(colors.text)
                                    .group_hover("tray-game", |s| s.text_color(colors.on_highlight))
                                    .into_any_element(),
                                icon => icon.render(m.icon_size, colors.text),
                            }),
                    )
                })
                .child(
                    div()
                        .debug_selector(|| format!("{id}-label"))
                        .min_w_0()
                        .flex_grow(1.)
                        .truncate()
                        .child(label),
                )
                .on_click(cx.listener(move |this, _, window, _| {
                    let _ = this.sender.send(event);
                    window.remove_window();
                }))
        };
        let mut items = div()
            .on_mouse_down_out(|_, window, _| window.remove_window())
            .child(item("tray-show".into(), "显示主界面".into(), None, TrayCommand::Show));
        let mut games = Self::games(cx).peekable();
        if games.peek().is_some() {
            items = items
                .child(popup_menu_separator(&colors))
                .children(games.map(|(index, game)| {
                    item(
                        format!("tray-launch-{}", game.rules.id),
                        format!("启动{}", game.rules.name),
                        Some(game.menu_icon()),
                        TrayCommand::Launch(index),
                    )
                }))
                .child(popup_menu_separator(&colors));
        }
        let items = items.child(item("tray-exit".into(), "退出".into(), None, TrayCommand::Exit));
        div()
            .size_full()
            .track_focus(&self.focus)
            .on_key_down(|event, window, _| {
                if event.keystroke.key == "escape" {
                    window.remove_window();
                }
            })
            .child(ContextMenu::new("tray-menu", point(m.spacing.md, m.spacing.md), Self::WIDTH, items).shadow(false))
    }
}
