use super::navigation::AppIntent;
use super::{AppPage, ModStudioApp, TitlebarTooltip};
use crate::app::Session;
use crate::assets::svg_icon_transformed;
use crate::graphics::{brand_barcode, brand_slash, launch_city_svg};
use crate::motion::InteractionHost as _;
use crate::motion::{InteractionSample, clamp_opacity};
use crate::theme;
use gpui::component::StyledExt as _;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    App, Bounds, Context, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _,
    Pixels, StatefulInteractiveElement as _, Styled as _, Transformation, Window,
    WindowControlArea, canvas, div, img, px, size,
};
use std::rc::Rc;
use std::time::Instant;

impl ModStudioApp {
    pub(super) fn render_app_header(
        &mut self,
        window: &Window,
        has_fps: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let is_fullscreen = window.is_fullscreen();
        let active_page = self.active_page;
        let busy = cx.global::<Session>().busy_activity.is_some();
        let has_game_path = !Session::config(cx).game_directory.trim().is_empty();
        let now = self.frame_now;
        let reduced = self.reduced_motion;

        // 将测得的顶栏导航按钮几何同步到 240ms 滑块状态机。
        let active_rect = self
            .header_nav_bounds
            .borrow()
            .relative_rect(active_page.nav_key());
        self.header_nav_highlight.sync_target(
            Some(active_page.nav_key()),
            active_rect,
            now,
            reduced,
        );
        let nav_highlight_rect = self.header_nav_highlight.sample(now, reduced);
        let has_highlight_slider = nav_highlight_rect.is_some();

        // 顶层 35px 品牌条（全屏隐藏；右侧预留 276px 供顶层悬浮 6 键窗口控制栏占位）
        let brand_strip = (!is_fullscreen).then(|| {
            let left_pad = if has_fps { px(72.0) } else { px(20.0) };
            div()
                .h(px(35.0))
                .w_full()
                .border_b_1()
                .border_color(theme::brand_strip_border())
                .flex()
                .items_center()
                .child(
                    div()
                        .flex_1()
                        .h_full()
                        .pl(left_pad)
                        .flex()
                        .items_center()
                        .window_control_area(WindowControlArea::Drag)
                        .child(
                            div()
                                .mr(px(4.0))
                                .text_size(px(18.0))
                                .line_height(px(18.0))
                                .font_black()
                                .text_color(theme::paper())
                                .child("Mod Studio"),
                        )
                        .child(brand_slash())
                        .child(brand_barcode())
                        .child(div().flex_1().h_full()),
                )
                .child(div().w(px(276.0)).h(px(35.0)).flex_shrink_0())
        });

        let nav = |page, cx: &mut Context<Self>| self.toolbar_item(page, has_highlight_slider, cx);

        let import_sample = self.interaction_sample("hdr-import-mod");
        let package_sample = self.interaction_sample("hdr-package-mod");
        let actions_width_t = self
            .header_mod_actions_width
            .value(now, reduced)
            .clamp(0.0, 1.0);
        let mod_actions_group = self.header_mod_actions.sample(now, reduced).map(|frame| {
            let alpha = clamp_opacity(frame.progress);
            let interactive = !frame.exiting;
            let container_w = 204.0 * actions_width_t;
            let import_bg = theme::lerp_hsla(
                theme::vermilion(),
                theme::vermilion_hover(),
                import_sample.hover_fast,
            );
            let import_inset = import_sample.press_inset(reduced);
            let import_scale = import_sample.press_scale(reduced);
            let pkg_bg = theme::lerp_hsla(
                theme::cream(),
                theme::sand_pill(),
                package_sample.hover_fast,
            );
            let pkg_inset = package_sample.press_inset(reduced);
            let pkg_scale = package_sample.press_scale(reduced);

            div()
                .w(px(container_w))
                .overflow_hidden()
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_end()
                .child(
                    div()
                        .opacity(alpha)
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .child(
                            div()
                                .id("hdr-import-mod")
                                .debug_selector(|| "hdr-import-mod".into())
                                .relative()
                                .h(px(38.0))
                                .w(px(88.0))
                                .when(interactive, |b| {
                                    b.cursor_pointer()
                                        .on_hover(Self::bind_hover(cx, "hdr-import-mod"))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            Self::bind_press_down(cx, "hdr-import-mod"),
                                        )
                                        .on_mouse_up(
                                            MouseButton::Left,
                                            Self::bind_press_up(cx, "hdr-import-mod"),
                                        )
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.pick_and_enqueue_archives(window, cx);
                                        }))
                                })
                                .child(
                                    div()
                                        .absolute()
                                        .inset(px(import_inset))
                                        .rounded(px(6.0))
                                        .bg(import_bg)
                                        .border_1()
                                        .border_color(theme::border_control())
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .gap(px(8.0))
                                        .text_size(px(14.0))
                                        .font_semibold()
                                        .text_color(theme::cream())
                                        .child(svg_icon_transformed(
                                            "icons/import.svg",
                                            16.0,
                                            theme::cream(),
                                            Transformation::scale(size(import_scale, import_scale)),
                                        ))
                                        .child("导入"),
                                ),
                        )
                        .child(
                            div()
                                .id("hdr-package-mod")
                                .debug_selector(|| "hdr-package-mod".into())
                                .relative()
                                .h(px(38.0))
                                .w(px(88.0))
                                .when(interactive, |b| {
                                    b.cursor_pointer()
                                        .on_hover(Self::bind_hover(cx, "hdr-package-mod"))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            Self::bind_press_down(cx, "hdr-package-mod"),
                                        )
                                        .on_mouse_up(
                                            MouseButton::Left,
                                            Self::bind_press_up(cx, "hdr-package-mod"),
                                        )
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.pick_and_open_package_import(window, cx);
                                        }))
                                })
                                .child(
                                    div()
                                        .absolute()
                                        .inset(px(pkg_inset))
                                        .rounded(px(6.0))
                                        .bg(pkg_bg)
                                        .border_1()
                                        .border_color(theme::border_control())
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .gap(px(8.0))
                                        .text_size(px(14.0))
                                        .font_semibold()
                                        .text_color(theme::ink())
                                        .child(svg_icon_transformed(
                                            "icons/package.svg",
                                            16.0,
                                            theme::ink(),
                                            Transformation::scale(size(pkg_scale, pkg_scale)),
                                        ))
                                        .child("打包"),
                                ),
                        )
                        .child(toolbar_divider()),
                )
        });

        let animate_city =
            self.window_visible && self.window_active && !self.chrome_hidden && !reduced;
        let launch_disabled = busy || !has_game_path;
        let launch_sample = self.interaction_sample("hdr-launch-game");
        let launch_bg = theme::lerp_hsla(
            theme::cream(),
            theme::sand_pill(),
            if launch_disabled {
                0.0
            } else {
                launch_sample.hover_fast
            },
        );
        let launch_inset = if launch_disabled {
            0.0
        } else {
            launch_sample.press_inset(reduced)
        };
        let launch_scale = if launch_disabled {
            1.0
        } else {
            launch_sample.press_scale(reduced)
        };
        let launch_btn = div()
            .id("hdr-launch-game")
            .debug_selector(|| "hdr-launch-game".into())
            .relative()
            .h(px(38.0))
            .w(px(122.0))
            .flex_shrink_0()
            .opacity(if launch_disabled { 0.55 } else { 1.0 })
            .when(!launch_disabled, |b| {
                b.cursor_pointer()
                    .on_hover(Self::bind_hover(cx, "hdr-launch-game"))
                    .on_mouse_down(
                        MouseButton::Left,
                        Self::bind_press_down(cx, "hdr-launch-game"),
                    )
                    .on_mouse_up(
                        MouseButton::Left,
                        Self::bind_press_up(cx, "hdr-launch-game"),
                    )
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.launch_game(window, cx);
                    }))
            })
            .child(
                div()
                    .absolute()
                    .inset(px(launch_inset))
                    .overflow_hidden()
                    .rounded(px(6.0))
                    .bg(launch_bg)
                    .border_1()
                    .border_color(theme::paper())
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(9.0))
                    .child(launch_city_svg(animate_city))
                    .child(div().relative().child(svg_icon_transformed(
                        "icons/play.svg",
                        17.0,
                        theme::ink(),
                        Transformation::scale(size(launch_scale, launch_scale)),
                    )))
                    .child(
                        div()
                            .relative()
                            .text_size(px(14.0))
                            .font_extrabold()
                            .text_color(theme::ink())
                            .child("启动游戏"),
                    ),
            );

        let container_collector = Rc::clone(&self.header_nav_bounds);
        let global_toolbar = div()
            .w_full()
            .px(px(16.0))
            .pt(px(11.0))
            .pb(px(12.0))
            .border_b_1()
            .border_color(theme::paper())
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(px(12.0))
            .gap_y(px(8.0))
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        canvas(
                            |_, _, _| (),
                            move |bounds: Bounds<Pixels>, _, window, cx| {
                                container_collector.borrow_mut().container = Some(bounds);
                                if let Some(rect) = nav_highlight_rect {
                                    let accent = modstudio_ui_kit::theme::ThemeManager::current(cx)
                                        .colors
                                        .accent;
                                    crate::graphics::paint_nav_highlight(
                                        window, bounds, rect, accent,
                                    );
                                }
                            },
                        )
                        .absolute()
                        .inset_0(),
                    )
                    .child(nav(AppPage::Mods, cx))
                    .child(nav(AppPage::Workbench, cx))
                    .child(toolbar_divider())
                    .child(nav(AppPage::GameBanana, cx))
                    .child(nav(AppPage::AyakaMods, cx))
                    .child(toolbar_divider())
                    .child(nav(AppPage::Logs, cx))
                    .child(nav(AppPage::Settings, cx)),
            )
            .child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .ml_auto()
                    .items_center()
                    .gap(px(12.0))
                    .when_some(mod_actions_group, |r, g| r.child(g))
                    .child(launch_btn),
            );

        div()
            .flex_shrink_0()
            .w_full()
            .bg(theme::surface_ink())
            .text_color(theme::paper())
            .flex()
            .flex_col()
            .when_some(brand_strip, |hdr, strip| hdr.child(strip))
            .child(global_toolbar)
    }

    fn toolbar_item(
        &self,
        target: AppPage,
        has_highlight_slider: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let id = target.nav_key();
        let active = self.active_page;
        let reduced_motion = self.reduced_motion;
        let sample = self.interaction_sample(id);
        let bounds_collector = Rc::clone(&self.header_nav_bounds);
        let scale = sample.press_scale(reduced_motion);
        let svg_icon = |path| {
            svg_icon_transformed(
                path,
                19.0,
                theme::paper(),
                Transformation::scale(size(scale, scale)),
            )
            .into_any_element()
        };
        let brand_icon = |image| {
            div()
                .size(px(19.0))
                .flex()
                .items_center()
                .justify_center()
                .when_some(image, |el, icon: std::sync::Arc<gpui::RenderImage>| {
                    el.child(img(icon).size(px(19.0 * scale)))
                })
                .into_any_element()
        };
        let (label, icon) = match target {
            AppPage::Mods => ("模组库", svg_icon("icons/package.svg")),
            AppPage::Workbench => ("工作台", svg_icon("icons/wrench.svg")),
            AppPage::GameBanana => (
                "GameBanana",
                brand_icon(self.brand_images.gamebanana_icon.clone()),
            ),
            AppPage::AyakaMods => (
                "AyakaMods",
                brand_icon(self.brand_images.ayakamods_icon.clone()),
            ),
            AppPage::Logs => ("运行日志", svg_icon("icons/file-text.svg")),
            AppPage::Settings => ("设置", svg_icon("icons/settings.svg")),
        };
        let is_active = target == active;
        let hover_bg = if is_active {
            if has_highlight_slider {
                gpui::transparent_black()
            } else {
                theme::vermilion()
            }
        } else {
            theme::nav_hover().opacity(sample.hover_fast)
        };
        let press_inset = sample.press_inset(reduced_motion);

        let press_shift_y = if reduced_motion {
            0.0
        } else {
            sample.press * 0.6
        };

        div()
            .debug_selector(move || id.into())
            .id(id)
            .relative()
            .h(px(40.0))
            .px(px(17.0))
            .rounded(px(6.0))
            .cursor_pointer()
            .on_hover(ModStudioApp::bind_hover(cx, id))
            .on_mouse_down(MouseButton::Left, ModStudioApp::bind_press_down(cx, id))
            .on_mouse_up(MouseButton::Left, ModStudioApp::bind_press_up(cx, id))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.dispatch(AppIntent::Navigate(target), window, cx);
            }))
            .flex()
            .items_center()
            .justify_center()
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds: Bounds<Pixels>, _, _, _| {
                        bounds_collector.borrow_mut().items.insert(id, bounds);
                    },
                )
                .absolute()
                .inset_0(),
            )
            .child(
                div()
                    .absolute()
                    .inset(px(press_inset))
                    .rounded(px(6.0))
                    .bg(hover_bg),
            )
            .child(
                div()
                    .relative()
                    .top(px(press_shift_y))
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(9.0))
                    .text_size(px(17.0))
                    .font_extrabold()
                    .text_color(theme::paper())
                    .child(icon)
                    .child(label),
            )
    }
}

