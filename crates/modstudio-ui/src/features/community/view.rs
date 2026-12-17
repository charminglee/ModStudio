use super::CommunityPage;
use crate::ModStudioApp;
use crate::app::Session;
use crate::assets::{spinning_loader_icon, svg_icon};
use crate::integrations::webview::WebViewSlot;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    Context, InteractiveElement as _, IntoElement, ObjectFit, ParentElement as _, Render,
    StatefulInteractiveElement as _, Styled as _, StyledImage as _, Window, div, img, px,
    uniform_list,
};
use modstudio_ui_kit::button::{Button, ButtonSize};
use modstudio_ui_kit::form::TextInput;
use modstudio_ui_kit::motion::{content_in_offset_y, fade};
use modstudio_ui_kit::theme::ThemeManager;

const COMMUNITY_TITLE_HEIGHT: f32 = 32.0;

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
    let theme = ThemeManager::current(cx);
    let ty = theme.typography;
    let d = theme.dimensions;
    let colors = theme.colors;
    let wordmark = app.brand_images.gamebanana_wordmark.clone();

    let search_box = div()
        .flex_1()
        .min_w(px(150.))
        .max_w(px(340.))
        .child(TextInput::new(&app.search_input).leading_icon("icons/search.svg"));

    let drawer_btn = Button::new("gb-open-drawer")
        .icon_only("icons/download.svg", "下载任务")
        .on_click(cx.listener(|this, _, _, cx| {
            this.toggle_drawer(cx.background_executor().now());
            cx.notify();
        }));

    let reload_btn = Button::new("btn-reload-gb")
        .icon_only("icons/refresh-cw.svg", "刷新模组列表")
        .disabled(app.loading_list)
        .on_click(cx.listener(move |this, _, _, cx| {
            this.load_gamebanana_page(1, cx);
        }));

    let heading_left = div()
        .flex()
        .flex_col()
        .gap(d.gap)
        .child(match wordmark {
            Some(wm) => img(wm)
                .w(px(318.0))
                .h(px(COMMUNITY_TITLE_HEIGHT))
                .into_any_element(),
            None => div()
                .text_size(ty.wordmark)
                .line_height(px(COMMUNITY_TITLE_HEIGHT))
                .font_weight(ty.black)
                .text_color(colors.text)
                .child("GameBanana")
                .into_any_element(),
        })
        .child(
            div()
                .text_size(ty.caption)
                .text_color(colors.help)
                .child(format!(
                    "浏览「{}」社区模组。",
                    Session::config(cx).game.name
                )),
        );

    let list_view = render_gamebanana_list(app, cx);
    let page_p = app.entry_progress;
    let page_alpha = fade(page_p);
    let page_offset_y = content_in_offset_y(page_p);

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
                .border_b(d.border)
                .border_color(colors.rule)
                .flex()
                .items_end()
                .justify_between()
                .gap(d.section_gap)
                .child(heading_left)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(d.block_gap)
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
    let theme = ThemeManager::current(cx);
    let ty = theme.typography;
    let d = theme.dimensions;
    let colors = theme.colors;
    let drawer_btn = Button::new("ayaka-open-drawer")
        .icon_only("icons/download.svg", "下载任务")
        .on_click(cx.listener(|this, _, _, cx| {
            if let Some(page) = &this.pages.community {
                page.update(cx, |page, cx| {
                    page.toggle_drawer(cx.background_executor().now())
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
    let page_alpha = fade(page_p);
    let page_offset_y = content_in_offset_y(page_p);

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
                    .rounded(d.panel_radius)
                    .bg(colors.text)
                    .border(d.border)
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
                    .text_size(ty.dialog_heading)
                    .font_weight(ty.bold)
                    .text_color(colors.text)
                    .child("AyakaMods 社区浏览"),
            )
            .child(
                div()
                    .mb(px(18.0))
                    .max_w(px(520.0))
                    .text_size(ty.label)
                    .text_color(colors.help)
                    .child(match &app.ayakamods_webview {
                        WebViewSlot::Failed(error) => error.clone(),
                        _ => "正在初始化 AyakaMods WebView2 社区浏览器……".to_string(),
                    }),
            )
            .child(
                div()
                    .px(d.block_gap)
                    .py(d.gap)
                    .rounded(d.control_radius)
                    .bg(colors.surface.opacity(0.66))
                    .border(d.border)
                    .border_color(colors.rule)
                    .font_family(ty.mono_family)
                    .text_size(ty.caption)
                    .text_color(colors.text_muted)
                    .child(
                        Session::config(cx)
                            .game
                            .ayakamods_url
                            .clone()
                            .unwrap_or_default(),
                    ),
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
                .border_b(d.border)
                .border_color(colors.rule)
                .flex()
                .items_end()
                .justify_between()
                .gap(d.section_gap)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(d.gap)
                        .child(
                            div()
                                .text_size(ty.heading)
                                .line_height(px(COMMUNITY_TITLE_HEIGHT))
                                .font_weight(ty.black)
                                .text_color(colors.text)
                                .child("AyakaMods"),
                        )
                        .child(
                            div()
                                .text_size(ty.caption)
                                .text_color(colors.help)
                                .child("浏览社区模组，点击站内下载即可导入模组库。"),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(d.block_gap)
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
                        .rounded(d.dialog_radius)
                        .overflow_hidden()
                        .border(d.border)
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
    let theme = ThemeManager::current(cx);
    let ty = theme.typography;
    let d = theme.dimensions;
    let colors = theme.colors;
    app.filter_list(cx);
    let searching = app
        .query
        .as_ref()
        .is_some_and(|value| !value.trim().is_empty());
    let loading = app.loading_list;
    let failed = app.list_error.is_some();
    let empty = app.mods.is_empty();
    let complete = app.next_page.is_none() && !loading && !failed;
    let mut scroll = div().flex_1().min_h_0().flex().flex_col().justify_center();
    if empty && loading {
        scroll = scroll.child(
            div()
                .min_h(px(260.0))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(d.control_gap)
                .text_size(ty.caption)
                .text_color(colors.text_muted)
                .child(spinning_loader_icon(34.0, colors.text_muted, cx))
                .child("正在读取 GameBanana 模组……"),
        );
    } else if let Some(err) = app.list_error.clone().filter(|_| empty) {
        scroll = scroll.child(
            div()
                .min_h(px(260.0))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(d.control_gap)
                .text_size(ty.caption)
                .text_color(colors.warning)
                .child(svg_icon("icons/triangle-alert.svg", 36.0, colors.warning))
                .child(
                    div()
                        .text_size(ty.base)
                        .font_weight(ty.bold)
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
                .gap(d.control_gap)
                .text_size(ty.caption)
                .text_color(colors.text_muted)
                .child(svg_icon("icons/search.svg", 36.0, colors.text_muted))
                .child(
                    div()
                        .text_size(ty.base)
                        .font_weight(ty.bold)
                        .text_color(colors.text)
                        .child(if app.mods.is_empty() {
                            "暂无模组"
                        } else {
                            "已加载的模组中没有匹配项"
                        }),
                )
                .child(if app.mods.is_empty() {
                    "可以刷新列表重试。"
                } else {
                    "换一个关键词试试。"
                }),
        );
    } else {
        const COLS: usize = 4;
        let rows = app.matches.len().div_ceil(COLS);
        let end_height = px(32.0);
        scroll = scroll.child(
            uniform_list(
                "gb-mod-list-scroll",
                rows,
                cx.processor(move |app, range: std::ops::Range<usize>, _, cx| {
                    if !searching
                        && !failed
                        && range.end == rows
                        && let Some(next) = app.next_page
                    {
                        app.load_gamebanana_page(next, cx);
                    }
                    range
                        .map(|row| {
                            let mut row_el = div().w_full().pb(px(14.)).flex().gap(d.padding);
                            let count = app.matches.len().saturating_sub(row * COLS).min(COLS);
                            for col in 0..count {
                                let idx = app.matches[row * COLS + col];
                                row_el = row_el.child(render_card(app, idx, cx));
                            }
                            for _ in count..COLS {
                                row_el = row_el.child(div().flex_1().min_w_0());
                            }

                            row_el.when(complete && row + 1 == rows, |row| {
                                row.relative().child(
                                    div()
                                        .id("gb-list-end")
                                        .debug_selector(|| "gb-list-end".to_string())
                                        .absolute()
                                        .bottom(-end_height)
                                        .w_full()
                                        .h(end_height)
                                        .flex()
                                        .justify_center()
                                        .text_size(ty.caption)
                                        .text_color(colors.text_muted)
                                        .child("已加载全部模组"),
                                )
                            })
                        })
                        .collect()
                }),
            )
            .when(complete, |list| list.pb(end_height))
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
        .when(!empty && !complete && (loading || failed || searching), |list| {
            let footer = div()
                .flex_shrink_0()
                .w_full()
                .pt(px(8.0))
                .flex()
                .items_center()
                .justify_center()
                .text_size(ty.caption)
                .text_color(colors.text_muted);
            if loading {
                list.child(footer.child("正在加载模组……"))
            } else if let Some(next) = app.next_page {
                list.child(footer.child(
                    Button::new("gb-load-more")
                        .size(ButtonSize::Small)
                        .label(if failed { "加载失败，点击重试" } else { "加载更多模组" })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.load_gamebanana_page(next, cx);
                        })),
                ))
            } else {
                list
            }
        })
}

fn render_card(
    app: &mut CommunityPage,
    idx: usize,
    cx: &mut Context<CommunityPage>,
) -> impl IntoElement + use<> {
    let theme = ThemeManager::current(cx);
    let ty = theme.typography;
    let d = theme.dimensions;
    let colors = theme.colors;
    let thumb = app.mods[idx]
        .preview_url
        .clone()
        .and_then(|url| app.request_image(&url, cx));
    let item = &app.mods[idx];
    let id = item.id;
    let revision = item.uploaded_at.max(item.updated_at);
    let is_new = app.is_unseen(id, revision);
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

    let metrics = format!(
        "下载 {}  -  喜欢 {}  -  浏览 {}  -  评论 {}",
        super::detail::format_number_zh(item.downloads),
        super::detail::format_number_zh(item.likes),
        super::detail::format_number_zh(item.views),
        super::detail::format_number_zh(item.comments),
    );
    div()
        .id(("gb-card", id))
        .role(gpui::Role::Button)
        .aria_label(item.name.clone())
        .focusable()
        .tab_stop(true)
        .debug_selector(move || format!("gb-card-{id}"))
        .relative()
        .flex_1()
        .min_w_0()
        .rounded(d.panel_radius)
        .overflow_hidden()
        .cursor_pointer()
        .bg(if is_selected {
            colors.row_selected
        } else {
            colors.row
        })
        .border(d.border * 2.)
        .border_color(if is_selected {
            colors.accent
        } else {
            colors.card_border
        })
        .hover(|s| s.border_color(colors.accent).bg(colors.row_hover))
        .flex()
        .flex_col()
        .when(is_new, |card| {
            card.on_mouse_move(cx.listener(move |this, _, _, cx| {
                this.mark_viewed(id, revision, cx);
            }))
        })
        .on_click(cx.listener(move |this, _, _, cx| {
            if let Some(item) = this.mods.get(idx).filter(|item| item.id == id).cloned() {
                this.mark_viewed(id, revision, cx);
                this.open_gamebanana_detail(item, cx);
            }
        }))
        .child(cover)
        .child(
            div()
                .px(d.block_gap)
                .pt(d.gap)
                .pb(d.block_gap)
                .flex()
                .flex_col()
                .gap(d.small_gap * 0.5)
                .child(
                    div()
                        .h(ty.subheading_line)
                        .line_height(ty.subheading_line)
                        .text_size(ty.emphasis)
                        .font_weight(ty.bold)
                        .text_color(colors.text)
                        .truncate()
                        .child(item.name.clone()),
                )
                .child(
                    div()
                        .h(ty.caption_line)
                        .line_height(ty.caption_line)
                        .text_size(ty.caption)
                        .text_color(colors.text_muted)
                        .truncate()
                        .child(item.authors.clone()),
                )
                .child(
                    div()
                        .h(ty.hint_line)
                        .line_height(ty.hint_line)
                        .text_size(ty.hint)
                        .text_color(colors.text_muted)
                        .truncate()
                        .child(metrics),
                ),
        )
        .when(is_new, |card| {
            card.child(
                div()
                    .debug_selector(move || format!("gb-new-{id}"))
                    .absolute()
                    .top(d.gap)
                    .left(d.gap)
                    .px(d.small_gap)
                    .rounded(d.badge_radius)
                    .bg(colors.accent)
                    .text_color(colors.on_accent)
                    .text_size(ty.caption)
                    .line_height(ty.label_line)
                    .font_weight(ty.bold)
                    .child("新"),
            )
        })
}
