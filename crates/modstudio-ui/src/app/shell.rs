use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui::prelude::FluentBuilder as _;
use gpui::{
    App,
    Context,
    DragMoveEvent,
    ExternalPaths,
    FileDropEvent,
    FocusHandle,
    Focusable,
    InteractiveElement as _,
    IntoElement,
    MouseButton,
    ParentElement as _,
    Render,
    Styled as _,
    Window,
    div,
    px,
};
use modstudio_core::logger::AppLogger;
use modstudio_ui_kit::button::{Button, ButtonSize, ButtonVariant};
use modstudio_ui_kit::feedback::{Toast, ToastKind};
use modstudio_ui_kit::motion::{InteractionHost as _, fade};
use modstudio_ui_kit::theme::ThemeManager;

use super::header::window_control_btn;
use super::navigation::AppIntent;
use super::{AppPage, FPS_PUBLISH_INTERVAL, ModStudioApp, Overlay};
use crate::app::Session;
use crate::app::modals::ActiveModal;
use crate::assets::svg_icon;
use crate::features::community::render_ayakamods_page;
use crate::features::library::{ActionBanner, BusyActivity, is_importable_mod_path};
use crate::graphics::{operation_progress_bar, titlebar_tooltip_bubble};

#[cfg(test)]
#[path = "../tests/app/shell/mod.rs"]
mod tests;

pub(super) struct FileDragSession {
    paths:      ExternalPaths,
    importable: Vec<PathBuf>,
}

impl ModStudioApp {
    /// 主页面切入进度（`0.0..=1.0`，用于 360ms 内容区与侧栏入场动效）。
    pub(crate) fn page_enter_progress(&self) -> f32 {
        self.page_enter.sample(self.frame_now)
    }

    /// 显示右下角 Toast 通知。
    pub(crate) fn show_toast(
        &mut self,
        success: bool,
        message: impl Into<String>,
        cx: &mut Context<Self>,
    ) {
        self.show_banner(
            ActionBanner {
                success,
                message: message.into(),
                retry: None,
            },
            cx,
        );
    }

    pub(crate) fn show_banner(&mut self, banner: ActionBanner, cx: &mut Context<Self>) {
        self.toast_revision = self.toast_revision.wrapping_add(1);
        self.toast = Some(banner);
        cx.notify();
    }

    pub(crate) fn on_game_launched(
        &mut self,
        mut message: String,
        warning: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let minimize = Session::config(cx).minimize_after_game_launch;
        if minimize {
            message.push_str("主窗口已自动最小化。");
        }
        AppLogger::global().info(&message);
        match warning {
            Some(warning) if minimize || !self.window_visible => self.launch_warning = Some(warning),
            Some(warning) => self.show_toast(false, warning, cx),
            None => self.show_toast(true, message, cx),
        }
        if minimize {
            self.minimize(window);
        }
    }

    fn minimize(&mut self, window: &mut Window) {
        self.bg_suspended = true;
        if let Some(handle) = &self.bg_handle {
            handle.set_suspended(true);
        }
        window.minimize_window();
    }

    /// 更新顶栏后台操作进度条状态（带 240ms 入场／160ms 退场与确定进度平滑宽度）。
    pub(crate) fn set_busy_activity(
        &mut self,
        activity: Option<BusyActivity>,
        cx: &mut Context<Self>,
    ) {
        let now = cx.background_executor().now();
        match activity {
            Some(act) => {
                cx.global_mut::<Session>().busy_activity = Some(act.clone());
                self.progress_presence.open(act, now);
            }
            None => {
                cx.global_mut::<Session>().busy_activity = None;
                self.progress_presence.close(now);
            }
        }
        cx.notify();
    }

    /// 打开无需预设文本的模态对话框（触发 280ms 弹入动画）。
    pub(crate) fn open_modal(&mut self, modal: ActiveModal, cx: &mut Context<Self>) {
        self.modal.open(modal, cx.background_executor().now());
        self.sync_webview_airspace(cx);
        cx.notify();
    }

