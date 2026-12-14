//! ModStudio Phase 0 GPUI 验证主窗体：无边框 6 键标题栏、策略 A 背景层、拖放／IME、WebView2 与 wgpu 2D 预览。

extern crate gpui_kit as gpui;

pub mod hosted_webview;
pub mod theme;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::component::button::{Button, ButtonVariants as _};
use gpui::component::input::{Input, InputState};
use gpui::component::tooltip::Tooltip;
use gpui::component::{Sizable as _, StyledExt as _, TitleBar};
use gpui::prelude::FluentBuilder as _;
use gpui::{
    App, AppContext as _, Context, Entity, ExternalPaths, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, Render, RenderImage,
    SharedString, StatefulInteractiveElement as _, Styled as _, TaskExt as _, Window, WindowBounds,
    WindowControlArea, WindowOptions, div, img, px, size,
};
use image::{Frame, RgbaImage};
use modstudio_core::background_client::{
    BackgroundClientEvent, BackgroundClientHandle, DecodedBackgroundFrame, spawn_background_client,
};
use modstudio_render::{SpineOffscreenRenderer, SpineVertex};
use smallvec::smallvec;
use smart_background_protocol::ViewportSize;
use tracing::{info, warn};

use crate::hosted_webview::HostedWebView;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveTab {
    Overview,
    AyakaMods,
    ModelViewer,
    SpinePreview,
}

struct BackgroundVisual {
    generation: u64,
    path: PathBuf,
    image: Arc<RenderImage>,
    debug_overlay: Option<Arc<RenderImage>>,
    debug_status: String,
}

struct SpinePreviewState {
    adapter_name: String,
    last_render_ms: f64,
    frame: Option<Arc<RenderImage>>,
    error: Option<String>,
}

/// Phase 0 综合能力验证视图。
pub struct ModStudioApp {
    focus_handle: FocusHandle,
    active_tab: ActiveTab,
    chrome_hidden: bool,
    modal_open: bool,
    debug_overlay_enabled: bool,
    bg_connected: bool,
    bg_image_count: usize,
    bg_handle: BackgroundClientHandle,
    bg_visual: Option<BackgroundVisual>,
    dropped_files: Vec<PathBuf>,
    ime_input: Entity<InputState>,
    ayakamods_webview: Option<HostedWebView>,
    model_webview: Option<HostedWebView>,
    webview_error: Option<String>,
    spine_state: SpinePreviewState,
}

