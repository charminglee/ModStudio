//! 基于 scraper（html5ever）的安全 HTML 白名单富文本 AST（替代 iframe 与 DOMPurify）。

use ego_tree::NodeRef;
use scraper::{Html, Node};
use url::Url;

use crate::GameBananaChangeItem;
use crate::image_cache::parse_gamebanana_image_url;

/// 行内富文本片段。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RichInline {
    Text(String),
    Bold(String),
    Italic(String),
    Code(String),
    Link { text: String, url: String },
    LineBreak,
}

/// 块级富文本节点。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RichBlock {
    Heading {
        level: u8,
        inlines: Vec<RichInline>,
    },
    Paragraph(Vec<RichInline>),
    Quote(Vec<RichBlock>),
    List {
        ordered: bool,
        items: Vec<Vec<RichInline>>,
    },
    CodeBlock(String),
    Table {
        headers: Vec<String>,
        rows: Vec<Vec<String>>,
    },
    Image {
        url: String,
        alt: String,
    },
    YouTube {
        video_id: String,
        url: String,
    },
    Spoiler {
        summary: String,
        body: Vec<RichBlock>,
    },
    UpdateChange {
        index: usize,
        body: Vec<RichBlock>,
    },
    Divider,
}

/// 构造与原版 `updateTranslationHtml` 一致的更新记录待翻译 HTML，
/// 将更新说明正文与各条变更项拼合，方便整条更新一次请求翻译并保留分类标题槽位。
pub fn build_update_translation_html(
    description: &str,
    changes: &[GameBananaChangeItem],
) -> String {
    let mut out = String::from(description);
    for (index, change) in changes.iter().enumerate() {
        out.push_str(&format!(
            "<div data-ntemm-update-change=\"{index}\"><div>{}</div></div>",
            change.text
        ));
    }
    out
}

/// 仅放行安全的 `https://` 或 `http://` 外链（支持相对路径基于 `https://gamebanana.com/` 解析），
/// 拒绝 `javascript:`、`data:`、`file:` 等协议。
pub fn sanitize_external_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') {
        return None;
    }
    let base = Url::parse("https://gamebanana.com/").ok()?;
    let parsed = base.join(trimmed).ok()?;
    if matches!(parsed.scheme(), "https" | "http") {
        Some(parsed.to_string())
    } else {
        None
    }
}

/// 提取 HTML 中真正需要翻译的标准化正文（1:1 对齐原版 `getTranslatableText`）：
/// 忽略代码块、脚本、样式、SVG、iframe 与 `translate="no"` / `.notranslate` 等受保护区域及纯链接，
/// 用于判断是否展示翻译按钮及校验译文是否实际改变了正文。
pub fn extract_translatable_text(html: &str) -> String {
    if html.trim().is_empty() {
        return String::new();
    }
    let fragment = Html::parse_fragment(html);
    let mut parts = Vec::new();
    collect_translatable_text(*fragment.root_element(), false, &mut parts);
    let mut normalized = String::new();
    for part in parts {
        for ch in part.chars() {
            if ch.is_alphanumeric() {
                for lower in ch.to_lowercase() {
                    normalized.push(lower);
                }
            }
        }
    }
    normalized
}

fn is_protected_translation_element(el: &scraper::node::Element) -> bool {
    let tag = el.name().to_ascii_lowercase();
    if matches!(
        tag.as_str(),
        "script"
            | "style"
            | "template"
            | "noscript"
            | "svg"
            | "math"
            | "iframe"
            | "object"
            | "embed"
            | "textarea"
            | "code"
            | "pre"
            | "kbd"
            | "samp"
    ) {
        return true;
    }
    if el.attr("hidden").is_some() {
        return true;
    }
    if el
        .attr("translate")
        .is_some_and(|v| v.eq_ignore_ascii_case("no"))
    {
        return true;
    }
    if el
        .attr("data-translate")
        .is_some_and(|v| v.eq_ignore_ascii_case("no"))
    {
        return true;
    }
    el.attr("class").is_some_and(|classes| {
        classes
            .split_whitespace()
            .any(|c| c.eq_ignore_ascii_case("notranslate"))
    })
}

fn looks_like_bare_url(text: &str) -> bool {
    if text.chars().any(char::is_whitespace) {
        return false;
    }
    let lower = text.to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("www.")
}

