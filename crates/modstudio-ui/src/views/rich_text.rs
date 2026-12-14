//! GPUI 原生富文本 AST 渲染器：将白名单 HTML 渲染为标题、正文、外链、表格、代码块、剧透折叠块与 YouTube 卡片。

use gpui_kit::component::StyledExt as _;
use gpui_kit::{
    AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, div, img, px,
};
use modstudio_community::rich_html::{RichBlock, RichInline};

use crate::{ModStudioApp, theme};

/// 将安全 HTML AST 块列表渲染为 GPUI 纵向容器。
pub fn render_rich_blocks(
    app: &mut ModStudioApp,
    blocks: &[RichBlock],
    scope_prefix: &str,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<> {
    let mut col = div().flex().flex_col().gap_2();
    for (idx, block) in blocks.iter().enumerate() {
        let key = format!("{scope_prefix}-{idx}");
        col = col.child(render_block(app, block, &key, cx));
    }
    col
}

fn render_block(
    app: &mut ModStudioApp,
    block: &RichBlock,
    key: &str,
    cx: &mut Context<ModStudioApp>,
) -> AnyElement {
    match block {
        RichBlock::Heading { level, inlines } => {
            let base = div().font_semibold().text_color(theme::ink());
            let sized = if *level <= 2 {
                base.text_base()
            } else {
                base.text_sm()
            };
            sized
                .child(render_inlines(inlines, key, cx))
                .into_any_element()
        }
        RichBlock::Paragraph(inlines) => div()
            .text_xs()
            .text_color(theme::ink())
            .child(render_inlines(inlines, key, cx))
            .into_any_element(),
        RichBlock::Quote(children) => {
            let mut inner = div()
                .pl_3()
                .py_1()
                .border_l_2()
                .border_color(theme::vermilion())
                .bg(theme::paper())
                .rounded_r(px(4.0))
                .flex()
                .flex_col()
                .gap_1();
            for (i, child) in children.iter().enumerate() {
                inner = inner.child(render_block(app, child, &format!("{key}-q{i}"), cx));
            }
            inner.into_any_element()
        }
        RichBlock::List { ordered, items } => {
            let mut list = div().flex().flex_col().gap_1().pl_2();
            for (i, inlines) in items.iter().enumerate() {
                let bullet = if *ordered {
                    format!("{}.", i + 1)
                } else {
                    "•".to_string()
                };
                list = list.child(
                    div()
                        .flex()
                        .gap_2()
                        .text_xs()
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_color(theme::muted_ink())
                                .child(bullet),
                        )
                        .child(div().flex_1().child(render_inlines(
                            inlines,
                            &format!("{key}-li{i}"),
                            cx,
                        ))),
                );
            }
            list.into_any_element()
        }
        RichBlock::CodeBlock(code) => div()
            .p_2()
            .rounded(px(6.0))
            .bg(theme::surface_ink())
            .text_color(theme::paper())
            .text_xs()
            .child(code.clone())
            .into_any_element(),
        RichBlock::Table { headers, rows } => {
            let mut table = div()
                .rounded(px(6.0))
                .border_1()
                .border_color(theme::rule())
                .overflow_hidden()
                .flex()
                .flex_col()
                .text_xs();
            if !headers.is_empty() {
                let mut h_row = div()
                    .flex()
                    .bg(theme::peach())
                    .border_b_1()
                    .border_color(theme::rule())
                    .font_semibold();
                for cell in headers {
                    h_row = h_row.child(div().flex_1().px_2().py_1().child(cell.clone()));
                }
                table = table.child(h_row);
            }
            for row in rows {
                let mut r_el = div()
                    .flex()
                    .border_b_1()
                    .border_color(theme::rule())
                    .bg(theme::paper());
                for cell in row {
                    r_el = r_el.child(div().flex_1().px_2().py_1().child(cell.clone()));
                }
                table = table.child(r_el);
            }
            table.into_any_element()
        }
        RichBlock::Image { url, alt } => {
            let cached = app.community.request_image(url, cx);
            let mut box_el = div()
                .p_2()
                .rounded(px(6.0))
                .bg(theme::paper())
                .border_1()
                .border_color(theme::rule())
                .flex()
                .flex_col()
                .gap_1();
            if let Some(image) = cached {
                box_el = box_el.child(img(image).max_w(px(520.0)).max_h(px(320.0)));
            } else {
                box_el = box_el.child(div().text_xs().text_color(theme::muted_ink()).child(
                    if alt.is_empty() {
                        "正在加载图片……".to_string()
                    } else {
                        format!("图片：{alt}")
                    },
                ));
            }
            box_el.into_any_element()
        }
        RichBlock::YouTube { video_id, url } => {
            let open_url = url.clone();
            let card_id = gpui_kit::ElementId::from(format!("yt-{key}"));
            div()
                .id(card_id)
                .p_3()
                .rounded(px(6.0))
                .bg(theme::surface_ink())
                .text_color(theme::paper())
                .cursor_pointer()
                .hover(|s| s.bg(theme::vermilion()))
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .on_click(move |_, _, _| {
                    open_external_url(&open_url);
                })
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(div().text_xs().font_semibold().child("YouTube 演示视频"))
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme::ink_muted())
                                .child(format!("视频 ID：{video_id}（点击在浏览器中打开）")),
                        ),
                )
                .child(div().text_xs().font_semibold().child("打开 ▶"))
                .into_any_element()
        }
        RichBlock::Spoiler { summary, body } => {
            let spoiler_key = key.to_string();
            let revealed = app.community.revealed_spoilers.contains(&spoiler_key);
            let toggle_key = spoiler_key.clone();
            let btn_id = gpui_kit::ElementId::from(format!("spoiler-{key}"));

            let mut container = div()
                .rounded(px(6.0))
                .border_1()
                .border_color(theme::rule())
                .bg(theme::paper())
                .flex()
                .flex_col()
                .child(
                    div()
                        .id(btn_id)
                        .px_3()
                        .py_1()
                        .cursor_pointer()
                        .bg(theme::peach())
                        .text_xs()
                        .font_semibold()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if !this.community.revealed_spoilers.remove(&toggle_key) {
                                this.community.revealed_spoilers.insert(toggle_key.clone());
                            }
                            cx.notify();
                        }))
                        .child(format!("{} {summary}", if revealed { "▾" } else { "▸" })),
                );
            if revealed {
                let mut inner = div().p_2().flex().flex_col().gap_1();
                for (i, sub) in body.iter().enumerate() {
                    inner = inner.child(render_block(app, sub, &format!("{key}-sp{i}"), cx));
                }
                container = container.child(inner);
            }
            container.into_any_element()
        }
        RichBlock::Divider => div()
            .h(px(1.0))
            .w_full()
            .bg(theme::rule())
            .into_any_element(),
    }
}