impl ModStudioApp {
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        runtime: tokio::runtime::Handle,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        let ime_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("在此使用中文输入法测试 IME 组合态输入……")
        });

        let (bg_handle, mut bg_rx) = {
            let _guard = runtime.enter();
            spawn_background_client(None, ViewportSize::DEFAULT)
        };

        // 后台轮询命名管道事件并推送至 GPUI 视图刷新。
        cx.spawn(async move |this, cx| {
            while let Some(event) = bg_rx.recv().await {
                let updated = this.update(cx, |view, cx| {
                    view.apply_background_event(event);
                    cx.notify();
                });
                if updated.is_err() {
                    break;
                }
            }
        })
        .detach();

        let spine_state = render_initial_spine_preview();

        Self {
            focus_handle,
            active_tab: ActiveTab::Overview,
            chrome_hidden: false,
            modal_open: false,
            debug_overlay_enabled: false,
            bg_connected: false,
            bg_image_count: 0,
            bg_handle,
            bg_visual: None,
            dropped_files: Vec::new(),
            ime_input,
            ayakamods_webview: None,
            model_webview: None,
            webview_error: None,
            spine_state,
        }
    }

    fn apply_background_event(&mut self, event: BackgroundClientEvent) {
        match event {
            BackgroundClientEvent::Connected { image_count, .. } => {
                self.bg_connected = true;
                self.bg_image_count = image_count;
            }
            BackgroundClientEvent::Disconnected => {
                self.bg_connected = false;
            }
            BackgroundClientEvent::Cleared => {
                self.bg_visual = None;
            }
            BackgroundClientEvent::Frame(frame) => {
                self.bg_connected = true;
                self.bg_visual = decode_frame_to_render_image(frame);
            }
        }
    }

    fn ensure_webview_for_tab(
        &mut self,
        tab: ActiveTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match tab {
            ActiveTab::AyakaMods if self.ayakamods_webview.is_none() => {
                match HostedWebView::build_ayakamods(window, cx) {
                    Ok(hosted) => {
                        self.ayakamods_webview = Some(hosted);
                        self.webview_error = None;
                    }
                    Err(error) => {
                        warn!("创建 AyakaMods WebView2 失败：{error:#}");
                        self.webview_error = Some(format!("{error:#}"));
                    }
                }
            }
            ActiveTab::ModelViewer if self.model_webview.is_none() => {
                match HostedWebView::build_offline_model_viewer(window, cx) {
                    Ok(hosted) => {
                        self.model_webview = Some(hosted);
                        self.webview_error = None;
                    }
                    Err(error) => {
                        warn!("创建离线 3D WebView2 失败：{error:#}");
                        self.webview_error = Some(format!("{error:#}"));
                    }
                }
            }
            _ => {}
        }
    }

    fn sync_webview_airspace(&self, cx: &mut Context<Self>) {
        let show_ayaka =
            !self.chrome_hidden && !self.modal_open && self.active_tab == ActiveTab::AyakaMods;
        let show_model =
            !self.chrome_hidden && !self.modal_open && self.active_tab == ActiveTab::ModelViewer;

        if let Some(hosted) = &self.ayakamods_webview {
            hosted.sync_visibility(show_ayaka, cx);
        }
        if let Some(hosted) = &self.model_webview {
            hosted.sync_visibility(show_model, cx);
        }
    }

    fn switch_tab(&mut self, tab: ActiveTab, window: &mut Window, cx: &mut Context<Self>) {
        self.active_tab = tab;
        self.ensure_webview_for_tab(tab, window, cx);
        self.sync_webview_airspace(cx);
        cx.notify();
    }

    fn open_current_background_file(&self) {
        let Some(visual) = &self.bg_visual else {
            return;
        };
        let _ = std::process::Command::new("explorer.exe")
            .arg(format!("/select,{}", visual.path.display()))
            .spawn();
    }

    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event.keystroke.key.as_str() {
            "f9" => {
                self.chrome_hidden = !self.chrome_hidden;
                self.sync_webview_airspace(cx);
                cx.notify();
            }
            "f10" => {
                self.open_current_background_file();
            }
            "f11" => {
                window.toggle_fullscreen();
            }
            "f12" => {
                self.debug_overlay_enabled = !self.debug_overlay_enabled;
                self.bg_handle.set_debug_overlay(self.debug_overlay_enabled);
                cx.notify();
            }
            "down" if !self.modal_open => {
                self.bg_handle.next_background();
            }
            _ => {}
        }
    }

    /// 渲染窗口标题栏：顶部空白区域可拖动，右上角 6 按钮严格遵守仅此 6 键配悬浮提示的约定。
    fn render_title_bar(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let is_maximized = window.is_maximized();
        let chrome_hidden = self.chrome_hidden;

        div()
            .flex()
            .items_center()
            .justify_between()
            .h(px(36.0))
            .w_full()
            .px_3()
            .bg(theme::surface_ink())
            .text_color(theme::paper())
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .flex()
                    .items_center()
                    .gap_2()
                    .window_control_area(WindowControlArea::Drag)
                    .child(
                        div()
                            .text_sm()
                            .font_semibold()
                            .child("ModStudio — Rust ＋ GPUI Phase 0 验证台"),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(title_control_button(
                        "win-toggle-chrome",
                        if chrome_hidden { "显" } else { "隐" },
                        if chrome_hidden {
                            "显示界面（F9）"
                        } else {
                            "隐藏界面（F9）"
                        },
                        cx.listener(|this, _, _, cx| {
                            this.chrome_hidden = !this.chrome_hidden;
                            this.sync_webview_airspace(cx);
                            cx.notify();
                        }),
                    ))
                    .child(title_control_button(
                        "win-open-bg",
                        "图",
                        "打开当前背景图文件（F10）",
                        cx.listener(|this, _, _, _| {
                            this.open_current_background_file();
                        }),
                    ))
                    .child(title_control_button(
                        "win-fullscreen",
                        "全",
                        "切换全屏（F11）",
                        cx.listener(|_, _, window, _| {
                            window.toggle_fullscreen();
                        }),
                    ))
                    .child(title_control_button(
                        "win-minimize",
                        "—",
                        "最小化",
                        cx.listener(|this, _, window, _| {
                            this.bg_handle.set_suspended(true);
                            window.minimize_window();
                        }),
                    ))
                    .child(title_control_button(
                        "win-maximize",
                        if is_maximized { "❐" } else { "□" },
                        if is_maximized { "还原" } else { "最大化" },
                        cx.listener(|_, _, window, _| {
                            window.zoom_window();
                        }),
                    ))
                    .child(title_control_button(
                        "win-close",
                        "×",
                        "关闭",
                        cx.listener(|_, _, window, _| {
                            window.remove_window();
                        }),
                    )),
            )
    }

    fn render_overview_panel(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let bg_status = if self.bg_connected {
            match &self.bg_visual {
                Some(visual) => format!(
                    "已连接 SmartBackground（图库 {} 张，第 {} 代：{}，{}）",
                    self.bg_image_count,
                    visual.generation,
                    visual.path.display(),
                    visual.debug_status
                ),
                None => format!("已连接 SmartBackground（图库 {} 张）", self.bg_image_count),
            }
        } else {
            "未检测到 SmartBackground 服务（静默降级为暖白底色，后台自动重连）".to_string()
        };

        let dropped_text = if self.dropped_files.is_empty() {
            "请从资源管理器拖放任意 .zip／.rar／.7z 文件到窗口任意位置以验证外部拖放。".to_string()
        } else {
            self.dropped_files
                .iter()
                .map(|path| path.display().to_string())
                .collect::<Vec<_>>()
                .join("\n")
        };

        div()
            .flex()
            .flex_col()
            .gap_4()
            .p_5()
            .size_full()
            .child(
                div()
                    .p_4()
                    .rounded(px(8.0))
                    .bg(theme::surface_cream())
                    .border_1()
                    .border_color(theme::rule())
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .text_sm()
                            .font_semibold()
                            .child("1. SmartBackground 命名管道联调（策略 A）"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme::muted_ink())
                            .child(bg_status),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                Button::new("btn-next-bg")
                                    .primary()
                                    .small()
                                    .label("切换背景（↓）")
                                    .on_click(cx.listener(|this, _, _, _| {
                                        this.bg_handle.next_background();
                                    })),
                            )
                            .child(
                                Button::new("btn-debug-overlay")
                                    .secondary()
                                    .small()
                                    .label(if self.debug_overlay_enabled {
                                        "关闭调试线框（F12）"
                                    } else {
                                        "开启调试线框（F12）"
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.debug_overlay_enabled = !this.debug_overlay_enabled;
                                        this.bg_handle
                                            .set_debug_overlay(this.debug_overlay_enabled);
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("btn-test-modal")
                                    .secondary()
                                    .small()
                                    .label("测试防遮挡弹层")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.modal_open = true;
                                        this.sync_webview_airspace(cx);
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            .child(
                div()
                    .p_4()
                    .rounded(px(8.0))
                    .bg(theme::surface_cream())
                    .border_1()
                    .border_color(theme::rule())
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .text_sm()
                            .font_semibold()
                            .child("2. Windows 中文输入法（IME）验证"),
                    )
                    .child(Input::new(&self.ime_input)),
            )
            .child(
                div()
                    .p_4()
                    .rounded(px(8.0))
                    .bg(theme::surface_cream())
                    .border_1()
                    .border_color(theme::rule())
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .text_sm()
                            .font_semibold()
                            .child("3. Win32 外部文件拖放验证"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme::muted_ink())
                            .child(dropped_text),
                    ),
            )
    }

    fn render_spine_panel(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let info_line = match &self.spine_state.error {
            Some(err) => format!("wgpu 离屏渲染初始化失败：{err}"),
            None => format!(
                "适配器：{} ｜ 最近单帧渲染＋BGRA 回读耗时：{:.2} 毫秒",
                self.spine_state.adapter_name, self.spine_state.last_render_ms
            ),
        };

        div()
            .flex()
            .flex_col()
            .gap_3()
            .p_5()
            .size_full()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().text_sm().font_semibold().child(info_line))
                    .child(
                        Button::new("btn-rerender-spine")
                            .primary()
                            .small()
                            .label("重绘离屏帧")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.spine_state = render_initial_spine_preview();
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .rounded(px(8.0))
                    .bg(theme::surface_ink())
                    .flex()
                    .items_center()
                    .justify_center()
                    .overflow_hidden()
                    .when_some(self.spine_state.frame.clone(), |el, frame| {
                        el.child(img(frame).w(px(640.0)).h(px(360.0)))
                    }),
            )
    }
}

