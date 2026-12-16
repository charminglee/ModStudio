use super::header::window_control_btn;
use super::navigation::AppIntent;
use super::{AppPage, FPS_PUBLISH_INTERVAL, ModStudioApp, Overlay, TOAST_AUTO_DISMISS};
use crate::app::Session;
use crate::app::modals::ActiveModal;
use crate::assets::svg_icon;
use crate::features::community::render_ayakamods_page;
use crate::features::library::{ActionBanner, BusyActivity};
use crate::graphics::{operation_progress_bar, titlebar_tooltip_bubble};
use crate::motion::InteractionHost as _;
use crate::motion::{
    MOTION_FAST, MOTION_TOAST_ICON, MotionCurve, OneShotTransition, clamp_opacity,
};
use crate::theme;
use gpui::component::StyledExt as _;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    App, Context, DragMoveEvent, ExternalPaths, FocusHandle, Focusable, InteractiveElement as _,
    IntoElement, MouseButton, ParentElement as _, Render, Styled as _, Window, div, px,
};
use modstudio_core::window_state::save_window_state;
use modstudio_ui_kit::feedback::{Toast, ToastKind};
use std::time::{Duration, Instant};

#[cfg(test)]
mod tests;

impl ModStudioApp {
    /// 顶栏不定进度条 1.4 秒扫光相位 `[0.0, 1.0)`。
    fn progress_sweep_phase(&self) -> f32 {
        if self.reduced_motion {
            return 0.0;
        }
        (self
            .frame_now
            .saturating_duration_since(self.anim_started_at)
            .as_secs_f32()
            / 1.4)
            .rem_euclid(1.0)
    }

    /// 主页面切入进度（`0.0..=1.0`，用于 360ms 内容区与侧栏入场动效）。
    pub(crate) fn page_enter_progress(&self) -> f32 {
        self.page_enter
            .sample(self.frame_now, Duration::ZERO, self.reduced_motion)
            .0
    }

