use super::CommunityPage;
use crate::assets::{spinning_loader_icon, svg_icon};
use crate::motion::{clamp_opacity, content_in_offset_y};
use crate::{ModStudioApp, theme};
use gpui::component::{
    Sizable as _, StyledExt as _,
    button::{Button, ButtonVariants as _},
    input::Input,
};
use gpui::prelude::FluentBuilder as _;
use gpui::{
    Context, InteractiveElement as _, IntoElement, ObjectFit, ParentElement as _, Render,
    StatefulInteractiveElement as _, Styled as _, StyledImage as _, Window, div, img, px, rgb,
};
use modstudio_community::GameBananaMod;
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
    let cur_page = app.page;
    let wordmark = app.brand_images.gamebanana_wordmark.clone();

    let search_box = div()
        .w(px(340.0))
        .h(px(36.0))
        .px(px(10.0))
        .rounded(px(6.0))
        .bg(theme::cream())
        .border_1()
        .border_color(theme::border_control())
        .flex()
        .items_center()
        .gap(px(6.0))
        .child(svg_icon("icons/search.svg", 15.0, theme::muted_ink()))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(Input::new(&app.search_input).appearance(false)),
        );

    let drawer_btn = community_icon_btn(
        "gb-open-drawer",
        "icons/download.svg",
        cx.listener(|this, _, _, cx| {
            this.toggle_drawer(Instant::now(), this.reduced_motion);
            cx.notify();
        }),
    );

    let reload_btn = community_icon_btn(
        "btn-reload-gb",
        "icons/refresh-cw.svg",
        cx.listener(move |this, _, _, cx| {
            this.load_gamebanana_page(cur_page, cx);
        }),
    );

    let heading_left = div()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(match wordmark {
            Some(wm) => img(wm).w(px(318.0)).h(px(32.0)).into_any_element(),
            None => div()
                .text_size(px(30.0))
                .font_black()
                .text_color(theme::ink())
                .child("GameBanana")
                .into_any_element(),
        })
        .child(
            div()
                .text_size(px(12.0))
                .text_color(theme::help_ink())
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
        .bg(theme::surface_paper())
        .child(
            div()
                .relative()
                .top(px(page_offset_y))
                .opacity(page_alpha)
                .flex_shrink_0()
                .pt(px(25.0))
                .pb(px(20.0))
                .border_b_1()
                .border_color(theme::rule())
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
    let drawer_btn = community_icon_btn(
        "ayaka-open-drawer",
        "icons/download.svg",
        cx.listener(|this, _, _, cx| {
            if let Some(page) = &this.pages.community {
                page.update(cx, |page, _| {
                    page.toggle_drawer(Instant::now(), this.reduced_motion)
                });
            }
            this.sync_webview_airspace(cx);
            cx.notify();
        }),
    );
    let reload_btn = community_icon_btn(
        "btn-reload-ayaka",
        "icons/refresh-cw.svg",
        cx.listener(|this, _, window, cx| {
            if let Some(wv) = &this.ayakamods_webview {
                wv.reload(cx);
            } else {
                this.webview_error = None;
                this.ensure_active_webview(window, cx);
                cx.notify();
            }
        }),
    );

    let page_p = app.page_enter_progress();
    let page_alpha = clamp_opacity(page_p);
    let page_offset_y = if app.reduced_motion {
        0.0
    } else {
        content_in_offset_y(page_p)
    };

    let body = if let Some(hosted) = &app.ayakamods_webview {
        div()
            .size_full()
            .child(hosted.entity().clone())
            .into_any_element()
    } else {
        let ayaka_icon = app.brand_images.ayakamods_icon.clone();
        div()
            .size_full()
            .bg(theme::rgb_with_alpha(0xfffcf6, 0.85))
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
                    .bg(theme::ink())
                    .border_1()
                    .border_color(rgb(0x857d70))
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
                    .text_color(theme::ink())
                    .child("AyakaMods 社区浏览"),
            )
            .child(
                div()
                    .mb(px(18.0))
                    .max_w(px(520.0))
                    .text_size(px(13.0))
                    .text_color(theme::help_ink())
                    .child(app.webview_error.clone().unwrap_or_else(|| {
                        "正在初始化 AyakaMods WebView2 社区浏览器……".to_string()
                    })),
            )
            .child(
                div()
                    .px(px(12.0))
                    .py(px(8.0))
                    .rounded(px(6.0))
                    .bg(theme::rgb_with_alpha(0xffffff, 0.66))
                    .border_1()
                    .border_color(rgb(0xc7bdad))
                    .font_family("Consolas")
                    .text_size(px(12.0))
                    .text_color(rgb(0x665e54))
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
        .bg(theme::surface_paper())
        .child(
            div()
                .relative()
                .top(px(page_offset_y))
                .opacity(page_alpha)
                .flex_shrink_0()
                .pt(px(25.0))
                .pb(px(20.0))
                .border_b_1()
                .border_color(theme::rule())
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
                                .text_color(theme::ink())
                                .child("AyakaMods"),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(theme::help_ink())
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
                        .border_color(rgb(0x857d70))
                        .bg(rgb(0xf7f4ee))
                        .child(body),
                ),
        )
}

fn community_icon_btn<F>(
    id: &'static str,
    icon_path: &'static str,
    on_click: F,
) -> impl IntoElement + use<F>
where
    F: Fn(&gpui_kit::ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
{
    div()
        .id(id)
        .w(px(36.0))
        .h(px(36.0))
        .rounded(px(6.0))
        .bg(theme::cream())
        .border_1()
        .border_color(theme::border_control())
        .cursor_pointer()
        .hover(|s| s.bg(theme::sand_pill()))
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .on_click(on_click)
        .child(svg_icon(icon_path, 16.0, theme::ink()))
}

fn render_gamebanana_list(
    app: &mut CommunityPage,
    cx: &mut Context<CommunityPage>,
) -> impl IntoElement + use<> {
    let page = app.page;
    let loading = app.loading_list;
    let error = app.list_error.clone();
    let selected_id = app.detail_initial.as_ref().map(|m| m.id);
    let query = app.search_input.read(cx).value().trim().to_lowercase();
    let mods: Vec<GameBananaMod> = app
        .mods
        .iter()
        .filter(|m| {
            query.is_empty()
                || m.name.to_lowercase().contains(&query)
                || m.authors.to_lowercase().contains(&query)
        })
        .cloned()
        .collect();

    let prev_btn = Button::new("gb-prev-page")
        .secondary()
        .xsmall()
        .label("上一页")
        .on_click(cx.listener(move |this, _, _, cx| {
            if page > 1 {
                this.load_gamebanana_page(page - 1, cx);
            }
        }));
    let next_btn = Button::new("gb-next-page")
        .secondary()
        .xsmall()
        .label("下一页")
        .on_click(cx.listener(move |this, _, _, cx| {
            this.load_gamebanana_page(page + 1, cx);
        }));

    let mut scroll = div()
        .id("gb-mod-list-scroll")
        .track_scroll(&app.list_scroll)
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .pb(px(18.0))
        .flex()
        .flex_col()
        .gap(px(14.0));

    if loading && mods.is_empty() {
        scroll = scroll.child(
            div()
                .min_h(px(260.0))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(10.0))
                .text_size(px(12.0))
                .text_color(theme::muted_ink())
                .child(spinning_loader_icon(
                    34.0,
                    theme::muted_ink(),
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
                .text_color(theme::warning())
                .child(svg_icon("icons/triangle-alert.svg", 36.0, theme::warning()))
                .child(
                    div()
                        .text_size(px(16.0))
                        .font_bold()
                        .text_color(theme::ink())
                        .child("GameBanana 加载失败"),
                )
                .child(err),
        );
    } else if mods.is_empty() {
        scroll = scroll.child(
            div()
                .min_h(px(260.0))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(10.0))
                .text_size(px(12.0))
                .text_color(theme::muted_ink())
                .child(svg_icon("icons/search.svg", 36.0, theme::muted_ink()))
                .child(
                    div()
                        .text_size(px(16.0))
                        .font_bold()
                        .text_color(theme::ink())
                        .child("没有匹配的模组"),
                )
                .child("换一个关键词试试。"),
        );
    } else {
        // 原版固定 4 列纵卡网格（详情改为全窗口居中模态弹窗，不再挤压列表列数）。
        let cols = 4;
        for (row_idx, chunk) in mods.chunks(cols).enumerate() {
            let mut row_el = div().w_full().flex().gap(px(14.0));
            for (col_idx, item) in chunk.iter().enumerate() {
                let idx = row_idx * cols + col_idx;
                let is_selected = selected_id == Some(item.id);
                let thumb = item
                    .preview_url
                    .as_deref()
                    .and_then(|u| app.request_image(u, cx));
                let item_for_open = item.clone();

                let cover = match thumb {
                    Some(image) => div()
                        .w_full()
                        .h(px(154.0))
                        .flex_shrink_0()
                        .bg(rgb(0x2f2e2a))
                        .overflow_hidden()
                        .child(img(image).size_full().object_fit(ObjectFit::Cover)),
                    None => div()
                        .w_full()
                        .h(px(154.0))
                        .flex_shrink_0()
                        .bg(rgb(0x2f2e2a))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(svg_icon("icons/download.svg", 22.0, theme::paper())),
                };

                row_el = row_el.child(
                    div()
                        .id(("gb-card", idx))
                        .flex_1()
                        .min_w_0()
                        .min_h(px(258.0))
                        .rounded(px(8.0))
                        .overflow_hidden()
                        .cursor_pointer()
                        .bg(if is_selected {
                            theme::mod_row_active()
                        } else {
                            theme::mod_row_bg()
                        })
                        .border_2()
                        .border_color(if is_selected {
                            theme::vermilion()
                        } else {
                            theme::card_border()
                        })
                        .hover(|s| {
                            s.border_color(theme::vermilion())
                                .bg(theme::mod_row_hover())
                        })
                        .flex()
                        .flex_col()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.open_gamebanana_detail(item_for_open.clone(), cx);
                        }))
                        .child(cover)
                        .child(
                            div()
                                .px(px(13.0))
                                .py(px(12.0))
                                .flex()
                                .flex_col()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .text_size(px(15.0))
                                        .font_bold()
                                        .text_color(theme::ink())
                                        .truncate()
                                        .child(item.name.clone()),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(theme::muted_ink())
                                        .truncate()
                                        .child(item.authors.clone()),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(theme::muted_ink())
                                        .truncate()
                                        .child(format!(
                                            "{} 下载 · {} 喜欢 · {} 浏览 · {} 评论",
                                            item.downloads, item.likes, item.views, item.comments
                                        )),
                                ),
                        ),
                );
            }
            for _ in chunk.len()..cols {
                row_el = row_el.child(div().flex_1().min_w_0());
            }
            scroll = scroll.child(row_el);
        }

        scroll = scroll.child(
            div()
                .w_full()
                .py(px(8.0))
                .flex()
                .items_center()
                .justify_center()
                .gap(px(12.0))
                .child(prev_btn)
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(theme::muted_ink())
                        .child(format!("第 {page} 页")),
                )
                .child(next_btn),
        );
    }

    div()
        .flex_1()
        .min_w_0()
        .h_full()
        .flex()
        .flex_col()
        .child(scroll)
}
