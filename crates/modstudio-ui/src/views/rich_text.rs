//! GPUI 原生富文本 AST 渲染器：严格对齐原版 `gamebanana-html.tsx` 的暗色文档样式，
//! 采用 `StyledText` / `InteractiveText` 实现中英文原生自动折行、跨行高亮与安全外链点击。

use std::ops::Range;

use gpui_kit::component::StyledExt as _;
use gpui_kit::{
    AnyElement, Context, ElementId, FontStyle, FontWeight, HighlightStyle, InteractiveElement as _,
    InteractiveText, IntoElement, ObjectFit, ParentElement as _, StatefulInteractiveElement as _,
    Styled as _, StyledImage as _, StyledText, UnderlineStyle, div, img, px, rgb,
};
use modstudio_community::rich_html::{RichBlock, RichInline};

use crate::assets::svg_icon;
use crate::{ModStudioApp, theme};

/// 将安全 HTML AST 块列表渲染为对齐原版 `gamebanana-html.tsx` 的暗色纵向文档流。
pub fn render_rich_blocks(
    app: &mut ModStudioApp,
    blocks: &[RichBlock],
    scope_prefix: &str,
    update_categories: Option<&[String]>,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<> {
    let mut col = div().w_full().min_w_0().flex().flex_col().gap(px(10.0));
    let mut prev_was_change = false;
    for (idx, block) in blocks.iter().enumerate() {
        let is_change = matches!(block, RichBlock::UpdateChange { .. });
        let key = format!("{scope_prefix}-{idx}");
        let rendered = render_block(app, block, &key, update_categories, false, cx);
        if is_change && prev_was_change {
            col = col.child(div().w_full().min_w_0().mt(px(2.0)).child(rendered));
        } else {
            col = col.child(rendered);
        }
        prev_was_change = is_change;
    }
    col
}

fn render_block(
    app: &mut ModStudioApp,
    block: &RichBlock,
    key: &str,
    update_categories: Option<&[String]>,
    in_quote: bool,
    cx: &mut Context<ModStudioApp>,
) -> AnyElement {
    let body_color = if in_quote {
        rgb(0xc9c0b3)
    } else {
        rgb(0xeee5d8)
    };

    match block {
        RichBlock::Heading { level, inlines } => {
            let (font_size, line_h) = match level {
                1 => (22.0, 31.0),
                2 => (19.0, 27.0),
                3 => (16.0, 23.0),
                _ => (14.0, 20.0),
            };
            div()
                .w_full()
                .min_w_0()
                .mt(px(4.0))
                .text_size(px(font_size))
                .line_height(px(line_h))
                .font_semibold()
                .text_color(rgb(0xf3e9dc))
                .child(render_inlines(inlines, key))
                .into_any_element()
        }
        RichBlock::Paragraph(inlines) => div()
            .w_full()
            .min_w_0()
            .text_size(px(14.0))
            .line_height(px(25.0))
            .text_color(body_color)
            .child(render_inlines(inlines, key))
            .into_any_element(),
        RichBlock::Quote(children) => {
            let mut inner = div()
                .w_full()
                .min_w_0()
                .pl(px(16.0))
                .py(px(2.0))
                .border_l(px(3.0))
                .border_color(rgb(0xc27b64))
                .flex()
                .flex_col()
                .gap(px(8.0));
            for (i, child) in children.iter().enumerate() {
                inner = inner.child(render_block(
                    app,
                    child,
                    &format!("{key}-q{i}"),
                    update_categories,
                    true,
                    cx,
                ));
            }
            inner.into_any_element()
        }
        RichBlock::List { ordered, items } => {
            let mut list = div()
                .w_full()
                .min_w_0()
                .pl(px(16.0))
                .flex()
                .flex_col()
                .gap(px(6.0));
            for (i, inlines) in items.iter().enumerate() {
                let bullet = if *ordered {
                    format!("{}.", i + 1)
                } else {
                    "•".to_string()
                };
                list = list.child(
                    div()
                        .w_full()
                        .min_w_0()
                        .flex()
                        .items_start()
                        .gap(px(8.0))
                        .text_size(px(14.0))
                        .line_height(px(25.0))
                        .text_color(body_color)
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_color(rgb(0xc9c0b3))
                                .child(bullet),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(render_inlines(inlines, &format!("{key}-li{i}"))),
                        ),
                );
            }
            list.into_any_element()
        }
        RichBlock::CodeBlock(code) => div()
            .w_full()
            .min_w_0()
            .p(px(12.0))
            .rounded(px(6.0))
            .bg(theme::rgb_with_alpha(0xffffff, 0.04))
            .border_1()
            .border_color(rgb(0x4c473f))
            .font_family("Consolas")
            .text_size(px(13.0))
            .line_height(px(21.0))
            .text_color(rgb(0xeee5d8))
            .child(code.clone())
            .into_any_element(),
        RichBlock::Table { headers, rows } => {
            let mut table = div()
                .w_full()
                .min_w_0()
                .rounded(px(4.0))
                .border_1()
                .border_color(rgb(0x696358))
                .overflow_hidden()
                .flex()
                .flex_col()
                .text_size(px(13.0))
                .line_height(px(21.0))
                .text_color(rgb(0xeee5d8));
            if !headers.is_empty() {
                let mut h_row = div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .bg(theme::rgb_with_alpha(0xffffff, 0.05))
                    .border_b_1()
                    .border_color(rgb(0x696358))
                    .font_semibold();
                for (c_idx, cell) in headers.iter().enumerate() {
                    let mut cell_el = div()
                        .flex_1()
                        .min_w_0()
                        .px(px(12.0))
                        .py(px(8.0))
                        .child(cell.clone());
                    if c_idx > 0 {
                        cell_el = cell_el.border_l_1().border_color(rgb(0x696358));
                    }
                    h_row = h_row.child(cell_el);
                }
                table = table.child(h_row);
            }
            for (r_idx, row) in rows.iter().enumerate() {
                let mut r_el = div().w_full().min_w_0().flex();
                if r_idx + 1 < rows.len() {
                    r_el = r_el.border_b_1().border_color(rgb(0x696358));
                }
                for (c_idx, cell) in row.iter().enumerate() {
                    let mut cell_el = div()
                        .flex_1()
                        .min_w_0()
                        .px(px(12.0))
                        .py(px(8.0))
                        .child(cell.clone());
                    if c_idx > 0 {
                        cell_el = cell_el.border_l_1().border_color(rgb(0x696358));
                    }
                    r_el = r_el.child(cell_el);
                }
                table = table.child(r_el);
            }
            table.into_any_element()
        }
        RichBlock::Image { url, alt } => {
            let cached = app.community.request_image(url, cx);
            match cached {
                Some(image) => div()
                    .w_full()
                    .min_w_0()
                    .overflow_hidden()
                    .child(
                        img(image)
                            .max_w_full()
                            .max_h(px(460.0))
                            .object_fit(ObjectFit::Contain),
                    )
                    .into_any_element(),
                None => div()
                    .w_full()
                    .min_w_0()
                    .px(px(12.0))
                    .py(px(10.0))
                    .rounded(px(6.0))
                    .bg(rgb(0x1d1c1a))
                    .border_1()
                    .border_color(rgb(0x565047))
                    .text_size(px(12.0))
                    .text_color(rgb(0xbcb1a1))
                    .child(if alt.is_empty() {
                        "正在加载图片……".to_string()
                    } else {
                        format!("图片：{alt}")
                    })
                    .into_any_element(),
            }
        }
        RichBlock::YouTube { video_id, url } => {
            let open_url = url.clone();
            let link_url = url.clone();
            let card_id = ElementId::from(format!("yt-{key}"));
            let link_id = ElementId::from(format!("yt-link-{key}"));
            div()
                .w_full()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .id(card_id)
                        .w_full()
                        .max_w(px(560.0))
                        .h(px(240.0))
                        .rounded(px(6.0))
                        .bg(rgb(0x1d1c1a))
                        .border_1()
                        .border_color(rgb(0x5a544b))
                        .cursor_pointer()
                        .hover(|s| s.border_color(rgb(0xdba283)))
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(px(10.0))
                        .on_click(move |_, _, _| {
                            open_external_url(&open_url);
                        })
                        .child(
                            div()
                                .w(px(54.0))
                                .h(px(38.0))
                                .rounded(px(8.0))
                                .bg(theme::vermilion())
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(svg_icon("icons/play.svg", 18.0, theme::cream())),
                        )
                        .child(
                            div()
                                .text_size(px(13.0))
                                .font_semibold()
                                .text_color(rgb(0xeee5d8))
                                .child("YouTube 视频"),
                        )
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(rgb(0xbcb1a1))
                                .child(format!("视频 ID：{video_id}")),
                        ),
                )
                .child(
                    div()
                        .id(link_id)
                        .cursor_pointer()
                        .text_size(px(13.0))
                        .text_color(rgb(0xf2b6a1))
                        .underline()
                        .on_click(move |_, _, _| {
                            open_external_url(&link_url);
                        })
                        .child("在 YouTube 上观看"),
                )
                .into_any_element()
        }
        RichBlock::Spoiler { summary, body } => {
            let spoiler_key = key.to_string();
            let revealed = app.community.revealed_spoilers.contains(&spoiler_key);
            let toggle_key = spoiler_key.clone();
            let btn_id = ElementId::from(format!("spoiler-{key}"));

            let mut container = div()
                .w_full()
                .min_w_0()
                .rounded(px(6.0))
                .border_1()
                .border_color(rgb(0x61574a))
                .bg(if revealed {
                    theme::rgb_with_alpha(0xffffff, 0.03)
                } else {
                    rgb(0x555555).into()
                })
                .overflow_hidden()
                .flex()
                .flex_col()
                .child(
                    div()
                        .id(btn_id)
                        .px(px(12.0))
                        .py(px(7.0))
                        .cursor_pointer()
                        .hover(|s| s.bg(theme::rgb_with_alpha(0xffffff, 0.06)))
                        .text_size(px(12.0))
                        .font_semibold()
                        .text_color(rgb(0xf3e9dc))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if !this.community.revealed_spoilers.remove(&toggle_key) {
                                this.community.revealed_spoilers.insert(toggle_key.clone());
                            }
                            cx.notify();
                        }))
                        .child(format!("{} {summary}", if revealed { "▾" } else { "▸" })),
                );
            if revealed {
                let mut inner = div()
                    .w_full()
                    .min_w_0()
                    .p(px(12.0))
                    .border_t_1()
                    .border_color(rgb(0x565047))
                    .flex()
                    .flex_col()
                    .gap(px(8.0));
                for (i, sub) in body.iter().enumerate() {
                    inner = inner.child(render_block(
                        app,
                        sub,
                        &format!("{key}-sp{i}"),
                        update_categories,
                        in_quote,
                        cx,
                    ));
                }
                container = container.child(inner);
            }
            container.into_any_element()
        }
        RichBlock::UpdateChange { index, body } => {
            let category = update_categories
                .and_then(|cats| cats.get(*index))
                .map(|s| s.trim())
                .filter(|s| !s.is_empty());
            let mut wrap = div().w_full().min_w_0().flex().flex_col().gap(px(4.0));
            if let Some(cat) = category {
                wrap = wrap.child(
                    div()
                        .text_size(px(11.0))
                        .line_height(px(18.0))
                        .text_color(rgb(0xdcb893))
                        .child(cat.to_string()),
                );
            }
            for (i, sub) in body.iter().enumerate() {
                wrap = wrap.child(render_block(
                    app,
                    sub,
                    &format!("{key}-chg{i}"),
                    update_categories,
                    in_quote,
                    cx,
                ));
            }
            wrap.into_any_element()
        }
        RichBlock::Divider => div()
            .my(px(4.0))
            .h(px(1.0))
            .w_full()
            .bg(rgb(0x625c52))
            .into_any_element(),
    }
}