    /// 显示右下角 Toast 通知（360ms 滑入＋280ms 图标弹入，4.2s 后自动柔和退场）。
    pub(crate) fn show_toast(
        &mut self,
        success: bool,
        message: impl Into<String>,
        cx: &mut Context<Self>,
    ) {
        let now = Instant::now();
        let banner = ActionBanner {
            success,
            message: message.into(),
        };
        self.toast_presence.reopen(banner, now, self.reduced_motion);
        self.toast_icon_enter =
            OneShotTransition::start(now, MOTION_TOAST_ICON, MotionCurve::MotionSettle);
        self.toast_dismiss_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(TOAST_AUTO_DISMISS).await;
            let _ = this.update(cx, |view, cx| {
                view.dismiss_toast(cx);
            });
        }));
        cx.notify();
    }

    /// 柔和关闭当前 Toast 通知。
    pub(crate) fn dismiss_toast(&mut self, cx: &mut Context<Self>) {
        self.toast_dismiss_task = None;
        self.toast_presence
            .close(Instant::now(), self.reduced_motion);
        cx.notify();
    }

    /// 更新顶栏后台操作进度条状态（带 240ms 入场／160ms 退场与确定进度平滑宽度）。
    pub(crate) fn set_busy_activity(
        &mut self,
        activity: Option<BusyActivity>,
        cx: &mut Context<Self>,
    ) {
        let now = Instant::now();
        match activity {
            Some(act) => {
                if let Some(pct) = act.percent {
                    let target = pct.min(100) as f32;
                    if cx
                        .global::<Session>()
                        .busy_activity
                        .as_ref()
                        .and_then(|b| b.percent)
                        .is_none()
                    {
                        self.progress_percent_anim.snap(target);
                    } else {
                        self.progress_percent_anim.set_target(
                            target,
                            MOTION_FAST,
                            MotionCurve::Linear,
                            now,
                            self.reduced_motion,
                        );
                    }
                }
                cx.global_mut::<Session>().busy_activity = Some(act.clone());
                self.progress_presence.open(act, now, self.reduced_motion);
            }
            None => {
                cx.global_mut::<Session>().busy_activity = None;
                self.progress_presence.close(now, self.reduced_motion);
            }
        }
        cx.notify();
    }

    /// 打开无需预设文本的模态对话框（触发 280ms 弹入动画）。
    pub(crate) fn open_modal(&mut self, modal: ActiveModal, cx: &mut Context<Self>) {
        self.modal.open(modal, Instant::now(), self.reduced_motion);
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
            Instant::now(),
            self.reduced_motion,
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
        self.modal.close(Instant::now(), self.reduced_motion);
        self.sync_webview_airspace(cx);
        if was_clear_cache && self.active_page == AppPage::Settings {
            self.refresh_cache_sizes(cx);
        }
        cx.notify();
    }

    fn sync_window_metrics(&mut self, window: &Window, cx: &mut Context<Self>) {
        let vp = window.viewport_size();
        let w = f32::from(vp.width).round().max(1.0) as u32;
        let h = f32::from(vp.height).round().max(1.0) as u32;
        let maximized = window.is_maximized();

        let size_changed = (w, h) != self.last_viewport;
        let max_changed = maximized != self.last_window_state.maximized;
        if !size_changed && !max_changed {
            return;
        }

        self.last_viewport = (w, h);
        if !maximized {
            self.last_window_state.width = w as f32;
            self.last_window_state.height = h as f32;
        }
        self.last_window_state.maximized = maximized;

        let state_to_save = self.last_window_state;
        self.resize_debounce_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(120))
                .await;
            let _ = this.update(cx, |view, _| {
                if let Some(handle) = &view.bg_handle {
                    handle.update_viewport(w, h);
                }
                save_window_state(state_to_save);
            });
        }));
    }

    fn release_presses(&mut self, _: &gpui::MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        let now = Instant::now();
        let page_press = self.visible_page() == Some(AppPage::Mods)
            && self.pages.library.update(cx, |page, _| {
                page.interactions()
                    .release_all_press(now, self.reduced_motion)
            });
        if self
            .interactions
            .release_all_press(now, self.reduced_motion)
            || page_press
        {
            cx.notify();
        }
    }

    fn handle_file_drop(
        &mut self,
        paths: &ExternalPaths,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.top_overlay.is_some_and(|layer| layer != Overlay::Drag) {
            return;
        }
        if self.drag_overlay.is_open() {
            self.drag_overlay.close(Instant::now(), self.reduced_motion);
            self.sync_webview_airspace(cx);
            cx.notify();
        }
        self.enqueue_imports(paths.paths().to_vec(), window, cx);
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
        let reduced = self.reduced_motion;
        let mut active = false;
        active |= self.bg_layer.tick_fade(now, reduced);
        active |= self.shell_enter.advance(now, reduced);
        active |= self.shell_opacity.advance(now, reduced);
        active |= self.mask_visibility.advance(now, reduced);
        active |= self.page_enter.advance(now, reduced);
        active |= self.interactions.advance(now, reduced);
        active |= self.header_nav_highlight.advance(now, reduced);
        active |= self.header_mod_actions.advance(now, reduced);
        active |= self.header_mod_actions_width.advance(now, reduced);
        active |= self.titlebar_tooltip.advance(now, reduced);
        active |= self.progress_presence.advance(now, reduced);
        active |= self.progress_percent_anim.advance(now, reduced);
        active |= self.toast_presence.advance(now, reduced);
        active |= self.toast_icon_enter.advance(now, reduced);
        active |= self.drag_overlay.advance(now, reduced);
        active |= self.modal.advance_motion(now, reduced);
        active |= match self.visible_page() {
            Some(AppPage::Mods) => self
                .pages
                .library
                .update(cx, |page, _| page.advance_motion(now, reduced)),
            Some(AppPage::GameBanana | AppPage::AyakaMods) => {
                let entry_progress = self.page_enter_progress();
                self.pages.community.as_ref().is_some_and(|page| {
                    page.update(cx, |page, _| {
                        page.advance_motion(now, reduced, entry_progress)
                    })
                })
            }
            Some(AppPage::Logs | AppPage::Settings | AppPage::Workbench) | None => false,
        };

        // 不定进度条扫光仅在实际显示且非减少动态效果时推进。
        if !reduced
            && self.window_visible
            && !self.chrome_hidden
            && self
                .progress_presence
                .value()
                .is_some_and(|act| act.percent.is_none())
        {
            active = true;
        }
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
        let now = Instant::now();
        self.frame_now = now;
        self.reduced_motion = cx.reduce_motion();
        self.sync_pages(window, cx);

        if !cfg!(test) {
            self.sync_window_metrics(window, cx);
        }

        // 推进本帧全部短期／交互过渡动画，并在动画完成时释放退场快照。
        let mut need_fast_frame = self.advance_fast_motion(now, cx);
        self.prompt_next_download(window, cx);
        self.sync_webview_airspace(cx);
        if self.last_webview_airspace == Some((false, true)) {
            if let Some(hosted) = &self.model_webview {
                if let Some(page) = &self.pages.workbench
                    && page.read(cx).assets.pending_glb.is_some()
                    && let Some((name, bytes)) =
                        page.update(cx, |page, _| page.assets.pending_glb.take())
                {
                    hosted.load_glb_bytes(&name, bytes, cx);
                }
            } else {
                self.ensure_active_webview(window, cx);
            }
        } else if self.last_webview_airspace == Some((true, false))
            && self.ayakamods_webview.is_none()
        {
            self.ensure_active_webview(window, cx);
        }

        let fps = self.record_fps(now, cx);

        let vp = window.viewport_size();
        let vw = f32::from(vp.width);
        let vh = f32::from(vp.height);
        let bg_element = self.bg_layer.render(vw, vh, now, self.reduced_motion);
        let mask_opacity = self.mask_visibility.value(now, self.reduced_motion);
        let shell_enter_alpha = self
            .shell_enter
            .sample(now, Duration::ZERO, self.reduced_motion)
            .0;
        let shell_vis_alpha = self.shell_opacity.value(now, self.reduced_motion);
        let shell_opacity = clamp_opacity(shell_enter_alpha * shell_vis_alpha);
        let show_shell = self.window_visible && (!self.chrome_hidden || shell_vis_alpha > 0.01);

        let app_header = show_shell.then(|| self.render_app_header(window, fps.is_some(), cx));
        let window_controls_overlay = (!window.is_fullscreen()).then(|| {
            let is_maximized = window.is_maximized();
            let chrome_hidden = self.chrome_hidden;
            let reduced = self.reduced_motion;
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
                    reduced,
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
                    reduced,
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
                    reduced,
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
                    reduced,
                    cx.listener(|this, _, window, _| {
                        this.bg_suspended = true;
                        if let Some(handle) = &this.bg_handle {
                            handle.set_suspended(true);
                        }
                        window.minimize_window();
                    }),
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
                    reduced,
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
                    reduced,
                    cx.listener(|this, _, window, cx| {
                        if this.active_page == AppPage::Settings {
                            this.flush_current_settings_section(window, cx);
                        }
                        save_window_state(this.last_window_state);
                        window.remove_window();
                    }),
                    cx,
                ))
        });
        let titlebar_tooltip_overlay = (!window.is_fullscreen())
            .then(|| self.titlebar_tooltip.sample(now, self.reduced_motion))
            .flatten()
            .map(|frame| {
                titlebar_tooltip_bubble(
                    frame.value.text,
                    frame.value.right_offset,
                    frame.progress,
                    frame.exiting,
                    self.reduced_motion,
                )
            });

        let sweep = self.progress_sweep_phase();
        let smooth_pct = self
            .progress_presence
            .value()
            .and_then(|act| act.percent)
            .map(|_| self.progress_percent_anim.value(now, self.reduced_motion));
        let progress_overlay =
            self.progress_presence
                .sample(now, self.reduced_motion)
                .map(|frame| {
                    operation_progress_bar(
                        frame.value.message.clone(),
                        frame.value.percent,
                        smooth_pct,
                        sweep,
                        frame.progress,
                        self.reduced_motion,
                    )
                });

        let toast_icon_progress = self
            .toast_icon_enter
            .sample(now, Duration::ZERO, self.reduced_motion)
            .0;
        let toast_overlay = self
            .toast_presence
            .sample(now, self.reduced_motion)
            .map(|frame| {
                let banner = frame.value;
                let (kind, icon) = if banner.success {
                    (ToastKind::Success, "icons/circle-check.svg")
                } else {
                    (ToastKind::Error, "icons/circle-x.svg")
                };
                let toast = Toast::new("toast-dismiss", kind, banner.message.clone())
                    .icon(icon)
                    .when(!self.reduced_motion, |toast| {
                        toast.transition(frame.progress, toast_icon_progress)
                    })
                    .when(!frame.exiting, |toast| {
                        toast.on_dismiss(cx.listener(|this, _, _, cx| this.dismiss_toast(cx)))
                    });
                div()
                    .absolute()
                    .right(px(20.0))
                    .bottom(px(20.0))
                    .child(toast)
            });

        let drag_overlay = self
            .drag_overlay
            .sample(now, self.reduced_motion)
            .map(|frame| {
                let backdrop_alpha = clamp_opacity(frame.progress);
                let card_offset = if self.reduced_motion {
                    0.0
                } else {
                    (1.0 - frame.progress) * 10.0
                };
                div()
                    .absolute()
                    .inset_0()
                    .on_drop(cx.listener(Self::handle_file_drop))
                    .bg(theme::rgb_with_alpha(0x11100e, 0.72 * backdrop_alpha))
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
                            .rounded(px(12.0))
                            .bg(theme::dark_panel())
                            .border_2()
                            .border_color(theme::vermilion())
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(10.0))
                            .child(svg_icon("icons/package.svg", 42.0, theme::vermilion()))
                            .child(
                                div()
                                    .text_size(px(20.0))
                                    .font_extrabold()
                                    .text_color(theme::paper())
                                    .child("松开以导入模组"),
                            )
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .text_color(theme::ink_muted())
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

        // 汇总本帧视图构建期间新启动的过渡（例如顶栏／侧栏滑块、同分类筛选 FLIP 补间、交互悬停／按压）。
        need_fast_frame |= self.interactions.is_active(now, self.reduced_motion);
        need_fast_frame |= self
            .header_nav_highlight
            .is_active(now, self.reduced_motion);
        need_fast_frame |= self
            .header_mod_actions_width
            .is_active(now, self.reduced_motion);
        need_fast_frame |= self.titlebar_tooltip.is_animating(now, self.reduced_motion);
        need_fast_frame |= match self.visible_page() {
            Some(AppPage::GameBanana | AppPage::AyakaMods) => {
                self.pages.community.as_ref().is_some_and(|page| {
                    page.read(cx).has_pending_motion(
                        now,
                        self.reduced_motion,
                        self.active_page == AppPage::GameBanana,
                    )
                })
            }
            Some(AppPage::Mods | AppPage::Logs | AppPage::Settings | AppPage::Workbench) | None => {
                false
            }
        };
        if self.window_visible && (need_fast_frame || self.fps_counter_active(cx)) {
            window.request_animation_frame();
        }

        let colors = modstudio_ui_kit::theme::ThemeManager::current(cx).colors;
        div()
            .relative()
            .size_full()
            .bg(colors.canvas)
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
            .when(top.is_none(), |root| {
                root.on_key_down(cx.listener(Self::handle_key_down))
            })
            .on_mouse_up(MouseButton::Left, cx.listener(Self::release_presses))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::release_presses))
            .on_drag_move(
                cx.listener(|this, _: &DragMoveEvent<ExternalPaths>, _, cx| {
                    if cx.global::<Session>().busy_activity.is_none()
                        && this.top_overlay.is_none()
                        && !this.drag_overlay.is_open()
                    {
                        this.drag_overlay
                            .open((), Instant::now(), this.reduced_motion);
                        this.sync_webview_airspace(cx);
                        cx.notify();
                    }
                }),
            )
            .on_file_drop_exit(cx.listener(|this, _, _, cx| {
                if this.drag_overlay.is_open() {
                    this.drag_overlay.close(Instant::now(), this.reduced_motion);
                    this.sync_webview_airspace(cx);
                    cx.notify();
                }
            }))
            .on_drop(cx.listener(Self::handle_file_drop))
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
                        .px(px(8.0))
                        .py(px(4.0))
                        .rounded(px(4.0))
                        .bg(theme::cream())
                        .text_color(theme::ink())
                        .border_1()
                        .border_color(theme::ink())
                        .text_size(px(11.0))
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
