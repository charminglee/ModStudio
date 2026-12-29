//! GPUI 原生富文本 AST 渲染器：严格对齐原版 `gamebanana-html.tsx` 的暗色文档样式，
//! 采用 `StyledText` / `InteractiveText` 实现中英文原生自动折行、跨行高亮与安全外链点击。

use std::ops::Range;
use std::sync::Arc;

use modstudio_community::rich_html::{RichBlock, RichInline};
use nyui::gpui::{
    AnyElement,
    Context,
    ElementId,
    FontStyle,
    FontWeight,
    HighlightStyle,
    InteractiveElement as _,
    InteractiveText,
    IntoElement,
    ObjectFit,
    ParentElement as _,
    RenderImage,
    StatefulInteractiveElement as _,
    Styled as _,
    StyledImage as _,
    StyledText,
    UnderlineStyle,
    div,
    img,
    px,
};

use crate::assets::svg_icon;
use crate::open_external_url;
use crate::themes::{Colors, ResolvedTheme};

pub(crate) enum RichImageState {
    Ready(Arc<RenderImage>),
    Loading,
    Failed,
}

pub(crate) trait RichTextHost: Sized+'static {
    fn rich_image(&mut self, url: &str, cx: &mut Context<Self>) -> RichImageState;
    fn is_spoiler_revealed(&self, key: &str) -> bool;
    fn toggle_spoiler(&mut self, key: String, cx: &mut Context<Self>);
}

/// 将安全 HTML AST 块列表渲染为对齐原版 `gamebanana-html.tsx` 的暗色纵向文档流。
pub(crate) fn render_rich_blocks<H: RichTextHost>(
    theme: &ResolvedTheme,
    blocks: &[RichBlock],
    scope_prefix: &str,
    update_categories: Option<&[String]>,
    mut detail: Option<(&mut H, &mut Context<H>)>,
) -> impl IntoElement+use<H> {
    let d = theme.dimensions;
    let mut col = div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(d.control_gap);
    let mut prev_was_change = false;
    for (idx, block) in blocks.iter().enumerate() {
        let is_change = matches!(block, RichBlock::UpdateChange { .. });
        let key = format!("{scope_prefix}-{idx}");
        let rendered = render_block(theme, block, &key, update_categories, false, &mut detail);
        if is_change && prev_was_change {
            col = col.child(div().w_full().min_w_0().mt(px(2.0)).child(rendered));
        } else {
            col = col.child(rendered);
        }
        prev_was_change = is_change;
    }
    col
}

