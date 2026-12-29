use nyui::gpui;
use nyui::gpui::TestAppContext;

use super::*;

#[gpui::test]
fn settings_flush_only_active_section_and_reset_only_failed_edits(cx: &mut TestAppContext) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    cx.update(|cx| {
        Session::start(runtime.handle().clone(), cx);
    });
    let (page, cx) = cx.add_window_view(SettingsPage::new);
    cx.update(|window, cx| {
        page.update(cx, |page, cx| {
            assert!(page.ini_editors.iter().all(|ini| ini.original.is_none()));
            let input = |field| {
                page.path_inputs
                    .iter()
                    .find(|(key, _)| *key == field)
                    .unwrap()
                    .1
                    .clone()
            };
            let mapping = input(PathField::Mapping);
            let mods = input(PathField::Mods);
            set_input_if_changed(&page.aes_key_input, "  pending  ", window, cx);
            for (field, path) in [
                (PathField::Game, r" D:\ "),
                (PathField::Launcher, r" C:\Games\Start.exe "),
                (PathField::Mods, r"E:\Mods\"),
                (PathField::Paks, r"F:/Game Data\Paks"),
                (PathField::Backups, r"G:\Backups"),
                (PathField::Mapping, r" C:\Data\local.usmap "),
                (PathField::Exports, r" F:\Exports\ "),
            ] {
                set_input_if_changed(&input(field), path, window, cx);
            }
            let patch = page.flush(window, cx).unwrap();
            assert_eq!(patch.game_directory.as_deref(), Some(r"D:\"));
            assert_eq!(patch.game_launcher.as_deref(), Some(r"C:\Games\Start.exe"));
            assert_eq!(patch.mods_directory.as_deref(), Some(r"E:\Mods"));
            assert_eq!(patch.paks_directory.as_deref(), Some(r"F:\Game Data\Paks"));
            assert_eq!(patch.backups_directory.as_deref(), Some(r"G:\Backups"));
            assert!(patch.workbench_mapping.is_none());
            assert!(patch.workbench_exports.is_none());
            assert!(patch.last_asset_export_directory.is_none());
            assert!(patch.workbench_aes_key.is_none());
            let mut next = Session::config(cx).clone();
            next.fps_counter_enabled = !next.fps_counter_enabled;
            page.sync_from_config(&next, None, window, cx);
            assert_eq!(page.aes_key_input.read(cx).value().as_ref(), "  pending  ");
            page.section = SettingsSection::Preferences;
            let patch = page.flush(window, cx).unwrap();
            assert_eq!(patch.workbench_aes_key.as_deref(), Some("pending"));
            assert_eq!(patch.workbench_mapping.as_deref(), Some(r"C:\Data\local.usmap"));
            assert_eq!(patch.workbench_exports.as_deref(), Some(r"F:\Exports"));
            assert!(patch.last_asset_export_directory.is_none());
            assert!(patch.mods_directory.is_none());
            let failed = PathField::Mapping.patch(r"C:\Data\local.usmap".into());
            page.sync_from_config(&next, Some(&failed), window, cx);
            assert_eq!(mapping.read(cx).value().as_ref(), next.workbench_mapping);
            assert_eq!(page.aes_key_input.read(cx).value().as_ref(), "  pending  ");
            assert_eq!(mods.read(cx).value().as_ref(), r"E:\Mods\");
            let patch = page.flush(window, cx).unwrap();
            assert_eq!(patch.workbench_aes_key.as_deref(), Some("pending"));
            assert!(patch.workbench_mapping.is_none() && patch.mods_directory.is_none());
            next.workbench_aes_key = "pending".into();
            page.sync_from_config(&next, None, window, cx);
            assert_eq!(page.aes_key_input.read(cx).value().as_ref(), "pending");
            assert!(page.ini_editors.iter().all(|ini| ini.original.is_none()));
        });
    });
}

#[test]
fn ini_highlights_follow_utf8_offsets_and_leave_whitespace_unstyled() {
    use nyui::components::SyntaxKind;
    let text = "  ; 说明\r\n[偏好]\n\n  名称=值=二  \nempty=\n[]\n=bad\n# 尾注";
    let actual: Vec<_> = ini_highlights(text)
        .into_iter()
        .map(|(range, kind)| (&text[range], kind))
        .collect();
    assert_eq!(
        actual,
        [
            ("; 说明", SyntaxKind::Comment),
            ("[偏好]", SyntaxKind::Keyword),
            ("名称", SyntaxKind::Property),
            ("值=二", SyntaxKind::String),
            ("empty", SyntaxKind::Property),
            ("[]", SyntaxKind::Invalid),
            ("=bad", SyntaxKind::Invalid),
            ("# 尾注", SyntaxKind::Comment),
        ]
    );
}