fn render_inlines(
    inlines: &[RichInline],
    key: &str,
    _cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<> {
    let mut row = div().flex().flex_wrap().items_center().gap_1();
    for (idx, inline) in inlines.iter().enumerate() {
        match inline {
            RichInline::Text(text) => {
                row = row.child(div().child(text.clone()));
            }
            RichInline::Bold(text) => {
                row = row.child(div().font_semibold().child(text.clone()));
            }
            RichInline::Italic(text) => {
                row = row.child(div().italic().child(text.clone()));
            }
            RichInline::Code(text) => {
                row = row.child(
                    div()
                        .px_1()
                        .rounded(px(3.0))
                        .bg(theme::peach())
                        .text_color(theme::ink())
                        .child(text.clone()),
                );
            }
            RichInline::Link { text, url } => {
                let href = url.clone();
                let id = gpui_kit::ElementId::from(format!("lnk-{key}-{idx}"));
                row = row.child(
                    div()
                        .id(id)
                        .cursor_pointer()
                        .text_color(theme::vermilion())
                        .underline()
                        .on_click(move |_, _, _| {
                            open_external_url(&href);
                        })
                        .child(text.clone()),
                );
            }
            RichInline::LineBreak => {
                row = row.child(div().w_full().h(px(1.0)));
            }
        }
    }
    row
}

pub fn open_external_url(url: &str) {
    if url.starts_with("https://") || url.starts_with("http://") {
        let _ = std::process::Command::new("explorer.exe").arg(url).spawn();
    }
}