fn render_block<H: RichTextHost>(
    theme: &ResolvedTheme,
    block: &RichBlock,
    key: &str,
    update_categories: Option<&[String]>,
    in_quote: bool,
    detail: &mut Option<(&mut H, &mut Context<H>)>,
) -> AnyElement {
    let ty = theme.typography;
    let d = theme.dimensions;
    let colors = theme.colors;
    let body_color = if in_quote {
        colors.inverse_text_muted
    } else {
        colors.inverse_heading
    };

    match block {
        RichBlock::Heading { level, inlines } => {
            let (font_size, line_h) = match level {
                1 => (ty.article_heading, ty.article_heading_line),
                2 => (ty.empty_heading, ty.article_subtitle_line),
                3 => (ty.base, ty.subheading_line),
                _ => (ty.body, ty.line_height),
            };
            div()
                .w_full()
                .min_w_0()
                .mt(px(4.0))
                .text_size(font_size)
                .line_height(line_h)
                .font_weight(ty.semibold)
                .text_color(colors.inverse_heading)
                .child(render_inlines(&colors, inlines, key))
                .into_any_element()
        },
        RichBlock::Paragraph(inlines) => div()
            .w_full()
            .min_w_0()
            .text_size(ty.body)
            .line_height(ty.body_line)
            .text_color(body_color)
            .child(render_inlines(&colors, inlines, key))
            .into_any_element(),
        RichBlock::Quote(children) => {
            let mut inner = div()
                .w_full()
                .min_w_0()
                .pl(px(16.0))
                .py(px(2.0))
                .border_l(d.border * 3.)
                .border_color(colors.inverse_accent)
                .flex()
                .flex_col()
                .gap(d.gap);
            for (i, child) in children.iter().enumerate() {
                inner = inner.child(render_block(
                    theme,
                    child,
                    &format!("{key}-q{i}"),
                    update_categories,
                    true,
                    detail,
                ));
            }
            inner.into_any_element()
        },
        RichBlock::List { ordered, items } => {
            let mut list = div()
                .w_full()
                .min_w_0()
                .pl(px(16.0))
                .flex()
                .flex_col()
                .gap(d.small_gap);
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
                        .gap(d.gap)
                        .text_size(ty.body)
                        .line_height(ty.body_line)
                        .text_color(body_color)
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_color(colors.inverse_text_muted)
                                .child(bullet),
                        )
                        .child(div().flex_1().min_w_0().child(render_inlines(
                            &colors,
                            inlines,
                            &format!("{key}-li{i}"),
                        ))),
                );
            }
            list.into_any_element()
        },
        RichBlock::CodeBlock(code) => div()
            .w_full()
            .min_w_0()
            .p(d.block_gap)
            .rounded(d.control_radius)
            .bg(colors.surface.opacity(0.04))
            .border(d.border)
            .border_color(colors.inverse_rule)
            .font_family(ty.mono_family)
            .text_size(ty.mono)
            .line_height(ty.label_line)
            .text_color(colors.inverse_heading)
            .child(code.clone())
            .into_any_element(),
        RichBlock::Table { headers, rows } => {
            let mut table = div()
                .w_full()
                .min_w_0()
                .rounded(d.badge_radius)
                .border(d.border)
                .border_color(colors.inverse_panel_border)
                .overflow_hidden()
                .flex()
                .flex_col()
                .text_size(ty.label)
                .line_height(ty.label_line)
                .text_color(colors.inverse_heading);
            if !headers.is_empty() {
                let mut h_row = div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .bg(colors.inverse_subtle_hover)
                    .border_b(d.border)
                    .border_color(colors.inverse_panel_border)
                    .font_weight(ty.semibold);
                for (c_idx, cell) in headers.iter().enumerate() {
                    let mut cell_el = div()
                        .flex_1()
                        .min_w_0()
                        .px(d.block_gap)
                        .py(d.gap)
                        .child(cell.clone());
                    if c_idx > 0 {
                        cell_el = cell_el
                            .border_l(d.border)
                            .border_color(colors.inverse_panel_border);
                    }
                    h_row = h_row.child(cell_el);
                }
                table = table.child(h_row);
            }
            for (r_idx, row) in rows.iter().enumerate() {
                let mut r_el = div().w_full().min_w_0().flex();
                if r_idx + 1 < rows.len() {
                    r_el = r_el
                        .border_b(d.border)
                        .border_color(colors.inverse_panel_border);
                }
                for (c_idx, cell) in row.iter().enumerate() {
                    let mut cell_el = div()
                        .flex_1()
                        .min_w_0()
                        .px(d.block_gap)
                        .py(d.gap)
                        .child(cell.clone());
                    if c_idx > 0 {
                        cell_el = cell_el
                            .border_l(d.border)
                            .border_color(colors.inverse_panel_border);
                    }
                    r_el = r_el.child(cell_el);
                }
                table = table.child(r_el);
            }
            table.into_any_element()
        },
        RichBlock::Image { url, alt } => {
            let Some((app, cx)) = detail.as_mut() else {
                let url = url.clone();
                return div()
                    .id(ElementId::from(format!("gb-image-{key}")))
                    .cursor_pointer()
                    .text_color(colors.inverse_link)
                    .underline()
                    .on_click(move |_, _, _| open_external_url(&url))
                    .child(
                        if alt.is_empty() {
                            "查看图片".to_owned()
                        } else {
                            alt.clone()
                        },
                    )
                    .into_any_element();
            };
            match app.rich_image(url, cx) {
                RichImageState::Ready(image) => div()
                    .w_full()
                    .min_w_0()
                    .overflow_hidden()
                    .child(
                        img(image)
                            .id(ElementId::from(format!("gb-image-{key}-{url}")))
                            .max_w_full()
                            .max_h(px(super::ARTICLE_IMAGE_HEIGHT as f32))
                            .object_fit(ObjectFit::Contain),
                    )
                    .into_any_element(),
                state => div()
                    .w_full()
                    .min_w_0()
                    .px(d.block_gap)
                    .py(d.control_gap)
                    .rounded(d.control_radius)
                    .bg(colors.inverse_media)
                    .border(d.border)
                    .border_color(colors.inverse_rule)
                    .text_size(ty.caption)
                    .text_color(colors.inverse_text_muted)
                    .child(
                        if alt.is_empty() && matches!(state, RichImageState::Failed) {
                            "图片加载失败".to_string()
                        } else if alt.is_empty() {
                            "正在加载图片……".to_string()
                        } else {
                            format!("图片：{alt}")
                        },
                    )
                    .into_any_element(),
            }
        },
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
                .gap(d.small_gap)
                .child(
                    div()
                        .id(card_id)
                        .w_full()
                        .max_w(px(560.0))
                        .h(px(240.0))
                        .rounded(d.control_radius)
                        .bg(colors.inverse_media)
                        .border(d.border)
                        .border_color(colors.inverse_rule)
                        .cursor_pointer()
                        .hover(|s| s.border_color(colors.inverse_emphasis))
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(d.control_gap)
                        .on_click(move |_, _, _| {
                            open_external_url(&open_url);
                        })
                        .child(
                            div()
                                .w(px(54.0))
                                .h(px(38.0))
                                .rounded(d.panel_radius)
                                .bg(colors.accent)
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(svg_icon("icons/play.svg", 18.0, colors.surface)),
                        )
                        .child(
                            div()
                                .text_size(ty.label)
                                .font_weight(ty.semibold)
                                .text_color(colors.inverse_heading)
                                .child("YouTube 视频"),
                        )
                        .child(
                            div()
                                .text_size(ty.hint)
                                .text_color(colors.inverse_text_muted)
                                .child(format!("视频 ID：{video_id}")),
                        ),
                )
                .child(
                    div()
                        .id(link_id)
                        .cursor_pointer()
                        .text_size(ty.label)
                        .text_color(colors.inverse_link)
                        .underline()
                        .on_click(move |_, _, _| {
                            open_external_url(&link_url);
                        })
                        .child("在 YouTube 上观看"),
                )
                .into_any_element()
        },
        RichBlock::Spoiler { summary, body } => {
            let mut heading = div()
                .debug_selector(|| format!("spoiler-{key}"))
                .id(ElementId::from(format!("spoiler-{key}")))
                .px(d.block_gap)
                .py(px(7.0))
                .text_size(ty.caption)
                .font_weight(ty.semibold)
                .text_color(colors.inverse_heading);
            let revealed = if let Some((app, cx)) = detail.as_mut() {
                let revealed = app.is_spoiler_revealed(key);
                let toggle_key = key.to_owned();
                heading = heading
                    .cursor_pointer()
                    .hover(|s| s.bg(colors.surface.opacity(0.06)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.toggle_spoiler(toggle_key.clone(), cx);
                    }))
                    .child(format!("{} {summary}", if revealed { "▾" } else { "▸" }));
                revealed
            } else {
                heading = heading.child(summary.clone());
                true
            };
            let mut container = div()
                .w_full()
                .min_w_0()
                .rounded(d.control_radius)
                .border(d.border)
                .border_color(colors.inverse_rule)
                .bg(if revealed {
                    colors.surface.opacity(0.03)
                } else {
                    colors.inverse_surface_muted
                })
                .overflow_hidden()
                .flex()
                .flex_col()
                .child(heading);
            if revealed {
                let mut inner = div()
                    .w_full()
                    .min_w_0()
                    .p(d.block_gap)
                    .border_t(d.border)
                    .border_color(colors.inverse_rule)
                    .flex()
                    .flex_col()
                    .gap(d.gap);
                for (i, sub) in body.iter().enumerate() {
                    inner = inner.child(render_block(
                        theme,
                        sub,
                        &format!("{key}-sp{i}"),
                        update_categories,
                        in_quote,
                        detail,
                    ));
                }
                container = container.child(inner);
            }
            container.into_any_element()
        },
        RichBlock::UpdateChange { index, body } => {
            let category = update_categories
                .and_then(|cats| cats.get(*index))
                .map(|s| s.trim())
                .filter(|s| !s.is_empty());
            let mut wrap = div()
                .w_full()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(d.compact_gap);
            if let Some(cat) = category {
                wrap = wrap.child(
                    div()
                        .text_size(ty.hint)
                        .line_height(ty.caption_line)
                        .text_color(colors.inverse_emphasis)
                        .child(cat.to_string()),
                );
            }
            for (i, sub) in body.iter().enumerate() {
                wrap = wrap.child(render_block(
                    theme,
                    sub,
                    &format!("{key}-chg{i}"),
                    update_categories,
                    in_quote,
                    detail,
                ));
            }
            wrap.into_any_element()
        },
        RichBlock::Divider => div()
            .my(px(4.0))
            .h(px(1.0))
            .w_full()
            .bg(colors.inverse_panel_border)
            .into_any_element(),
    }
}

