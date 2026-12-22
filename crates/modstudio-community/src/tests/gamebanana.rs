use serde_json::json;

use super::*;

#[test]
fn author_names_keep_the_first_spelling_and_order_across_credit_groups() {
    let entries = json!([[" Alice "], ["李明"], ["alice"], [" "], ["Li, Jr."], ["李明"]]);
    let text = json!("Blue Team；李明、blue team, 李明");
    let groups = json!({ "A": [["甲"], ["乙"]], "B": [[" 甲 "], ["丙"]] });
    assert_eq!(parse_authors(Some(&entries), Some(&text), None), "Alice、李明、Li, Jr.");
    assert_eq!(
        parse_authors(Some(&json!([[" "]])), Some(&text), None),
        "Blue Team、李明"
    );
    assert_eq!(
        parse_authors(None, None, Some(&json!(groups.to_string()))),
        "甲、乙、丙"
    );
    assert_eq!(parse_authors(None, None, Some(&json!("甲，乙，甲"))), "甲、乙");
    assert_eq!(parse_authors(None, Some(&json!(" ")), None), "未知作者");
}

#[test]
fn author_names_are_plain_text_before_deduplication() {
    let font = r#"<font dir="auto" style="vertical-align: inherit;">"#;
    let entries = json!([
        [format!("{font}{font}warren123qwe</font></font>"), "", 4325715, ""],
        ["<b>Blue</b> &amp; Red"],
        [" WARREN123QWE "],
        ["<a>Li, Jr.</a>"],
        ["Blue & Red"],
        ["<style>ignored</style><i>&nbsp;</i>"],
    ]);
    assert_eq!(
        parse_authors(Some(&entries), None, None),
        "warren123qwe、Blue & Red、Li, Jr."
    );
}

