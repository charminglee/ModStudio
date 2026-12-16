use super::CommunityPage;
use crate::ModStudioApp;
use crate::assets::{spinning_loader_icon, svg_icon};
use crate::integrations::webview::WebViewSlot;
use crate::motion::{clamp_opacity, content_in_offset_y};
use gpui::component::StyledExt as _;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    Context, InteractiveElement as _, IntoElement, ObjectFit, ParentElement as _, Render,
    StatefulInteractiveElement as _, Styled as _, StyledImage as _, Window, div, img, px,
    uniform_list,
};
use modstudio_ui_kit::button::{Button, ButtonSize};
use modstudio_ui_kit::form::TextInput;
use modstudio_ui_kit::theme::ThemeManager;

use std::time::Instant;

impl Render for CommunityPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        render_gamebanana_page(self, cx)
    }
}
/// 渲染独立 GameBanana 社区页（严格对齐原版：像素字标 ＋ 始终 4 列纵卡网格，详情弹窗与下载抽屉由统一浮层栈挂载）。
pub fn render_gamebanana_page(
    app: &mut CommunityPage,
    cx: &mut Context<CommunityPage>,
) -> impl IntoElement + use<> {
    let colors = ThemeManager::current(cx).colors;
    let cur_page = app.page;
    let wordmark = app.brand_images.gamebanana_wordmark.clone();

    let search_box = div()
        .flex_1()
        .min_w(px(150.))
        .max_w(px(340.))
        .child(TextInput::new(&app.search_input).leading_icon("icons/search.svg"));

    let drawer_btn = Button::new("gb-open-drawer")
        .icon_only("icons/download.svg", "下载任务")
        .on_click(cx.listener(|this, _, _, cx| {
            this.toggle_drawer(Instant::now(), this.reduced_motion);
            cx.notify();
        }));

    let reload_btn = Button::new("btn-reload-gb")
        .icon_only("icons/refresh-cw.svg", "刷新模组列表")
        .disabled(app.loading_list)
        .on_click(cx.listener(move |this, _, _, cx| {
            this.load_gamebanana_page(cur_page, cx);
        }));

    let heading_left = div()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(match wordmark {
            Some(wm) => img(wm).w(px(318.0)).h(px(32.0)).into_any_element(),
            None => div()
                .text_size(px(30.0))
                .font_black()
                .text_color(colors.text)
                .child("GameBanana")
                .into_any_element(),
        })
        .child(
            div()
                .text_size(px(12.0))
                .text_color(colors.help)
                .child("浏览 Neverness To Everness 社区模组。"),
        );

    let list_view = render_gamebanana_list(app, cx);
    let page_p = app.entry_progress;
    let page_alpha = clamp_opacity(page_p);
    let page_offset_y = if app.reduced_motion {
        0.0
    } else {
        content_in_offset_y(page_p)
    };

    div()
        .relative()
        .flex()
        .flex_col()
        .size_full()
        .min_h_0()
        .px(px(22.0))
        .pb(px(18.0))
        .bg(colors.page)
        .child(
            div()
                .relative()
                .top(px(page_offset_y))
                .opacity(page_alpha)
                .flex_shrink_0()
                .pt(px(25.0))
                .pb(px(20.0))
                .border_b_1()
                .border_color(colors.rule)
                .flex()
                .items_end()
                .justify_between()
                .gap(px(18.0))
                .child(heading_left)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.0))
                        .flex_1()
                        .min_w_0()
                        .justify_end()
                        .child(search_box)
                        .child(drawer_btn)
                        .child(reload_btn),
                ),
        )
        .child(
            div()
                .relative()
                .top(px(page_offset_y))
                .opacity(page_alpha)
                .flex_1()
                .min_h_0()
                .pt(px(14.0))
                .child(list_view),
        )
}