    /// 打开带预设输入文本的模态对话框（触发 280ms 弹入动画）。
    pub(crate) fn open_modal_with_text(
        &mut self,
        modal: ActiveModal,
        initial_text: impl Into<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.modal.open_with_text(
            modal,
            initial_text,
            cx.background_executor().now(),
            window,
            cx,
        );
        self.sync_webview_airspace(cx);
        cx.notify();
    }

    /// 关闭当前模态对话框（播放 160ms 退场动画并同步 WebView 遮罩）。
    pub(crate) fn close_modal(&mut self, cx: &mut Context<Self>) {
        if self.modal.is_closing_locked() {
            return;
        }
        let was_clear_cache = self.modal.is_clear_cache_open();
        self.modal.close(cx.background_executor().now());
        self.sync_webview_airspace(cx);
        if was_clear_cache && self.active_page == AppPage::Settings {
            self.refresh_cache_sizes(cx);
        }
        cx.notify();
    }

    fn release_presses(&mut self, _: &gpui::MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        let hover = ThemeManager::current(cx).motion.hover;
        let page_press = self.visible_page() == Some(AppPage::Mods)
            && self.pages.library.update(cx, |page, _| {
                page.interactions().release_all_press(hover, now)
            });
        if self.interactions.release_all_press(hover, now) || page_press {
            cx.notify();
        }
    }

    fn can_accept_file_drop(&self, cx: &App) -> bool {
        Session::config(cx).library_ready()
            && cx.global::<Session>().busy_activity.is_none()
            && self.top_overlay.is_none_or(|layer| layer == Overlay::Drag)
            && !modstudio_ui_kit::dropdown::has_mounted_dropdown(cx)
    }

    fn close_drag_overlay(&mut self, cx: &mut Context<Self>) {
        if self.drag_overlay.is_open() {
            self.drag_overlay.close(cx.background_executor().now());
            self.sync_webview_airspace(cx);
            cx.notify();
        }
    }

    fn handle_file_drag_move(
        &mut self,
        event: &DragMoveEvent<ExternalPaths>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let paths = event.drag(cx);
        let has_importable = match &self.file_drag {
            Some(session) if &session.paths == paths => !session.importable.is_empty(),
            _ => {
                let importable: Vec<PathBuf> = paths
                    .paths()
                    .iter()
                    .filter(|path| is_importable_mod_path(path))
                    .cloned()
                    .collect();
                let has_importable = !importable.is_empty();
                self.file_drag = Some(FileDragSession {
                    paths:      paths.clone(),
                    importable,
                });
                has_importable
            },
        };
        if has_importable && self.can_accept_file_drop(cx) {
            if !self.drag_overlay.is_open() {
                self.drag_overlay.open((), cx.background_executor().now());
                self.sync_webview_airspace(cx);
                cx.notify();
            }
        } else {
            self.close_drag_overlay(cx);
        }
    }

    fn finish_file_drop(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let session = self.file_drag.take();
        let was_open = self.drag_overlay.is_open();
        self.close_drag_overlay(cx);
        let Some(session) = session else {
            return was_open;
        };
        if !session.importable.is_empty() && self.can_accept_file_drop(cx) {
            self.enqueue_imports(session.importable, window, cx);
        }
        true
    }

    fn cancel_file_drop(&mut self, cx: &mut Context<Self>) {
        self.file_drag = None;
        self.close_drag_overlay(cx);
    }

    fn fps_counter_active(&self, cx: &App) -> bool {
        Session::config(cx).fps_counter_enabled || self.fps_force_env
    }

    fn record_fps(&mut self, now: Instant, cx: &App) -> Option<usize> {
        if !self.fps_counter_active(cx) {
            self.frame_times.clear();
            self.fps_display = None;
            return None;
        }
        self.frame_times.push_back(now);
        while let Some(front) = self.frame_times.front() {
            if now.saturating_duration_since(*front) > Duration::from_secs(1) {
                self.frame_times.pop_front();
            } else {
                break;
            }
        }
        if self.fps_display.is_none()
            || now.saturating_duration_since(self.fps_last_publish) >= FPS_PUBLISH_INTERVAL
        {
            self.fps_last_publish = now;
            self.fps_display = Some(self.frame_times.len());
        }
        self.fps_display
    }