impl Focusable for ModStudioApp {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for ModStudioApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_webview_airspace(cx);

        let title_bar = self.render_title_bar(window, cx);
        let active_tab = self.active_tab;
        let overview_btn = render_nav_button(
            "tab-overview",
            "总览与拖放／IME",
            ActiveTab::Overview,
            active_tab == ActiveTab::Overview,
            cx,
        );
        let ayaka_btn = render_nav_button(
            "tab-ayaka",
            "AyakaMods（WebView2）",
            ActiveTab::AyakaMods,
            active_tab == ActiveTab::AyakaMods,
            cx,
        );
        let model_btn = render_nav_button(
            "tab-model",
            "离线 3D 预览（WebView2）",
            ActiveTab::ModelViewer,
            active_tab == ActiveTab::ModelViewer,
            cx,
        );
        let spine_btn = render_nav_button(
            "tab-spine",
            "Spine 2D（wgpu）",
            ActiveTab::SpinePreview,
            active_tab == ActiveTab::SpinePreview,
            cx,
        );
        let content_area = match active_tab {
            ActiveTab::Overview => self.render_overview_panel(cx).into_any_element(),
            ActiveTab::SpinePreview => self.render_spine_panel(cx).into_any_element(),
            ActiveTab::AyakaMods => {
                if let Some(hosted) = &self.ayakamods_webview {
                    let count = hosted.intercepted_downloads().len();
                    div()
                        .flex()
                        .flex_col()
                        .size_full()
                        .child(
                            div()
                                .px_4()
                                .py_1()
                                .bg(theme::peach())
                                .text_xs()
                                .child(format!(
                                    "已挂载域名白名单与下载拦截器（已拦截压缩包 {} 次）",
                                    count
                                )),
                        )
                        .child(div().flex_1().size_full().child(hosted.entity().clone()))
                        .into_any_element()
                } else {
                    div()
                        .p_6()
                        .child(
                            self.webview_error
                                .clone()
                                .unwrap_or_else(|| "正在初始化 AyakaMods WebView2……".to_string()),
                        )
                        .into_any_element()
                }
            }
            ActiveTab::ModelViewer => {
                if let Some(hosted) = &self.model_webview {
                    div()
                        .size_full()
                        .child(hosted.entity().clone())
                        .into_any_element()
                } else {
                    div()
                        .p_6()
                        .child(
                            self.webview_error
                                .clone()
                                .unwrap_or_else(|| "正在初始化离线 3D WebView2……".to_string()),
                        )
                        .into_any_element()
                }
            }
        };

