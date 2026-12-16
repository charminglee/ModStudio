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
        extract_translatable_text("<pre>code only</pre><a href=\"https://a.b\">https://a.b</a>"),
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