fn render_inlines(inlines: &[RichInline], key: &str) -> AnyElement {
    let mut text = String::new();
    let mut highlights: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
    let mut link_ranges: Vec<Range<usize>> = Vec::new();
    let mut link_urls: Vec<String> = Vec::new();

    for inline in inlines {
        match inline {
            RichInline::Text(s) => text.push_str(s),
            RichInline::Bold(s) => {
                let start = text.len();
                text.push_str(s);
                let end = text.len();
                if end > start {
                    highlights.push((
                        start..end,
                        HighlightStyle {
                            font_weight: Some(FontWeight::BOLD),
                            ..HighlightStyle::default()
                        },
                    ));
                }
            }
            RichInline::Italic(s) => {
                let start = text.len();
                text.push_str(s);
                let end = text.len();
                if end > start {
                    highlights.push((
                        start..end,
                        HighlightStyle {
                            font_style: Some(FontStyle::Italic),
                            ..HighlightStyle::default()
                        },
                    ));
                }
            }
            RichInline::Code(s) => {
                let start = text.len();
                text.push(' ');
                text.push_str(s);
                text.push(' ');
                let end = text.len();
                if end > start {
                    highlights.push((
                        start..end,
                        HighlightStyle {
                            color: Some(rgb(0xf3e9dc).into()),
                            background_color: Some(theme::rgb_with_alpha(0xffffff, 0.08)),
                            ..HighlightStyle::default()
                        },
                    ));
                }
            }
            RichInline::Link { text: label, url } => {
                let start = text.len();
                text.push_str(label);
                let end = text.len();
                if end > start {
                    highlights.push((
                        start..end,
                        HighlightStyle {
                            color: Some(rgb(0xf2b6a1).into()),
                            underline: Some(UnderlineStyle {
                                thickness: px(1.0),
                                color: Some(rgb(0xf2b6a1).into()),
                                wavy: false,
                            }),
                            ..HighlightStyle::default()
                        },
                    ));
                    link_ranges.push(start..end);
                    link_urls.push(url.clone());
                }
            }
            RichInline::LineBreak => text.push('\n'),
        }
    }

    if text.is_empty() {
        return div().into_any_element();
    }

    let styled = if highlights.is_empty() {
        StyledText::new(text)
    } else {
        StyledText::new(text).with_highlights(highlights)
    };

    if link_ranges.is_empty() {
        styled.into_any_element()
    } else {
        InteractiveText::new(ElementId::from(format!("rt-{key}")), styled)
            .on_click(link_ranges, move |range_idx, _, _| {
                if let Some(url) = link_urls.get(range_idx) {
                    open_external_url(url);
                }
            })
            .into_any_element()
    }
}

pub fn open_external_url(url: &str) {
    if url.starts_with("https://") || url.starts_with("http://") {
        crate::spawn_explorer_detached(url);
    }
}
