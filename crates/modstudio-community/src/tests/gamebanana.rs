use super::*;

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