        div()
            .relative()
            .size_full()
            .bg(theme::paper())
            .text_color(theme::ink())
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                this.dropped_files = paths.paths().to_vec();
                info!("收到外部拖放文件 {} 个", this.dropped_files.len());
                cx.notify();
            }))
            // 底层：策略 A 本地无损背景图与可选调试线框。
            .when_some(self.bg_visual.as_ref(), |root, visual| {
                root.child(
                    div()
                        .absolute()
                        .inset_0()
                        .overflow_hidden()
                        .child(img(visual.image.clone()).size_full())
                        .when_some(visual.debug_overlay.clone(), |layer, overlay| {
                            layer.child(img(overlay).absolute().inset_0().size_full())
                        }),
                )
            })
            // 背景半透明暖白色彩遮罩。
            .when(!self.chrome_hidden, |root| {
                root.child(
                    div()
                        .absolute()
                        .inset_0()
                        .bg(theme::background_mask(0.50)),
                )
            })
            // 顶层窗口框架与内容。
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .size_full()
                    .child(title_bar)
                    .when(!self.chrome_hidden, |shell| {
                        shell
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .px_4()
                                    .py_2()
                                    .bg(theme::surface_paper())
                                    .border_b_1()
                                    .border_color(theme::rule())
                                    .child(
                                        div()
                                            .flex()
                                            .gap_2()
                                            .child(overview_btn)
                                            .child(ayaka_btn)
                                            .child(model_btn)
                                            .child(spine_btn),
                                    )
                                    .when(active_tab == ActiveTab::AyakaMods, |bar| {
                                        bar.child(
                                            Button::new("btn-reload-ayaka")
                                                .secondary()
                                                .small()
                                                .label("刷新社区页")
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    if let Some(wv) = &this.ayakamods_webview {
                                                        wv.reload(cx);
                                                    }
                                                })),
                                        )
                                    }),
                            )
                            .child(div().flex_1().min_h_0().w_full().child(content_area))
                    }),
            )
            // Airspace Guard 弹层验证对话框（打开时 WebView2 已自动隐藏，确保零遮挡）。
            .when(self.modal_open, |root| {
                root.child(
                    div()
                        .absolute()
                        .inset_0()
                        .bg(gpui::rgba(0x20201e99))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .w(px(420.0))
                                .p_5()
                                .rounded(px(8.0))
                                .bg(theme::surface_cream())
                                .border_1()
                                .border_color(theme::rule())
                                .flex()
                                .flex_col()
                                .gap_3()
                                .child(div().text_base().font_semibold().child("WebView2 防空域遮挡确认"))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme::muted_ink())
                                        .child("打开此弹窗时，底层 WebView2 子窗口已自动隐藏，关闭后即时恢复。"),
                                )
                                .child(
                                    div().flex().justify_end().child(
                                        Button::new("btn-close-modal")
                                            .primary()
                                            .small()
                                            .label("关闭弹层")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.modal_open = false;
                                                this.sync_webview_airspace(cx);
                                                cx.notify();
                                            })),
                                    ),
                                ),
                        ),
                )
            })
    }
}