/// 渲染独立 AyakaMods 社区页（严格对齐原版 `step_29.png`）。
pub fn render_ayakamods_page(
    app: &ModStudioApp,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<> {
    let colors = ThemeManager::current(cx).colors;
    let drawer_btn = Button::new("ayaka-open-drawer")
        .icon_only("icons/download.svg", "下载任务")
        .on_click(cx.listener(|this, _, _, cx| {
            if let Some(page) = &this.pages.community {
                page.update(cx, |page, _| {
                    page.toggle_drawer(Instant::now(), this.reduced_motion)
                });
            }
            this.sync_webview_airspace(cx);
            cx.notify();
        }));
    let reload_btn = Button::new("btn-reload-ayaka")
        .icon_only("icons/refresh-cw.svg", "重新载入网页")
        .on_click(cx.listener(|this, _, window, cx| {
            if let Some(wv) = this.ayakamods_webview.ready() {
                wv.reload(cx);
            } else {
                this.ayakamods_webview.retry();
                this.ensure_active_webview(window, cx);
                cx.notify();
            }
        }));

    let page_p = app.page_enter_progress();
    let page_alpha = clamp_opacity(page_p);
    let page_offset_y = if app.reduced_motion {
        0.0
    } else {
        content_in_offset_y(page_p)
    };

    let body = if let Some(hosted) = app.ayakamods_webview.ready() {
        div()
            .size_full()
            .child(hosted.entity().clone())
            .into_any_element()
    } else {
        let ayaka_icon = app.brand_images.ayakamods_icon.clone();
        div()
            .size_full()
            .bg(colors.surface.opacity(0.85))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .p(px(32.0))
            .child(
                div()
                    .w(px(72.0))
                    .h(px(72.0))
                    .mb(px(18.0))
                    .rounded(px(8.0))
                    .bg(colors.text)
                    .border_1()
                    .border_color(colors.inverse_border)
                    .flex()
                    .items_center()
                    .justify_center()
                    .when_some(ayaka_icon, |box_el, ico| {
                        box_el.child(img(ico).w(px(32.0)).h(px(32.0)))
                    }),
            )
            .child(
                div()
                    .mb(px(8.0))
                    .text_size(px(24.0))
                    .font_bold()
                    .text_color(colors.text)
                    .child("AyakaMods 社区浏览"),
            )
            .child(
                div()
                    .mb(px(18.0))
                    .max_w(px(520.0))
                    .text_size(px(13.0))
                    .text_color(colors.help)
                    .child(match &app.ayakamods_webview {
                        WebViewSlot::Failed(error) => error.clone(),
                        _ => "正在初始化 AyakaMods WebView2 社区浏览器……".to_string(),
                    }),
            )
            .child(
                div()
                    .px(px(12.0))
                    .py(px(8.0))
                    .rounded(px(6.0))
                    .bg(colors.surface.opacity(0.66))
                    .border_1()
                    .border_color(colors.rule)
                    .font_family("Consolas")
                    .text_size(px(12.0))
                    .text_color(colors.text_muted)
                    .child("https://ayakamods.com/games/neverness-to-everness.417/"),
            )
            .into_any_element()
    };

    div()
        .relative()
        .flex()
        .flex_col()
        .size_full()
        .min_h_0()
        .px(px(22.0))
        .pb(px(18.0))
        .bg(colors.page)
        .child(
            div()
                .relative()
                .top(px(page_offset_y))
                .opacity(page_alpha)
                .flex_shrink_0()
                .pt(px(25.0))
                .pb(px(20.0))
                .border_b_1()
                .border_color(colors.rule)
                .flex()
                .items_end()
                .justify_between()
                .gap(px(18.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_size(px(28.0))
                                .font_black()
                                .text_color(colors.text)
                                .child("AyakaMods"),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(colors.help)
                                .child("浏览社区模组，点击站内下载即可导入模组库。"),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.0))
                        .child(drawer_btn)
                        .child(reload_btn),
                ),
        )
        .child(
            div()
                .relative()
                .top(px(page_offset_y))
                .opacity(page_alpha)
                .flex_1()
                .min_h_0()
                .pt(px(14.0))
                .child(
                    div()
                        .size_full()
                        .rounded(px(12.0))
                        .overflow_hidden()
                        .border_1()
                        .border_color(colors.inverse_border)
                        .bg(colors.surface)
                        .child(body),
                ),
        )
}