#[test]
fn author_text_is_decoded_before_splitting_names() {
    let empty = json!([["<span> </span>"]]);
    let text = json!(r#"<font style="vertical-align: inherit;">A &amp; B</font>;小明、a &amp; b；&lt;Team&gt;"#);
    assert_eq!(parse_authors(Some(&empty), Some(&text), None), "A & B、小明、<Team>");
    assert_eq!(parse_authors(None, None, Some(&text)), "A & B、小明、<Team>");
    assert_eq!(parse_authors(Some(&empty), None, None), "未知作者");
}

#[test]
fn legacy_author_groups_keep_their_input_order() {
    let groups = json!(r#"{"Z":[["<b>乙</b>"],["Alice"]],"A":[["甲"],["乙"],["<i>alice</i>"]]}"#);
    assert_eq!(parse_authors(None, None, Some(&groups)), "乙、Alice、甲");
}

#[test]
fn submitters_and_posters_keep_their_member_ids() {
    for id in [json!("5957090"), json!(5957090)] {
        let author = parse_author(Some(&json!({ "_idRow": id, "_sName": "Example" })));
        assert_eq!(author.id, 5957090);
        assert_eq!(author.name, "Example");
    }
    assert_eq!(parse_author(None).id, 0);
    assert_eq!(parse_author(Some(&json!({}))).id, 0);
}

#[test]
fn liked_submissions_page_by_all_types_and_only_return_valid_mod_ids() {
    let mut data = json!({
        "_aMetadata": { "_nRecordCount": 317, "_nPerpage": 15, "_bIsComplete": false },
        "_aRecords": [{ "_sModelName": "Tool", "_idRow": 1 }]
    });
    assert_eq!(parse_liked_mods(&data, 20).unwrap(), (vec![], Some(21)));
    data["_aRecords"] = json!([
        { "_sModelName": "Mod", "_idRow": 18 },
        { "_sModelName": "Tutorial", "_idRow": 19 },
        { "_sModelName": "Mod", "_idRow": "23" },
        { "_sModelName": "Mod", "_idRow": 0 },
        { "_sModelName": "Mod" }
    ]);
    assert_eq!(parse_liked_mods(&data, 21).unwrap(), (vec![18, 23], Some(22)));
    assert_eq!(parse_liked_mods(&data, 22).unwrap(), (vec![18, 23], None));
    data["_aMetadata"]["_bIsComplete"] = json!(true);
    assert_eq!(parse_liked_mods(&data, 1).unwrap().1, None);
    assert_eq!(
        parse_liked_mods(&json!({ "_aRecords": [] }), 1).unwrap(),
        (vec![], None)
    );
    assert!(parse_liked_mods(&json!({ "_sError": "failed" }), 1).is_err());
    assert!(parse_liked_mods(&json!({ "_aRecords": [{}] }), 1).is_err());
}

#[test]

fn mod_search_keeps_distinct_ids_for_the_same_name_and_filters_by_game() {

    let mut data = json!({
        "_aMetadata": { "_bIsComplete": false },
        "_aRecords": [
            { "_sModelName": "Mod", "_aGame": { "_idRow": "23" }, "_idRow": 10,
              "_sName": " 示例 ", "_aSubmitter": { "_sName": "甲" } },
            { "_sModelName": "Mod", "_aGame": { "_idRow": 23 }, "_idRow": "11", "_sName": "示例" },
            { "_sModelName": "Mod", "_aGame": { "_idRow": 24 }, "_idRow": 12, "_sName": "示例" },
            { "_sModelName": "Tool", "_aGame": { "_idRow": 23 }, "_idRow": 13, "_sName": "示例" },
            { "_sModelName": "Mod", "_aGame": { "_idRow": 23 }, "_idRow": 0, "_sName": "示例" },
            { "_sModelName": "Mod", "_aGame": { "_idRow": 23 }, "_idRow": 14, "_sName": " " }
        ]
    });

    let (hits, next) = parse_mod_search(&data, 23, "示例", 2).unwrap();

    assert_eq!(next, Some(3));

    assert_eq!(hits.len(), 2);

    assert_eq!(hits[0].name, "示例");

    assert_eq!(hits[0].author, "甲");

    assert_eq!(hits[1].author, "未知作者");

    assert_eq!((hits[0].id, hits[1].id), (10, 11));

    data["_aMetadata"]["_bIsComplete"] = json!(true);

    data["_aRecords"][0]["_sName"] = json!("示例,Variant A");

    let (hits, next) = parse_mod_search(&data, 23, "示例,variant", 3).unwrap();

    assert_eq!(hits.len(), 1);

    assert_eq!(hits[0].id, 10);

    assert_eq!(next, None);

    let (empty, next) = parse_mod_search(&json!({ "_aRecords": [] }), 23, "示例", 1).unwrap();

    assert!(empty.is_empty() && next.is_none());

    assert!(parse_mod_search(&json!({ "_sError": "failed" }), 23, "示例", 1).is_err());

    assert!(parse_mod_search(&json!({ "_aRecords": [{}] }), 23, "示例", 1).is_err());
}

#[test]
fn parts_cover_the_archive_once_including_the_tail() {
    for total in [FIRST_PART + 3, FIRST_PART * 4 + 1, 40140226] {
        let mut next = FIRST_PART;
        let mut count = 1;
        for (start, end) in download_parts(total) {
            assert_eq!(start, next);
            assert!((start..start + 4 * 1024 * 1024).contains(&end));
            next = end + 1;
            count += 1;
        }
        assert_eq!(next, total);
        assert!(count >= 4);
    }
}

#[test]
fn only_accepts_the_requested_partial_content() {
    for (status, range, expected) in [
        (206, "bytes 2-5/6", Some(6)),
        (200, "bytes 2-5/6", None),
        (206, "bytes 1-4/6", None),
        (206, "bytes 2-5/5", None),
        (206, "bytes 2-5/*", None),
    ] {
        let response = http::Response::builder()
            .status(status)
            .header(CONTENT_RANGE, range)
            .body("")
            .unwrap()
            .into();
        assert_eq!(range_total(&response, 2, 5), expected);
    }
}

#[tokio::test]
async fn out_of_order_writes_preserve_offsets_and_count_actual_bytes() {
    let file = NamedTempFile::new().unwrap();
    let mut received = 0;
    for (start, data) in [(3, "def"), (0, "abc")] {
        let mut writer = file.reopen().unwrap();
        writer.seek(SeekFrom::Start(start)).unwrap();
        let response = http::Response::new(data).into();
        write_response(response, &mut writer, Some(3), |bytes| received += bytes)
            .await
            .unwrap();
    }
    assert_eq!(received, 6);
    assert_eq!(fs::read(file.path()).unwrap(), b"abcdef");
}

#[tokio::test]
async fn rejects_truncated_and_oversized_parts() {
    for data in ["ab", "abcd"] {
        let mut writer = tempfile::tempfile().unwrap();
        let response = http::Response::new(data).into();
        assert!(
            write_response(response, &mut writer, Some(3), |_| {})
                .await
                .is_err()
        );
    }
}