/// 顶部标签页导航按钮（不添加悬浮提示）。
fn render_nav_button(
    id: &'static str,
    label: &'static str,
    tab: ActiveTab,
    active: bool,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<> {
    let btn = Button::new(id).small().label(label);
    let btn = if active {
        btn.primary()
    } else {
        btn.secondary()
    };
    btn.on_click(cx.listener(move |this, _, window, cx| {
        this.switch_tab(tab, window, cx);
    }))
}

/// 标题栏专用控制按钮：仅窗口标题栏 6 键允许挂载 Tooltip。
fn title_control_button(
    id: &'static str,
    label: &'static str,
    tooltip: &'static str,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let tip = SharedString::from(tooltip);
    div()
        .id(id)
        .w(px(30.0))
        .h(px(26.0))
        .rounded(px(4.0))
        .flex()
        .items_center()
        .justify_center()
        .text_xs()
        .text_color(theme::paper())
        .hover(|style| style.bg(theme::vermilion()))
        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
        .on_click(on_click)
        .child(label)
}

fn decode_frame_to_render_image(frame: DecodedBackgroundFrame) -> Option<BackgroundVisual> {
    let buffer = RgbaImage::from_raw(frame.width, frame.height, frame.bgra_pixels)?;
    let image = Arc::new(RenderImage::new(smallvec![Frame::new(buffer)]));
    let debug_overlay = frame.debug_overlay_png.and_then(|png_bytes| {
        let decoded = image::load_from_memory(&png_bytes).ok()?.to_rgba8();
        let (w, h) = (decoded.width(), decoded.height());
        let mut bgra = decoded.into_raw();
        for px_bytes in bgra.as_chunks_mut::<4>().0 {
            px_bytes.swap(0, 2);
        }
        let buf = RgbaImage::from_raw(w, h, bgra)?;
        Some(Arc::new(RenderImage::new(smallvec![Frame::new(buf)])))
    });

    Some(BackgroundVisual {
        generation: frame.generation,
        path: frame.path,
        image,
        debug_overlay,
        debug_status: frame.debug_status,
    })
}

fn render_initial_spine_preview() -> SpinePreviewState {
    match SpineOffscreenRenderer::new() {
        Ok(renderer) => {
            let started = Instant::now();
            let vertices = [
                SpineVertex {
                    pos: [0.0, 0.72],
                    color: [0.808, 0.243, 0.208, 1.0],
                },
                SpineVertex {
                    pos: [-0.68, -0.62],
                    color: [0.953, 0.937, 0.902, 1.0],
                },
                SpineVertex {
                    pos: [0.68, -0.62],
                    color: [0.808, 0.243, 0.208, 1.0],
                },
            ];
            match renderer.render_triangles(640, 360, &vertices) {
                Ok(offscreen) => {
                    let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
                    let frame = RgbaImage::from_raw(
                        offscreen.width,
                        offscreen.height,
                        offscreen.bgra_pixels,
                    )
                    .map(|buf| Arc::new(RenderImage::new(smallvec![Frame::new(buf)])));
                    SpinePreviewState {
                        adapter_name: renderer.adapter_name().to_string(),
                        last_render_ms: elapsed_ms,
                        frame,
                        error: None,
                    }
                }
                Err(error) => SpinePreviewState {
                    adapter_name: renderer.adapter_name().to_string(),
                    last_render_ms: 0.0,
                    frame: None,
                    error: Some(format!("{error:#}")),
                },
            }
        }
        Err(error) => SpinePreviewState {
            adapter_name: "不可用".to_string(),
            last_render_ms: 0.0,
            frame: None,
            error: Some(format!("{error:#}")),
        },
    }
}

/// 启动 ModStudio Phase 0 桌面窗口。
pub fn run_app(runtime: tokio::runtime::Handle) {
    gpui::application()
        .with_assets(gpui::assets::Assets)
        .run(move |cx| {
            gpui::init(cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::centered(
                    None,
                    size(px(1200.0), px(780.0)),
                    cx,
                )),
                window_min_size: Some(size(px(940.0), px(600.0))),
                ..TitleBar::window_options()
            };
            let runtime_handle = runtime.clone();
            gpui::open_window(options, cx, move |window, cx| {
                cx.new(|cx| ModStudioApp::new(window, cx, runtime_handle))
            })
            .detach_and_log_err(cx);

            // 若配置了自动退出烟测秒数，便于 CI 无人值守验证窗口启动链路。
            if let Ok(secs) = std::env::var("MODSTUDIO_SMOKE_EXIT_SECS")
                && let Ok(seconds) = secs.parse::<u64>()
            {
                cx.spawn(async move |cx| {
                    cx.background_executor()
                        .timer(Duration::from_secs(seconds))
                        .await;
                    cx.update(|cx| cx.quit());
                })
                .detach();
            }
        });
}