    /// 推进全部瞬态／交互过渡动画，返回是否需要下一帧 vsync 刷新（全部完成后自动返回 `false` 停止调度）。
    fn advance_fast_motion(&mut self, now: Instant, cx: &mut Context<Self>) -> bool {
        let mut active = false;
        active |= self.bg_layer.tick_fade(now);
        active |= self.shell_enter.advance(now);
        active |= self.shell_opacity.advance(now);
        active |= self.mask_visibility.advance(now);
        active |= self.page_enter.advance(now);
        active |= self.interactions.advance(now);
        active |= self.header_nav_highlight.advance(now);
        active |= self.header_mod_actions.advance(now);
        active |= self.header_mod_actions_width.advance(now);
        active |= self.titlebar_tooltip.advance(now);
        active |= self.progress_presence.advance(now);
        active |= self.drag_overlay.advance(now);
        active |= self.modal.advance_motion(now);
        active |= match self.visible_page() {
            Some(AppPage::Mods) => {
                let library = self.pages.library.update(cx, |page, _| page.advance_motion(now));
                let drawer = self.pages.community.as_ref().is_some_and(|page| {
                    page.read(cx).is_drawer_mounted() && page.update(cx, |page, _| page.advance_motion(now, 1.))
                });
                library || drawer
            }
            Some(AppPage::GameBanana | AppPage::AyakaMods) => {
                let entry_progress = self.page_enter_progress();
                self.pages.community.as_ref().is_some_and(|page| {
                    page.update(cx, |page, _| page.advance_motion(now, entry_progress))
                })
            }
            Some(AppPage::Logs | AppPage::Settings | AppPage::Workbench) | None => false,
        };

        active
    }
}

impl Focusable for ModStudioApp {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for ModStudioApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = cx.background_executor().now();
        self.frame_now = now;
        self.sync_pages(window, cx);

        if !cx.has_active_drag() && (self.file_drag.is_some() || self.drag_overlay.is_open()) {
            self.file_drag = None;
            self.drag_overlay.close(now);
        }

        // 推进本帧全部短期／交互过渡动画，并在动画完成时释放退场快照。
        let mut need_fast_frame = self.advance_fast_motion(now, cx);
        need_fast_frame |= self.prompt_next_download(window, cx);
        self.sync_webview_airspace(cx);
        self.ensure_active_webview(window, cx);

        let fps = self.record_fps(now, cx);

        let theme = ThemeManager::current(cx);
        let ty = theme.typography;
        let d = theme.dimensions;
        let colors = theme.colors;
        let vp = window.viewport_size();
        let vw = f32::from(vp.width);
        let vh = f32::from(vp.height);
        let follow_mouse = Session::config(cx).background_follow_mouse;
        let pointer = if follow_mouse {
            window.is_window_hovered().then(|| {
                let pos = window.mouse_position();
                [f32::from(pos.x), f32::from(pos.y)]
            })
        } else {
            Some([vw * 0.5, vh * 0.5])
        };
        need_fast_frame |= self.bg_layer.track_pointer([vw, vh], pointer, theme.motion.hover, now);
        let bg_element = self.bg_layer.render(vw, vh, now);
        let mask_opacity = self.mask_visibility.value(now);
        let shell_enter_alpha = self.shell_enter.sample(now);
        let shell_vis_alpha = self.shell_opacity.value(now);
        let shell_opacity = fade(shell_enter_alpha * shell_vis_alpha);
        let show_shell = self.window_visible && (!self.chrome_hidden || shell_vis_alpha > 0.01);

