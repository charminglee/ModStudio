use super::*;
use gpui::TestAppContext;

#[gpui::test]
fn settings_flush_normalizes_both_fields_and_only_resets_failed_edits(cx: &mut TestAppContext) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    cx.update(|cx| {
        gpui::init(cx);
        Session::start(runtime.handle().clone(), cx);
    });
    let (page, cx) = cx.add_window_view(SettingsPage::new);
    cx.update(|window, cx| {
        page.update(cx, |page, cx| {
            assert!(page.ini_original.is_none());
            page.section = SettingsSection::Workbench;
            set_input_if_changed(&page.aes_key_input, "  pending  ", window, cx);
            set_input_if_changed(&page.mapping_input, r"  C:\Data\local.usmap  ", window, cx);
            let patch = page.flush(window, cx).unwrap();
            assert_eq!(patch.workbench_aes_key.as_deref(), Some("pending"));
            assert_eq!(
                patch.workbench_mapping.as_deref(),
                Some("C:/Data/local.usmap")
            );
            let mut next = Session::config(cx).clone();
            next.fps_counter_enabled = !next.fps_counter_enabled;
            page.sync_from_config(&next, None, window, cx);
            assert_eq!(page.aes_key_input.read(cx).value().as_ref(), "  pending  ");
            let failed = PathField::Mapping.patch("C:/Data/local.usmap".into());
            page.sync_from_config(&next, Some(&failed), window, cx);
            assert_eq!(
                page.mapping_input.read(cx).value().as_ref(),
                next.workbench_mapping
            );
            assert_eq!(page.aes_key_input.read(cx).value().as_ref(), "  pending  ");
            next.workbench_aes_key = "pending".into();
            page.sync_from_config(&next, None, window, cx);
            assert_eq!(page.aes_key_input.read(cx).value().as_ref(), "pending");
            assert!(page.ini_original.is_none());
        });
    });
}

#[test]
fn ini_highlights_follow_utf8_offsets_and_leave_whitespace_unstyled() {
    use modstudio_ui_kit::editor::Syntax;
    let text = "  ; 说明\r\n[偏好]\n\n  名称=值=二  \nempty=\n[]\n=bad\n# 尾注";
    let actual: Vec<_> = ini_highlights(text)
        .into_iter()
        .map(|(range, kind)| (&text[range], kind))
        .collect();
    assert_eq!(
        actual,
        [
            ("; 说明", Syntax::Comment),
            ("[偏好]", Syntax::Keyword),
            ("名称", Syntax::Property),
            ("值=二", Syntax::String),
            ("empty", Syntax::Property),
            ("[]", Syntax::Invalid),
            ("=bad", Syntax::Invalid),
            ("# 尾注", Syntax::Comment),
        ]
    );
}