fn collect_translatable_text(parent: NodeRef<'_, Node>, protected: bool, parts: &mut Vec<String>) {
    for child in parent.children() {
        match child.value() {
            Node::Text(text) if !protected => {
                let trimmed = text.text.trim();
                if trimmed.chars().any(char::is_alphabetic) && !looks_like_bare_url(trimmed) {
                    parts.push(trimmed.to_string());
                }
            }
            Node::Element(el) => {
                let child_protected = protected || is_protected_translation_element(el);
                if !child_protected {
                    collect_translatable_text(child, false, parts);
                }
            }
            _ => {}
        }
    }
}

/// 从 YouTube 嵌入或观看地址中提取合法视频 ID。
pub fn extract_youtube_id(raw: &str) -> Option<String> {
    let parsed = Url::parse(raw.trim()).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    let candidate = if host == "youtu.be" || host == "www.youtu.be" {
        parsed
            .path()
            .trim_matches('/')
            .split('/')
            .next()?
            .to_string()
    } else if host.ends_with("youtube.com") || host.ends_with("youtube-nocookie.com") {
        if let Some(rest) = parsed.path().strip_prefix("/embed/") {
            rest.split('/').next()?.to_string()
        } else if let Some(rest) = parsed.path().strip_prefix("/shorts/") {
            rest.split('/').next()?.to_string()
        } else {
            parsed
                .query_pairs()
                .find(|(k, _)| k == "v")
                .map(|(_, v)| v.into_owned())?
        }
    } else {
        return None;
    };

    let valid = (6..=20).contains(&candidate.len())
        && candidate
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    valid.then_some(candidate)
}

/// 将任意社区 HTML 字符串按安全白名单解析为不可变富文本块列表。
pub fn parse_safe_html(html: &str) -> Vec<RichBlock> {
    if html.trim().is_empty() {
        return Vec::new();
    }
    let fragment = Html::parse_fragment(html);
    let mut blocks = Vec::new();
    let mut pending_inlines = Vec::new();
    collect_children(*fragment.root_element(), &mut blocks, &mut pending_inlines);
    flush_paragraph(&mut blocks, &mut pending_inlines);
    blocks
}

fn flush_paragraph(blocks: &mut Vec<RichBlock>, pending: &mut Vec<RichInline>) {
    let trimmed = trim_inlines(std::mem::take(pending));
    if !trimmed.is_empty() {
        blocks.push(RichBlock::Paragraph(trimmed));
    }
}

fn is_blocked_tag(tag: &str) -> bool {
    matches!(
        tag,
        "script" | "style" | "noscript" | "object" | "embed" | "form" | "input" | "button" | "svg"
    )
}

fn is_spoiler_element(el: &scraper::node::Element) -> bool {
    let name = el.name();
    if matches!(name, "details" | "spoiler") {
        return true;
    }
    el.attr("class").is_some_and(|classes| {
        classes
            .split_whitespace()
            .any(|c| c.eq_ignore_ascii_case("spoiler"))
    })
}

fn collect_children(
    parent: NodeRef<'_, Node>,
    blocks: &mut Vec<RichBlock>,
    pending: &mut Vec<RichInline>,
) {
    for child in parent.children() {
        collect_single_node(child, blocks, pending);
    }
}