        let app_header = show_shell.then(|| self.render_app_header(window, fps.is_some(), cx));
        let window_controls_overlay = (!window.is_fullscreen()).then(|| {
            let is_maximized = window.is_maximized();
            let chrome_hidden = self.chrome_hidden;
            div()
                .absolute()
                .top_0()
                .right_0()
                .w(px(276.0))
                .h(px(35.0))
                .flex()
                .items_center()
                .child(window_control_btn(
                    "win-toggle-chrome",
                    if chrome_hidden {
                        "custom/win-eye.svg"
                    } else {
                        "custom/win-eye-off.svg"
                    },
                    if chrome_hidden {
                        "显示界面（F9）"
                    } else {
                        "隐藏界面（F9）"
                    },
                    220.0,
                    false,
                    self.interaction_sample("win-toggle-chrome"),
                    cx.listener(|this, _, window, cx| {
                        this.dispatch(AppIntent::ToggleChrome, window, cx);
                    }),
                    cx,
                ))
                .child(window_control_btn(
                    "win-open-bg",
                    "custom/win-image.svg",
                    "打开当前背景图文件（F10）",
                    166.0,
                    false,
                    self.interaction_sample("win-open-bg"),
                    cx.listener(|this, _, window, cx| {
                        this.dispatch(AppIntent::OpenBackground, window, cx);
                    }),
                    cx,
                ))
                .child(window_control_btn(
                    "win-fullscreen",
                    "custom/win-fullscreen.svg",
                    "切换全屏（F11）",
                    130.0,
                    false,
                    self.interaction_sample("win-fullscreen"),
                    cx.listener(|this, _, window, cx| {
                        this.dispatch(AppIntent::ToggleFullscreen, window, cx);
                    }),
                    cx,
                ))
                .child(window_control_btn(
                    "win-minimize",
                    "custom/win-minimize.svg",
                    "最小化",
                    94.0,
                    false,
                    self.interaction_sample("win-minimize"),
                    cx.listener(|this, _, window, _| this.minimize(window)),
                    cx,
                ))
                .child(window_control_btn(
                    "win-maximize",
                    if is_maximized {
                        "custom/win-restore.svg"
                    } else {
                        "custom/win-maximize.svg"
                    },
                    if is_maximized { "还原" } else { "最大化" },
                    48.0,
                    false,
                    self.interaction_sample("win-maximize"),
                    cx.listener(|_, _, window, _| {
                        window.zoom_window();
                    }),
                    cx,
                ))
                .child(window_control_btn(
                    "win-close",
                    "custom/win-close.svg",
                    "关闭",
                    8.0,
                    true,
                    self.interaction_sample("win-close"),
                    cx.listener(|this, _, window, cx| {
                        if this.active_page == AppPage::Settings {
                            this.flush_current_settings_section(window, cx);
                        }
                        this.persist_window_state(window, cx);
                        window.remove_window();
                    }),
                    cx,
                ))
        });
        let titlebar_tooltip_overlay = (!window.is_fullscreen())
            .then(|| self.titlebar_tooltip.sample(now))
            .flatten()
            .map(|frame| {
                titlebar_tooltip_bubble(
                    ThemeManager::current(cx),
                    frame.value.text,
                    frame.value.right_offset,
                    frame.progress,
                    frame.exiting,
                )
            });

        let progress_overlay = self.progress_presence.sample(now).map(|frame| {
            operation_progress_bar(
                frame.value.message.clone(),
                frame.value.percent,
                frame.progress,
                cx,
            )
        });

        let revision = self.toast_revision;
        let toast_overlay = self.toast.as_ref().map(|banner| {
            let (kind, icon) = if banner.success {
                (ToastKind::Success, "icons/circle-check.svg")
            } else {
                (ToastKind::Error, "icons/circle-x.svg")
            };
            let toast = Toast::new("toast-dismiss", kind, banner.message.clone())
                .icon(icon)
                .revision(revision)
                .when_some(banner.retry.as_ref(), |toast, retry| {
                    toast.action(
                        Button::new(if retry.stop_first() { "toast-stop-game-retry" } else { "toast-retry" })
                            .label(if retry.stop_first() { "结束进程并重试" } else { "重试" })
                            .size(ButtonSize::Small)
                            .variant(ButtonVariant::Secondary),
                        cx.listener(move |this, _, window, cx| {
                            if this.toast_revision == revision
                                && let Some(retry) = this.toast.as_mut().and_then(|b| b.retry.take())
                            {
                                this.retry_action(retry, window, cx);
                            }
                        }),
                    )
                })
                .on_dismiss(cx.listener(move |this, _, _, cx| {
                    if this.toast_revision == revision {
                        this.toast = None;
                        cx.notify();
                    }
                }));
            div()
                .absolute()
                .right(px(20.0))
                .bottom(px(20.0))
                .child(toast)
        });

