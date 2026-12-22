use std::time::Duration;

use gpui::{ScrollDelta, ScrollEvent, point, size};
use modstudio_community::GameBananaChangeItem;
use modstudio_community::rich_html::RichInline;

use super::*;
use crate::app::Session;
use crate::app::modals::ActiveModal;

impl ModStudioApp {
    pub(in crate::app) fn selected_community_file(&mut self) -> Option<usize> {

        let Some((_, FileChoices::Ready { selected, .. })) = self.version_selection_mut() else {

            panic!("社区文件列表尚未加载");
        };

        *selected
    }
}

#[test]

fn release_notes_keep_bilingual_text_categories_and_inline_formatting() {

    let change = concat!(
        "修复某些角色不生效的问题，请删除旧版再安装 / ",
        "Fixed an issue where some characters were not taking effect; please delete the old version before installing",
    );

    let entries = release_notes(
        vec![GameBananaUpdate {
            name: "1.1".into(),
            version: " 1.1 ".into(),
            description: "<p>New <strong>UI</strong> &amp; fixes.<br>Use <code>mod_P.pak</code></p>".into(),
            changes: vec![
                GameBananaChangeItem {
                    category: "Bugfix".into(),
                    text:     change.into(),
                },
                GameBananaChangeItem {
                    category: "Addition".into(),
                    text:     "<p>New file!</p>".into(),
                },
            ],
            ..Default::default()
        }],
        None,
    );

    let entry = &entries[0];

    assert_eq!(entry.title, "1.1");

    assert_eq!(entry.categories, ["Bugfix", "Addition"]);

    let [
        RichBlock::Paragraph(description),
        RichBlock::UpdateChange { index: 0, body },
        RichBlock::UpdateChange { index: 1, .. },
    ] = entry.blocks.as_slice()
    else {

        panic!("{:?}", entry.blocks);
    };

    assert!(matches!(
        description.as_slice(),
        [RichInline::Text(first, _), RichInline::Text(bold, style), RichInline::Text(rest, _),
         RichInline::LineBreak, RichInline::Text(_, _), RichInline::Code(code)]
            if first == "New " && bold == "UI" && style.bold && rest == " & fixes." && code == "mod_P.pak"
    ));

    assert_eq!(
        body,
        &[RichBlock::Paragraph(vec![RichInline::Text(
            change.into(),
            Default::default()
        )])]
    );
}

#[test]

fn update_confirmation_filters_notes_by_file_version() {

    let updates = vec![
        GameBananaUpdate {
            version: "v2".into(),
            name: "New UI".into(),
            ..Default::default()
        },
        GameBananaUpdate {
            version: "v1".into(),
            ..Default::default()
        },
    ];

    assert!(release_notes(updates.clone(), Some("")).is_empty());

    assert!(release_notes(updates.clone(), Some("v3")).is_empty());

    let entries = release_notes(updates, Some("V2"));

    assert_eq!(entries.len(), 1);

    assert_eq!(entries[0].title, "v2  ·  New UI");
}

#[gpui::test]

fn release_history_fits_content_and_keeps_the_close_button_visible(cx: &mut gpui::TestAppContext) {

    let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();

    cx.update(|cx| {

        gpui::init(cx);

        Session::start(runtime.handle().clone(), cx);
    });

    let (view, cx) = cx.add_window_view(|window, cx| {

        let mut app = ModStudioApp::new(window, cx, Default::default());

        let updates = (1..=5)
            .map(|i| GameBananaUpdate {
                version: i.to_string(),
                changes: vec![GameBananaChangeItem {
                    category: "Bugfix".into(),
                    text:     "修复显示问题。 / Fixed a display issue.".into(),
                }],
                ..Default::default()
            })
            .collect();

        let dialog = VersionDialog::Notes {
            ticket: Uuid::new_v4(),
            plan:   None,
            notes:  DetailRequest::Ready(Rc::new(release_notes(updates, None))),
        };

        app.modal
            .open(ActiveModal::Versions(Box::new(dialog)), cx.background_executor().now());

        app
    });

    cx.simulate_resize(size(px(1280.), px(1024.)));

    cx.update(|window, cx| {

        cx.background_executor().advance_clock(Duration::from_secs(1));

        window.simulate_next_frame(cx);
    });

    cx.run_until_parked();

    let compact = cx.debug_bounds("version-history").unwrap();

    assert!(compact.size.width < px(500.));

    assert!(compact.top() > px(20.));

    cx.update(|_, cx| {

        view.update(cx, |app, cx| {

            let Some(ActiveModal::Versions(dialog)) = app.modal.active_mut() else {

                panic!();
            };

            let VersionDialog::Notes {
                notes: DetailRequest::Ready(entries),
                ..
            } = dialog.as_mut()
            else {

                panic!();
            };

            Rc::make_mut(entries)[0].blocks = parse_safe_html(&"修复显示问题。 / Fixed a display issue. ".repeat(6));

            cx.notify();
        });
    });

    cx.run_until_parked();

    let wide = cx.debug_bounds("version-history").unwrap();

    let wide_first = cx.debug_bounds("version-note-0").unwrap();

    assert!(wide.size.width > px(500.) && wide.left() >= px(20.));

    assert!(cx.debug_bounds("version-note-4").unwrap().bottom() < cx.debug_bounds("version-confirm").unwrap().top());

    cx.simulate_resize(size(px(640.), px(520.)));

    cx.run_until_parked();

    let small = cx.debug_bounds("version-history").unwrap();

    assert!(small.left() >= px(20.) && small.right() <= px(620.));

    assert!(small.top() >= px(20.) && small.bottom() <= px(500.));

    let first = cx.debug_bounds("version-note-0").unwrap();

    let close = cx.debug_bounds("version-confirm").unwrap();

    assert!(first.bottom() < close.top());

    assert!(cx.debug_bounds("version-note-4").unwrap().bottom() > close.top());

    cx.simulate_event(ScrollEvent {
        position: first.center(),
        delta: ScrollDelta::Lines(point(0., -100.)),
        ..Default::default()
    });

    cx.run_until_parked();

    assert!(cx.debug_bounds("version-note-4").unwrap().bottom() < close.top());

    assert_eq!(cx.debug_bounds("version-confirm"), Some(close));

    cx.simulate_resize(size(px(1280.), px(1024.)));

    cx.run_until_parked();

    assert_eq!(cx.debug_bounds("version-history"), Some(wide));

    assert_eq!(cx.debug_bounds("version-note-0"), Some(wide_first));
}