fn render_gamebanana_list(
    app: &mut CommunityPage,
    cx: &mut Context<CommunityPage>,
) -> impl IntoElement + use<> {
    let colors = ThemeManager::current(cx).colors;
    app.filter_list(cx);
    let page = app.page;
    let loading = app.loading_list;
    let error = app.list_error.clone();
    let prev_btn = Button::new("gb-prev-page")
        .size(ButtonSize::Small)
        .label("上一页")
        .disabled(loading || page <= 1)
        .on_click(cx.listener(move |this, _, _, cx| {
            if page > 1 {
                this.load_gamebanana_page(page - 1, cx);
            }
        }));
    let next_btn = Button::new("gb-next-page")
        .size(ButtonSize::Small)
        .label("下一页")
        .disabled(loading || page == u32::MAX || app.mods.is_empty() || error.is_some())
        .on_click(cx.listener(move |this, _, _, cx| {
            this.load_gamebanana_page(page.saturating_add(1), cx);
        }));

    let mut scroll = div().flex_1().min_h_0().flex().flex_col().justify_center();
    if loading {
        scroll = scroll.child(
            div()
                .min_h(px(260.0))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(10.0))
                .text_size(px(12.0))
                .text_color(colors.text_muted)
                .child(spinning_loader_icon(
                    34.0,
                    colors.text_muted,
                    !app.reduced_motion,
                ))
                .child("正在读取 GameBanana 模组……"),
        );
    } else if let Some(err) = error {
        scroll = scroll.child(
            div()
                .min_h(px(260.0))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(10.0))
                .text_size(px(12.0))
                .text_color(colors.warning)
                .child(svg_icon("icons/triangle-alert.svg", 36.0, colors.warning))
                .child(
                    div()
                        .text_size(px(16.0))
                        .font_bold()
                        .text_color(colors.text)
                        .child("GameBanana 加载失败"),
                )
                .child(err),
        );
    } else if app.matches.is_empty() {
        scroll = scroll.child(
            div()
                .min_h(px(260.0))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(10.0))
                .text_size(px(12.0))
                .text_color(colors.text_muted)
                .child(svg_icon("icons/search.svg", 36.0, colors.text_muted))
                .child(
                    div()
                        .text_size(px(16.0))
                        .font_bold()
                        .text_color(colors.text)
                        .child(if app.mods.is_empty() {
                            "本页暂无模组"
                        } else {
                            "本页没有匹配的模组"
                        }),
                )
                .child(if app.mods.is_empty() {
                    "可以返回上一页或刷新列表。"
                } else {
                    "换一个关键词试试。"
                }),
        );
    } else {
        const COLS: usize = 4;
        let rows = app.matches.len().div_ceil(COLS);
        scroll = scroll.child(
            uniform_list(
                "gb-mod-list-scroll",
                rows,
                cx.processor(move |app, range: std::ops::Range<usize>, _, cx| {
                    range
                        .map(|row| {
                            let mut row_el =
                                div().w_full().h(px(272.)).pb(px(14.)).flex().gap(px(14.));
                            let count = app.matches.len().saturating_sub(row * COLS).min(COLS);
                            for col in 0..count {
                                let idx = app.matches[row * COLS + col];
                                row_el = row_el.child(render_card(app, idx, cx));
                            }
                            for _ in count..COLS {
                                row_el = row_el.child(div().flex_1().min_w_0());
                            }

                            row_el
                        })
                        .collect()
                }),
            )
            .track_scroll(&app.list_scroll)
            .size_full(),
        );
    }

    div()
        .flex_1()
        .min_w_0()
        .h_full()
        .flex()
        .flex_col()
        .child(scroll)
        .child(
            div()
                .flex_shrink_0()
                .w_full()
                .pt(px(8.0))
                .flex()
                .items_center()
                .justify_center()
                .gap(px(12.0))
                .child(prev_btn)
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(colors.text_muted)
                        .child(format!("第 {page} 页")),
                )
                .child(next_btn),
        )
}

fn render_card(
    app: &mut CommunityPage,
    idx: usize,
    cx: &mut Context<CommunityPage>,
) -> impl IntoElement + use<> {
    let colors = ThemeManager::current(cx).colors;
    let thumb = app.mods[idx]
        .preview_url
        .clone()
        .and_then(|url| app.request_image(&url, cx));
    let item = &app.mods[idx];
    let id = item.id;
    let is_selected = app.detail_id() == Some(id);
    let cover = match thumb {
        Some(image) => div()
            .w_full()
            .h(px(154.0))
            .flex_shrink_0()
            .bg(colors.inverse_header)
            .overflow_hidden()
            .child(img(image).size_full().object_fit(ObjectFit::Cover)),
        None => div()
            .w_full()
            .h(px(154.0))
            .flex_shrink_0()
            .bg(colors.inverse_header)
            .flex()
            .items_center()
            .justify_center()
            .child(svg_icon(
                "icons/package.svg",
                26.0,
                colors.inverse_text_muted,
            )),
    };

    let metrics = |left: &'static str, a, right: &'static str, b| {
        div()
            .flex()
            .justify_between()
            .text_size(px(11.))
            .text_color(colors.text_muted)
            .child(format!("{left} {}", super::detail::format_number_zh(a)))
            .child(format!("{right} {}", super::detail::format_number_zh(b)))
    };
    div()
        .id(("gb-card", id))
        .role(gpui::Role::Button)
        .aria_label(item.name.clone())
        .focusable()
        .tab_stop(true)
        .debug_selector(move || format!("gb-card-{id}"))
        .flex_1()
        .min_w_0()
        .h(px(258.0))
        .rounded(px(8.0))
        .overflow_hidden()
        .cursor_pointer()
        .bg(if is_selected {
            colors.row_selected
        } else {
            colors.row
        })
        .border_2()
        .border_color(if is_selected {
            colors.accent
        } else {
            colors.card_border
        })
        .hover(|s| s.border_color(colors.accent).bg(colors.row_hover))
        .flex()
        .flex_col()
        .on_click(cx.listener(move |this, _, _, cx| {
            if let Some(item) = this.mods.get(idx).filter(|item| item.id == id) {
                this.open_gamebanana_detail(item.clone(), cx);
            }
        }))
        .child(cover)
        .child(
            div()
                .px(px(12.0))
                .py(px(8.0))
                .flex()
                .flex_col()
                .gap(px(3.0))
                .child(
                    div()
                        .text_size(px(15.0))
                        .font_bold()
                        .text_color(colors.text)
                        .truncate()
                        .child(item.name.clone()),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(colors.text_muted)
                        .truncate()
                        .child(item.authors.clone()),
                )
                .child(metrics("下载", item.downloads, "喜欢", item.likes))
                .child(metrics("浏览", item.views, "评论", item.comments)),
        )
}