fn collect_single_node(
    child: NodeRef<'_, Node>,
    blocks: &mut Vec<RichBlock>,
    pending: &mut Vec<RichInline>,
) {
    match child.value() {
        Node::Text(text) => {
            push_normalized_text(pending, &text.text);
        }
        Node::Element(el) => {
            let tag = el.name().to_ascii_lowercase();
            if is_blocked_tag(&tag) {
                return;
            }

            if let Some(change_idx) = el
                .attr("data-ntemm-update-change")
                .and_then(|v| v.trim().parse::<usize>().ok())
            {
                flush_paragraph(blocks, pending);
                let mut body = Vec::new();
                let mut body_inlines = Vec::new();
                collect_children(child, &mut body, &mut body_inlines);
                flush_paragraph(&mut body, &mut body_inlines);
                if !body.is_empty() {
                    blocks.push(RichBlock::UpdateChange {
                        index: change_idx,
                        body,
                    });
                }
                return;
            }

            if is_spoiler_element(el) {
                flush_paragraph(blocks, pending);
                let mut summary = "剧透／折叠内容".to_string();
                let mut body = Vec::new();
                let mut body_inlines = Vec::new();
                for sub in child.children() {
                    if let Node::Element(sub_el) = sub.value()
                        && sub_el.name().eq_ignore_ascii_case("summary")
                    {
                        let s = collect_plain_text(sub).trim().to_string();
                        if !s.is_empty() {
                            summary = s;
                        }
                        continue;
                    }
                    collect_single_node(sub, &mut body, &mut body_inlines);
                }
                flush_paragraph(&mut body, &mut body_inlines);
                if !body.is_empty() {
                    blocks.push(RichBlock::Spoiler { summary, body });
                }
                return;
            }

            match tag.as_str() {
                "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                    flush_paragraph(blocks, pending);
                    let level = tag.as_bytes()[1].saturating_sub(b'0').clamp(1, 6);
                    let mut inlines = Vec::new();
                    collect_inlines(child, &mut inlines);
                    let inlines = trim_inlines(inlines);
                    if !inlines.is_empty() {
                        blocks.push(RichBlock::Heading { level, inlines });
                    }
                }
                "p" => {
                    flush_paragraph(blocks, pending);
                    let mut sub_inlines = Vec::new();
                    collect_children(child, blocks, &mut sub_inlines);
                    flush_paragraph(blocks, &mut sub_inlines);
                }
                "blockquote" => {
                    flush_paragraph(blocks, pending);
                    let mut quoted = Vec::new();
                    let mut q_inlines = Vec::new();
                    collect_children(child, &mut quoted, &mut q_inlines);
                    flush_paragraph(&mut quoted, &mut q_inlines);
                    if !quoted.is_empty() {
                        blocks.push(RichBlock::Quote(quoted));
                    }
                }
                "ul" | "ol" => {
                    flush_paragraph(blocks, pending);
                    let ordered = tag == "ol";
                    let mut items = Vec::new();
                    for sub in child.children() {
                        if let Node::Element(li) = sub.value()
                            && li.name().eq_ignore_ascii_case("li")
                        {
                            let mut inlines = Vec::new();
                            collect_inlines(sub, &mut inlines);
                            let inlines = trim_inlines(inlines);
                            if !inlines.is_empty() {
                                items.push(inlines);
                            }
                        }
                    }
                    if !items.is_empty() {
                        blocks.push(RichBlock::List { ordered, items });
                    }
                }
                "pre" => {
                    flush_paragraph(blocks, pending);
                    let code = collect_plain_text(child).trim_matches('\n').to_string();
                    if !code.trim().is_empty() {
                        blocks.push(RichBlock::CodeBlock(code));
                    }
                }
                "table" => {
                    flush_paragraph(blocks, pending);
                    if let Some(tbl) = parse_table(child) {
                        blocks.push(tbl);
                    }
                }
                "hr" => {
                    flush_paragraph(blocks, pending);
                    blocks.push(RichBlock::Divider);
                }
                "img" => {
                    if let Some(src) = el.attr("src") {
                        let safe_url = parse_gamebanana_image_url(src)
                            .map(|u| u.to_string())
                            .or_else(|| sanitize_external_url(src));
                        if let Some(url) = safe_url {
                            flush_paragraph(blocks, pending);
                            let alt = el.attr("alt").unwrap_or("").trim().to_string();
                            blocks.push(RichBlock::Image { url, alt });
                        }
                    }
                }
                "iframe" => {
                    if let Some(src) = el.attr("src")
                        && let Some(video_id) = extract_youtube_id(src)
                    {
                        flush_paragraph(blocks, pending);
                        blocks.push(RichBlock::YouTube {
                            url: format!("https://www.youtube.com/watch?v={video_id}"),
                            video_id,
                        });
                    }
                }
                "br" => pending.push(RichInline::LineBreak),
                "b" | "strong" => {
                    let text = collect_plain_text(child);
                    let cleaned = collapse_ws(&text);
                    if !cleaned.is_empty() {
                        pending.push(RichInline::Bold(cleaned));
                    }
                }
                "i" | "em" => {
                    let text = collect_plain_text(child);
                    let cleaned = collapse_ws(&text);
                    if !cleaned.is_empty() {
                        pending.push(RichInline::Italic(cleaned));
                    }
                }
                "code" => {
                    let text = collect_plain_text(child).trim().to_string();
                    if !text.is_empty() {
                        pending.push(RichInline::Code(text));
                    }
                }
                "a" => {
                    let href = el.attr("href").unwrap_or("");
                    if let Some(video_id) = extract_youtube_id(href) {
                        flush_paragraph(blocks, pending);
                        blocks.push(RichBlock::YouTube {
                            url: format!("https://www.youtube.com/watch?v={video_id}"),
                            video_id,
                        });
                    } else if let Some(url) = sanitize_external_url(href) {
                        let label = collapse_ws(&collect_plain_text(child));
                        let text = if label.is_empty() { url.clone() } else { label };
                        pending.push(RichInline::Link { text, url });
                    } else {
                        collect_inlines(child, pending);
                    }
                }
                "div" | "section" | "article" | "header" | "footer" | "figure" => {
                    flush_paragraph(blocks, pending);
                    let mut sub_inlines = Vec::new();
                    collect_children(child, blocks, &mut sub_inlines);
                    flush_paragraph(blocks, &mut sub_inlines);
                }
                _ => {
                    collect_children(child, blocks, pending);
                }
            }
        }
        _ => {}
    }
}