        let drag_overlay = self.drag_overlay.sample(now).map(|frame| {
            let backdrop_alpha = fade(frame.progress);
            let card_offset = (1.0 - frame.progress) * 10.0;
            div()
                .absolute()
                .inset_0()
                .bg(colors.drop_overlay.opacity(backdrop_alpha))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .relative()
                        .top(px(card_offset))
                        .opacity(backdrop_alpha)
                        .px(px(40.0))
                        .py(px(30.0))
                        .rounded(d.dialog_radius)
                        .bg(colors.inverse_panel)
                        .border(d.border * 2.)
                        .border_color(colors.accent)
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(d.control_gap)
                        .child(svg_icon("icons/package.svg", 42.0, colors.accent))
                        .child(
                            div()
                                .text_size(ty.base * 1.25)
                                .font_weight(ty.extrabold)
                                .text_color(colors.canvas)
                                .child("松开以导入模组"),
                        )
                        .child(
                            div()
                                .text_size(ty.label)
                                .text_color(colors.inverse_text_muted)
                                .child("支持 ZIP、RAR、7Z 压缩包或模组文件夹"),
                        ),
                )
        });

        let content_area = show_shell.then(|| match self.active_page {
            AppPage::Mods => self.pages.library.clone().into_any_element(),
            AppPage::Workbench => div()
                .size_full()
                .children(self.pages.workbench.clone())
                .into_any_element(),
            AppPage::GameBanana => div()
                .size_full()
                .children(self.pages.community.clone())
                .into_any_element(),
            AppPage::AyakaMods => render_ayakamods_page(self, cx).into_any_element(),
            AppPage::Logs => div()
                .size_full()
                .children(self.pages.logs.clone())
                .into_any_element(),
            AppPage::Settings => div()
                .size_full()
                .children(self.pages.settings.clone())
                .into_any_element(),
        });

        let (overlays, exiting) = self.render_overlays(drag_overlay, window, cx);
        let top = self.top_overlay;
        let has_dropdown = modstudio_ui_kit::dropdown::has_mounted_dropdown(cx);

        // 汇总本帧视图构建期间新启动的过渡（例如顶栏／侧栏滑块、同分类筛选 FLIP 补间、交互悬停／按压）。
        need_fast_frame |= self.interactions.is_active(now);
        need_fast_frame |= self.header_nav_highlight.is_active(now);
        need_fast_frame |= self.header_mod_actions_width.is_active(now);
        need_fast_frame |= self.titlebar_tooltip.is_animating(now);
        need_fast_frame |= match self.visible_page() {
            Some(AppPage::Mods | AppPage::GameBanana | AppPage::AyakaMods) => {
                self.pages.community.as_ref().is_some_and(|page| {
                    page.read(cx)
                        .has_pending_motion(now, self.active_page == AppPage::GameBanana)
                })
            }
            Some(AppPage::Logs | AppPage::Settings | AppPage::Workbench) | None => {
                false
            }
        };
        if self.window_visible && (need_fast_frame || self.fps_counter_active(cx)) {
            window.request_animation_frame();
        }

        let app = cx.weak_entity();
        div()
            .relative()
            .size_full()
            .bg(colors.canvas)
            // 原生 WebView2 子窗口自行处理侧键。主窗口在捕获阶段接收其余区域的事件，包括遮挡命中测试的控件。
            .child(
                gpui::canvas(
                    |_, _, _| (),
                    move |_, _, window, _| {
                        let nav_app = app.clone();
                        window.on_mouse_event(move |event: &gpui::MouseDownEvent, phase, window, cx| {
                            if phase.capture()
                                && let MouseButton::Navigate(direction) = event.button
                            {
                                cx.stop_propagation();
                                if !exiting {
                                    let _ = nav_app.update(cx, |app, cx| app.navigate_history(direction, window, cx));
                                }
                            }
                        });
                        let drop_app = app.clone();
                        window.on_mouse_event(move |event: &gpui::MouseUpEvent, phase, window, cx| {
                            if phase.capture()
                                && event.button == MouseButton::Left
                                && cx.has_active_drag()
                            {
                                let handled = drop_app
                                    .update(cx, |app, cx| app.finish_file_drop(window, cx))
                                    .unwrap_or(false);
                                if handled {
                                    cx.stop_active_drag(window);
                                    cx.stop_propagation();
                                }
                            }
                        });
                        let exit_app = app.clone();
                        window.on_mouse_event(move |event: &FileDropEvent, phase, _, cx| {
                            if phase.capture()
                                && matches!(event, FileDropEvent::Exited | FileDropEvent::Ended)
                            {
                                let _ = exit_app.update(cx, |app, cx| app.cancel_file_drop(cx));
                            }
                        });
                    },
                )
                .absolute(),
            )
            .text_color(colors.text)
            .track_focus(&self.focus_handle)
            .when(exiting, |root| {
                root.capture_key_down(|_, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                })
            })
            .when(top.is_some() && !exiting, |root| {
                root.capture_key_down(cx.listener(Self::capture_overlay_key))
            })
            .when(top.is_none() && !has_dropdown, |root| {
                root.on_key_down(cx.listener(Self::handle_key_down))
            })
            .when(follow_mouse && self.bg_layer.current_path().is_some(), |root| {
                root.on_mouse_move(cx.listener(|_, _, _, cx| cx.notify()))
            })
            .on_mouse_up(MouseButton::Left, cx.listener(Self::release_presses))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::release_presses))
            .on_drag_move(cx.listener(Self::handle_file_drag_move))
            // 底层：策略 A 双槽 900ms 交叉淡化背景图与可选 F12 调试线框。
            .child(bg_element)
            // 隐藏界面时双击背景任意位置即可恢复界面。
            .when(self.chrome_hidden, |root| {
                root.child(
                    div()
                        .id("hidden-chrome-restore-surface")
                        .absolute()
                        .inset_0()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, event: &gpui::MouseDownEvent, _, cx| {
                                if event.click_count >= 2 {
                                    this.set_chrome_hidden(false, cx);
                                }
                            }),
                        ),
                )
            })
            // 原版墨黑半透明背景遮罩（360ms 平滑过渡不透明度）。
            .when(mask_opacity > 0.002, |root| {
                root.child(
                    div()
                        .absolute()
                        .inset_0()
                        .bg(colors.background_mask.opacity(mask_opacity)),
                )
            })
            // 顶层无边框应用框架与业务内容（支持启动淡入与 F9 240ms 平滑显隐）。
            .when(show_shell, |root| {
                root.child(
                    div()
                        .relative()
                        .opacity(shell_opacity)
                        .flex()
                        .flex_col()
                        .size_full()
                        .when_some(app_header, |shell, hdr| shell.child(hdr))
                        .child(
                            div()
                                .relative()
                                .flex_1()
                                .min_h_0()
                                .w_full()
                                .when_some(content_area, |body, area| body.child(area))
                                .when_some(progress_overlay, |body, bar| {
                                    body.child(
                                        div().absolute().top_0().left_0().right_0().child(bar),
                                    )
                                }),
                        ),
                )
            })
            // 左上角 FPS 计数器（开启时即使隐藏界面也保持可见）。
            .when_some(fps, |root, value| {
                root.child(
                    div()
                        .absolute()
                        .top(px(2.0))
                        .left(px(4.0))
                        .w(px(60.0))
                        .px(d.gap)
                        .py(d.compact_gap)
                        .rounded(d.badge_radius)
                        .bg(colors.surface)
                        .text_color(colors.text)
                        .border(d.border)
                        .border_color(colors.text)
                        .text_size(ty.hint)
                        .text_center()
                        .child(format!("{value} FPS")),
                )
            })
            .when_some(window_controls_overlay, |root, controls| {
                root.child(controls)
            })
            .when_some(titlebar_tooltip_overlay, |root, tip| root.child(tip))
            .children(overlays)
            .when(exiting, |root| {
                root.child(div().absolute().inset_0().occlude())
            })
            .when_some(toast_overlay, |root, toast| root.child(toast))
    }
}