fn toolbar_divider() -> impl IntoElement + use<> {
    div()
        .w(px(1.0))
        .h(px(38.0))
        .mx(px(2.0))
        .bg(theme::rgb_with_alpha(0xd4ccbf, 0.6))
        .flex_shrink_0()
}

/// 标题栏专用 6 键矢量控制按钮（46×35px，14×14 原版 SVG，140ms 平滑悬停变色＋自定义动画悬浮提示）。
#[allow(clippy::too_many_arguments)]
pub(super) fn window_control_btn(
    id: &'static str,
    svg_path: &'static str,
    tooltip: &'static str,
    tooltip_right_offset: f32,
    is_close: bool,
    sample: InteractionSample,
    reduced_motion: bool,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement {
    let target_bg = if is_close {
        theme::vermilion()
    } else {
        theme::window_control_hover()
    };
    let bg = theme::lerp_hsla(gpui::transparent_black(), target_bg, sample.hover_fast);
    let icon_scale = sample.press_scale(reduced_motion);

    div()
        .debug_selector(move || id.into())
        .id(id)
        .w(px(46.0))
        .h(px(35.0))
        .bg(bg)
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .on_hover(cx.listener(move |this, &hovered: &bool, _, cx| {
            let now = Instant::now();
            this.interactions
                .set_hover(id, hovered, now, this.reduced_motion);
            if hovered {
                this.titlebar_tooltip.open(
                    TitlebarTooltip {
                        key: id,
                        text: tooltip,
                        right_offset: tooltip_right_offset,
                    },
                    now,
                    this.reduced_motion,
                );
            } else if this.titlebar_tooltip.value().is_some_and(|t| t.key == id) {
                this.titlebar_tooltip.close(now, this.reduced_motion);
            }
            cx.notify();
        }))
        .on_mouse_down(MouseButton::Left, ModStudioApp::bind_press_down(cx, id))
        .on_mouse_up(MouseButton::Left, ModStudioApp::bind_press_up(cx, id))
        .on_click(on_click)
        .child(svg_icon_transformed(
            svg_path,
            14.0,
            theme::paper(),
            Transformation::scale(size(icon_scale, icon_scale)),
        ))
}