fn collect_inlines(parent: NodeRef<'_, Node>, out: &mut Vec<RichInline>) {
    for child in parent.children() {
        match child.value() {
            Node::Text(t) => push_normalized_text(out, &t.text),
            Node::Element(el) => {
                let tag = el.name().to_ascii_lowercase();
                if is_blocked_tag(&tag) {
                    continue;
                }
                match tag.as_str() {
                    "br" => out.push(RichInline::LineBreak),
                    "b" | "strong" => {
                        let cleaned = collapse_ws(&collect_plain_text(child));
                        if !cleaned.is_empty() {
                            out.push(RichInline::Bold(cleaned));
                        }
                    }
                    "i" | "em" => {
                        let cleaned = collapse_ws(&collect_plain_text(child));
                        if !cleaned.is_empty() {
                            out.push(RichInline::Italic(cleaned));
                        }
                    }
                    "code" => {
                        let cleaned = collect_plain_text(child).trim().to_string();
                        if !cleaned.is_empty() {
                            out.push(RichInline::Code(cleaned));
                        }
                    }
                    "a" => {
                        if let Some(url) = el.attr("href").and_then(sanitize_external_url) {
                            let label = collapse_ws(&collect_plain_text(child));
                            let text = if label.is_empty() { url.clone() } else { label };
                            out.push(RichInline::Link { text, url });
                        } else {
                            collect_inlines(child, out);
                        }
                    }
                    _ => collect_inlines(child, out),
                }
            }
            _ => {}
        }
    }
}

fn parse_table(table: NodeRef<'_, Node>) -> Option<RichBlock> {
    let mut headers = Vec::new();
    let mut rows = Vec::new();
    collect_table_rows(table, &mut headers, &mut rows);
    if headers.is_empty() && rows.is_empty() {
        None
    } else {
        Some(RichBlock::Table { headers, rows })
    }
}

fn collect_table_rows(
    node: NodeRef<'_, Node>,
    headers: &mut Vec<String>,
    rows: &mut Vec<Vec<String>>,
) {
    for child in node.children() {
        if let Node::Element(el) = child.value() {
            let tag = el.name().to_ascii_lowercase();
            if tag == "tr" {
                let mut th_cells = Vec::new();
                let mut td_cells = Vec::new();
                for cell in child.children() {
                    if let Node::Element(c_el) = cell.value() {
                        let c_tag = c_el.name().to_ascii_lowercase();
                        let txt = collapse_ws(&collect_plain_text(cell));
                        if c_tag == "th" {
                            th_cells.push(txt);
                        } else if c_tag == "td" {
                            td_cells.push(txt);
                        }
                    }
                }
                if !th_cells.is_empty() && headers.is_empty() {
                    *headers = th_cells;
                } else if !td_cells.is_empty() {
                    rows.push(td_cells);
                } else if !th_cells.is_empty() {
                    rows.push(th_cells);
                }
            } else if matches!(tag.as_str(), "thead" | "tbody" | "tfoot") {
                collect_table_rows(child, headers, rows);
            }
        }
    }
}

fn collect_plain_text(node: NodeRef<'_, Node>) -> String {
    let mut buf = String::new();
    for child in node.children() {
        match child.value() {
            Node::Text(t) => buf.push_str(&t.text),
            Node::Element(el) if !is_blocked_tag(&el.name().to_ascii_lowercase()) => {
                buf.push_str(&collect_plain_text(child));
            }
            _ => {}
        }
    }
    buf
}

fn collapse_ws(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut prev_ws = false;
    for ch in text.chars() {
        if ch.is_whitespace() {
            if !prev_ws {
                out.push(' ');
                prev_ws = true;
            }
        } else {
            out.push(ch);
            prev_ws = false;
        }
    }
    out.trim().to_string()
}