fn render_inlines(colors: &Colors, inlines: &[RichInline], key: &str) -> AnyElement {
    let mut text = String::new();
    let mut highlights: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
    let mut link_ranges: Vec<Range<usize>> = Vec::new();
    let mut link_urls: Vec<String> = Vec::new();

    for inline in inlines {
        match inline {
            RichInline::Text(s, style) => {
                let start = text.len();
                text.push_str(s);
                let range = start..text.len();
                let color = if style.red {
                    Some(colors.inverse_danger)
                } else {
                    style.link.as_ref().map(|_| colors.inverse_link)
                };
                if style.bold || style.italic || style.underline || color.is_some() {
                    highlights.push((
                        range.clone(),
                        HighlightStyle {
                            font_weight: style.bold.then_some(FontWeight::BOLD),
                            font_style: style.italic.then_some(FontStyle::Italic),
                            color,
                            underline: (style.underline || style.link.is_some()).then_some(UnderlineStyle {
                                thickness: px(1.0),
                                color,
                                wavy: false,
                            }),
                            ..HighlightStyle::default()
                        },
                    ));
                }
                if let Some(url) = &style.link {
                    link_ranges.push(range);
                    link_urls.push(url.clone());
                }
            },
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
                            color: Some(colors.inverse_heading),
                            background_color: Some(colors.surface.opacity(0.08)),
                            ..HighlightStyle::default()
                        },
                    ));
                }
            },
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