fn push_normalized_text(out: &mut Vec<RichInline>, raw: &str) {
    let mut out_str = String::new();
    let mut prev_ws = false;
    for ch in raw.chars() {
        if ch.is_whitespace() {
            if !prev_ws {
                out_str.push(' ');
                prev_ws = true;
            }
        } else {
            out_str.push(ch);
            prev_ws = false;
        }
    }
    if out_str.is_empty() {
        return;
    }
    if out_str == " " && out.is_empty() {
        return;
    }
    if let Some(RichInline::Text(last)) = out.last_mut() {
        if last.ends_with(' ') && out_str.starts_with(' ') {
            last.push_str(&out_str[1..]);
        } else {
            last.push_str(&out_str);
        }
    } else {
        out.push(RichInline::Text(out_str));
    }
}

fn trim_inlines(mut list: Vec<RichInline>) -> Vec<RichInline> {
    while let Some(first) = list.first_mut() {
        match first {
            RichInline::LineBreak => {
                list.remove(0);
            }
            RichInline::Text(s) => {
                let t = s.trim_start().to_string();
                if t.is_empty() {
                    list.remove(0);
                } else {
                    *s = t;
                    break;
                }
            }
            _ => break,
        }
    }
    while let Some(last) = list.last_mut() {
        match last {
            RichInline::LineBreak => {
                list.pop();
            }
            RichInline::Text(s) => {
                let t = s.trim_end().to_string();
                if t.is_empty() {
                    list.pop();
                } else {
                    *s = t;
                    break;
                }
            }
            _ => break,
        }
    }
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_scripts_and_javascript_urls_and_extracts_youtube_and_spoiler() {
        let html = r#"
            <h2>Install Guide</h2>
            <p>Hello <b>World</b> <a href="javascript:alert(1)">bad</a> and <a href="https://gamebanana.com">good</a></p>
            <script>alert('xss')</script>
            <iframe src="https://www.youtube.com/embed/dQw4w9WgXcQ"></iframe>
            <div class="Spoiler"><p>Hidden tip</p></div>
            <table><tr><th>Key</th><th>Val</th></tr><tr><td>A</td><td>1</td></tr></table>
            <pre><code>mod_P.pak</code></pre>
        "#;

        let blocks = parse_safe_html(html);
        assert!(matches!(blocks[0], RichBlock::Heading { level: 2, .. }));
        assert!(blocks.iter().any(|b| matches!(
            b,
            RichBlock::YouTube { video_id, .. } if video_id == "dQw4w9WgXcQ"
        )));
        assert!(
            blocks
                .iter()
                .any(|b| matches!(b, RichBlock::Spoiler { .. }))
        );
        assert!(blocks.iter().any(|b| matches!(
            b,
            RichBlock::Table { headers, rows } if headers == &["Key", "Val"] && rows.len() == 1
        )));
        assert!(blocks.iter().any(|b| matches!(
            b,
            RichBlock::CodeBlock(code) if code == "mod_P.pak"
        )));

        // 确保脚本与 javascript: 链接均未进入 AST
        let serialized = format!("{blocks:?}");
        assert!(!serialized.contains("alert('xss')"));
        assert!(!serialized.contains("javascript:"));
    }

    #[test]
    fn parses_update_changes_and_extracts_translatable_text() {
        let html = build_update_translation_html(
            "<p>Overview <code>mod_P.pak</code></p>",
            &[
                GameBananaChangeItem {
                    category: "Bugfix".to_string(),
                    text: "Fixed <b>crash</b>".to_string(),
                },
                GameBananaChangeItem {
                    category: "Addition".to_string(),
                    text: "<a href=\"/mods/123\">Details</a>".to_string(),
                },
            ],
        );
        let blocks = parse_safe_html(&html);
        assert!(matches!(blocks[0], RichBlock::Paragraph(_)));
        assert!(matches!(
            blocks.get(1),
            Some(RichBlock::UpdateChange { index: 0, .. })
        ));
        assert!(matches!(
            blocks.get(2),
            Some(RichBlock::UpdateChange { index: 1, .. })
        ));

        assert_eq!(
            extract_translatable_text(
                "<pre>code only</pre><a href=\"https://a.b\">https://a.b</a>"
            ),
            ""
        );
        assert_eq!(
            extract_translatable_text(
                "<p>Hello, World! <code>skip_me</code> <span translate=\"no\">NO</span></p>"
            ),
            "helloworld"
        );
        assert_eq!(
            sanitize_external_url("/mods/123").as_deref(),
            Some("https://gamebanana.com/mods/123")
        );
    }
}
