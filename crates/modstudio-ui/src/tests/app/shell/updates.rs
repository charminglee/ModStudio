use std::rc::Rc;

use modstudio_community::{GameBananaFile, GameBananaMod};

use super::*;
use crate::app::updates::{UpdateAction, VersionDialog, VersionState};
use crate::features::community::DetailRequest;

fn setup(window: &TestWindow, cx: &mut VisualTestContext) -> Rc<GameBananaMod> {
    populate_library(window, cx);
    let file = |n: u64, variant: &str| GameBananaFile {
        id: n.to_string(),
        name: format!("sample_{variant}_v{n}.zip"),
        version: n.to_string(),
        uploaded_at: n,
        download_url: format!("http://127.0.0.1:1/{n}"),
        ..Default::default()
    };
    let profile = Rc::new(GameBananaMod {
        id: 42,
        name: "示例".into(),
        files: vec![file(3, "full"), file(4, "lite")],
        archived_files: vec![GameBananaFile {
            archived: true,
            ..file(1, "full")
        }],
        ..Default::default()
    });
    window.edit(cx, |app, _, c| {
        app.pages.library.update(c, |page, _| {
            page.mods.truncate(3);
            page.mods[0].gamebanana = Some(profile.archived_files[0].release(42));
            page.mods[0].source_url = Some("https://gamebanana.com/mods/42".into());
            page.mods[1].gamebanana = Some(profile.files[1].release(42));
            page.mods[1].installed = true;
            page.mods[2].source_url = Some("https://gamebanana.com/mods/42".into());
        });
        app.accept_update_profile(profile.clone(), c);
    });
    window.settle(cx);
    profile
}

fn click(window: &TestWindow, cx: &mut VisualTestContext, id: &'static str) {
    let bounds = cx.debug_bounds(id).unwrap_or_else(|| panic!("找不到控件：{id}"));
    cx.simulate_click(bounds.center(), Modifiers::default());
    window.settle(cx);
}

fn open_library_link(window: &TestWindow, cx: &mut VisualTestContext, profile: Rc<GameBananaMod>) {

    window.edit(cx, |app, w, c| {

        app.switch_page(AppPage::GameBanana, w, c);

        app.community_page(w, c).update(c, |page, _| {

            page.mods = vec![(*profile).clone()];
        });

        app.accept_update_profile(profile, c);
    });

    window.settle(cx);

    let pos = cx.debug_bounds("gb-card-42").unwrap().center();

    cx.simulate_mouse_down(pos, MouseButton::Right, Modifiers::default());

    cx.simulate_mouse_up(pos, MouseButton::Right, Modifiers::default());

    window.settle(cx);

    let id = cx.debug_bounds("gb-menu-copy-id").unwrap();

    let url = cx.debug_bounds("gb-menu-copy-link").unwrap();

    let link = cx.debug_bounds("gb-menu-link-library").unwrap();

    assert!(link.top() - url.bottom() > url.top() - id.bottom());

    click(window, cx, "gb-menu-link-library");

    assert!(cx.debug_bounds("gb-menu-link-library").is_none());

    assert!(cx.debug_bounds("link-library").is_some());

    assert!(cx.debug_bounds("link-library-item-0").is_none());

    assert!(cx.debug_bounds("link-library-empty").is_none());

    cx.update(|w, c| {

        let app = window.app.read(c);

        assert!(app.modal.text_input.focus_handle(c).is_focused(w));

        assert!(app.modal.text_input.read(c).value().is_empty());
    });
}

#[gpui::test]

fn card_link_search_resets_scroll_and_selection_and_excludes_other_providers(cx: &mut gpui::TestAppContext) {

    let (window, cx) = TestWindow::open(cx);

    cx.simulate_resize(size(px(940.), px(680.)));

    let profile = setup(&window, cx);

    populate_library(&window, cx);

    window.edit(cx, |app, w, c| {

        app.pages.library.update(c, |page, c| {

            page.mods[1].source_url = Some("https://ayakamods.com/mods/42".into());

            page.search_input.update(c, |input, c| input.set_value("组000", w, c));
        });
    });

    open_library_link(&window, cx, profile);

    let field = cx.update(|_, c| window.app.read(c).modal.text_input.clone());

    let input = format!("text-input-{}", field.entity_id()).leak();

    let collapsed = cx.debug_bounds("link-library").unwrap().size.height;

    cx.simulate_input("   ");

    window.settle(cx);

    assert!(cx.debug_bounds("link-library-item-0").is_none());

    assert!(cx.debug_bounds("link-library-empty").is_none());

    cx.simulate_keystrokes("ctrl-a");

    cx.simulate_input("角色");

    window.settle(cx);

    assert!(cx.debug_bounds("link-library").unwrap().size.height > collapsed);

    let first = cx.debug_bounds("link-library-item-0").unwrap();

    assert!(cx.debug_bounds(input).unwrap().bottom() < first.top());

    assert!(cx.debug_bounds("link-library-item-1").is_none());

    assert!(cx.debug_bounds("link-library-item-2").is_some());

    assert!(cx.debug_bounds("link-library-item-99").is_none());

    let file = cx.debug_bounds("version-file-0").unwrap();

    let confirm = cx.debug_bounds("version-confirm").unwrap();

    assert!(first.bottom() < file.top() && file.bottom() < confirm.top());

    assert!(confirm.bottom() <= px(680.));

    cx.simulate_event(ScrollEvent {
        position: first.center(),
        delta: ScrollDelta::Lines(point(0., -30.)),
        ..Default::default()
    });

    window.settle(cx);

    assert!(cx.debug_bounds("link-library-item-0").is_none());

    cx.simulate_keystrokes("ctrl-a");

    cx.simulate_input(" 组099-a ");

    window.settle(cx);

    let hit = cx.debug_bounds("link-library-item-99").unwrap();

    assert_eq!(hit.top(), cx.debug_bounds("link-library-list").unwrap().top());

    click(&window, cx, "link-library-item-99");

    click(&window, cx, "version-confirm");

    assert!(cx.debug_bounds("link-library").is_some());

    click(&window, cx, "version-file-0");

    window.edit(cx, |app, _, _| {

        let Some(ActiveModal::Versions(dialog)) = app.modal.active_mut() else {

            panic!()
        };

        assert!(dialog.can_confirm());
    });

    click(&window, cx, input);

    cx.simulate_keystrokes("ctrl-a");

    cx.simulate_input("组001");

    window.settle(cx);

    assert!(cx.debug_bounds("link-library-empty").unwrap().size.height <= hit.size.height);

    assert!(cx.debug_bounds("link-library-item-99").is_none());

    cx.simulate_keystrokes("enter");

    window.settle(cx);

    assert!(cx.debug_bounds("link-library").is_some());

    cx.simulate_keystrokes("ctrl-a backspace");

    window.settle(cx);

    assert!(cx.debug_bounds("link-library-item-0").is_none());

    assert!(cx.debug_bounds("link-library-empty").is_none());

    assert_eq!(cx.debug_bounds("link-library").unwrap().size.height, collapsed);

    window.edit(cx, |app, _, _| {

        let Some(ActiveModal::Versions(dialog)) = app.modal.active_mut() else {

            panic!()
        };

        assert!(!dialog.can_confirm());
    });

    cx.simulate_keystrokes("escape");

    window.settle(cx);

    cx.update(|_, c| {

        let app = window.app.read(c);

        assert!(!app.modal.is_open());

        let library = app.pages.library.read(c);

        assert_eq!(library.search_input.read(c).value().as_ref(), "组000");

        assert!(library.mods[99].gamebanana.is_none());

        assert!(app.pages.community.as_ref().unwrap().read(c).download_tasks.is_empty());
    });
}

#[gpui::test]

fn card_link_results_fit_up_to_five_rows_before_scrolling(cx: &mut gpui::TestAppContext) {

    use crate::features::library::LibraryEvent;

    let (window, cx) = TestWindow::open(cx);

    cx.simulate_resize(size(px(940.), px(820.)));

    let profile = setup(&window, cx);

    populate_library(&window, cx);

    open_library_link(&window, cx, profile);

    cx.simulate_input("组");

    let d = cx.update(|_, c| modstudio_ui_kit::theme::ThemeManager::current(c).dimensions);

    for (count, rows) in [(6, 5.), (5, 5.), (2, 2.), (1, 1.)] {

        window.edit(cx, |app, _, c| {

            app.pages.library.update(c, |page, c| {

                page.mods.truncate(count);

                c.emit(LibraryEvent::Scanned);
            });
        });

        window.settle(cx);

        let list = cx.debug_bounds("link-library-list").unwrap();

        assert_eq!(list.size.height, (d.control_height + d.small_gap) * rows);

        assert_eq!(cx.debug_bounds("link-library-item-0").unwrap().top(), list.top());

        cx.simulate_event(ScrollEvent {
            position: list.center(),
            delta: ScrollDelta::Lines(point(0., -5.)),
            ..Default::default()
        });

        window.settle(cx);

        if count == 6 {

            assert!(cx.debug_bounds("link-library-item-5").unwrap().bottom() <= list.bottom());
        } else {

            assert_eq!(cx.debug_bounds("link-library-item-0").unwrap().top(), list.top());
        }
    }
}

#[gpui::test]

fn card_link_requires_manual_selection_even_for_one_file_without_md5(cx: &mut gpui::TestAppContext) {

    use crate::features::library::LibraryEvent;

    let (window, cx) = TestWindow::open(cx);

    cx.simulate_resize(size(px(940.), px(540.)));

    let mut profile = setup(&window, cx);

    Rc::make_mut(&mut profile).files.truncate(1);

    Rc::make_mut(&mut profile).archived_files.clear();

    populate_library(&window, cx);

    open_library_link(&window, cx, profile);

    cx.simulate_keystrokes("enter");

    window.settle(cx);

    assert!(cx.debug_bounds("link-library").is_some());

    assert!(cx.debug_bounds("version-confirm").unwrap().bottom() < px(540.));

    cx.simulate_input("组");

    window.settle(cx);

    cx.simulate_keystrokes("up up down");

    window.settle(cx);

    assert!(cx.debug_bounds("link-library-item-99").is_some());

    window.edit(cx, |app, _, _| assert_eq!(app.selected_community_file(), None));

    let header = cx.debug_bounds("link-library-header").unwrap();

    cx.simulate_event(ScrollEvent {
        position: header.center(),
        delta: ScrollDelta::Lines(point(0., -8.)),
        ..Default::default()
    });

    window.settle(cx);

    let file = cx.debug_bounds("version-file-0").unwrap();

    assert!(file.bottom() < cx.debug_bounds("version-confirm").unwrap().top());

    click(&window, cx, "version-file-0");

    window.edit(cx, |app, _, c| {

        let Some(ActiveModal::Versions(dialog)) = app.modal.active_mut() else {

            panic!()
        };

        assert!(dialog.can_confirm());

        app.pages.library.update(c, |page, c| {

            page.mods.clear();

            c.emit(LibraryEvent::Scanned);
        });
    });

    window.settle(cx);

    assert!(cx.debug_bounds("link-library-empty").is_some());

    cx.simulate_keystrokes("enter");

    window.settle(cx);

    assert!(cx.debug_bounds("link-library").is_some());

    click(&window, cx, "modal-cancel");

    assert!(cx.debug_bounds("link-library").is_none());
}

#[gpui::test]

fn card_link_matches_each_local_archive_and_clears_stale_choices(cx: &mut gpui::TestAppContext) {

    let (window, cx) = TestWindow::open(cx);

    cx.simulate_resize(size(px(940.), px(680.)));

    let mut profile = setup(&window, cx);

    let info = Rc::make_mut(&mut profile);

    info.files[1].md5 = Some("b".repeat(32));

    info.archived_files[0].md5 = Some("a".repeat(32));

    window.edit(cx, |app, _, c| {

        app.pages.library.update(c, |page, _| {

            page.mods[0].archive_md5 = Some("b".repeat(32));

            page.mods[1].archive_md5 = Some("c".repeat(32));

            page.mods[2].archive_md5 = Some("A".repeat(32));
        });
    });

    open_library_link(&window, cx, profile);

    let selected = |cx: &mut VisualTestContext, expected| {

        window.edit(cx, |app, _, _| assert_eq!(app.selected_community_file(), expected));
    };

    cx.simulate_keystrokes("down");

    window.settle(cx);

    selected(cx, None);

    cx.simulate_input("角色-");

    window.settle(cx);

    cx.simulate_keystrokes("down");

    window.settle(cx);

    selected(cx, Some(1));

    cx.simulate_keystrokes("down");

    window.settle(cx);

    selected(cx, None);

    let top = cx.debug_bounds("version-file-0").unwrap().top();

    click(&window, cx, "link-library-item-2");

    selected(cx, Some(2));

    let archived = cx.debug_bounds("version-file-2").unwrap();

    assert!(archived.top() >= top && archived.bottom() <= top + px(145.));

    click(&window, cx, "version-file-1");

    selected(cx, Some(1));

    click(&window, cx, "link-library-item-2");

    selected(cx, Some(1));

    click(&window, cx, "link-library-item-1");

    selected(cx, None);

    let field = cx.update(|_, c| window.app.read(c).modal.text_input.clone());

    let input = format!("text-input-{}", field.entity_id()).leak();

    click(&window, cx, input);

    cx.simulate_input("组00");

    window.settle(cx);

    click(&window, cx, "version-file-0");

    click(&window, cx, "link-library-item-1");

    selected(cx, Some(0));

    click(&window, cx, input);

    cx.simulate_keystrokes("ctrl-a backspace down");

    window.settle(cx);

    selected(cx, None);

    click(&window, cx, "modal-cancel");
}

#[gpui::test]

fn card_link_saves_only_the_chosen_library_item_and_archived_file(cx: &mut gpui::TestAppContext) {

    use std::fs;
    use std::path::PathBuf;

    use modstudio_core::config::{AppConfigData, AppConfigPatch, GameRules, update_config};
    use modstudio_mods::manifest::load_manifest;
    use modstudio_mods::scanner::scan_for_display;

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap()
        .join(".tmp")
        .join(format!("link-library-{}", uuid::Uuid::new_v4()));

    let backups = root.join("备份");

    let mods = root.join("Mods");

    let games = GameRules::discover(&root).unwrap();

    let config = AppConfigData::load(&root.join("config.ini"), &games).unwrap();

    let config = update_config(
        &config,
        AppConfigPatch {
            backups_directory: Some(backups.display().to_string()),
            mods_directory: Some(mods.display().to_string()),
            ..Default::default()
        },
    )
    .unwrap();

    for name in ["角色-A", "角色-B"] {

        fs::create_dir_all(backups.join(name)).unwrap();

        fs::write(backups.join(name).join("test.pak"), name).unwrap();
    }

    let (window, cx) = TestWindow::open(cx);

    cx.simulate_resize(size(px(960.), px(680.)));

    cx.update(|_, cx| cx.background_executor().allow_parking());

    let profile = setup(&window, cx);

    window.edit(cx, |app, _, c| {

        c.global_mut::<Session>().config = config;

        app.pages.library.update(c, |page, _| {

            page.mods = scan_for_display(&backups, &mods).unwrap().items;

            page.mark_filter_changed();
        });
    });

    open_library_link(&window, cx, profile);

    cx.simulate_input("角色-B");

    window.settle(cx);

    click(&window, cx, "link-library-item-1");

    let file = cx.debug_bounds("version-file-0").unwrap();

    cx.simulate_event(ScrollEvent {
        position: file.center(),
        delta: ScrollDelta::Lines(point(0., -8.)),
        ..Default::default()
    });

    window.settle(cx);

    click(&window, cx, "version-file-2");

    assert!(load_manifest(&backups).unwrap().mods.is_empty());

    click(&window, cx, "version-confirm");

    let deadline = std::time::Instant::now() + Duration::from_secs(10);

    loop {

        cx.run_until_parked();

        if cx.update(|_, c| {

            let app = window.app.read(c);

            if let Some(toast) = &app.toast {

                assert!(toast.success, "{}", toast.message);
            }

            app.pages.library.read(c).mods[1].gamebanana.is_some()
        }) {

            break;
        }

        assert!(std::time::Instant::now() < deadline, "等待关联保存超时");

        std::thread::sleep(Duration::from_millis(2));
    }

    let manifest = load_manifest(&backups).unwrap();

    assert_eq!(manifest.mods.len(), 1);

    let entry = &manifest.mods["角色-B"];

    assert_eq!(entry.source_url.as_deref(), Some("https://gamebanana.com/mods/42"));

    let release = entry.gamebanana.as_ref().unwrap();

    assert_eq!(release.mod_id, 42);

    assert_eq!(release.file_id, "1");

    assert_eq!(release.file_name, "sample_full_v1.zip");

    assert_eq!(fs::read_to_string(backups.join("角色-B/test.pak")).unwrap(), "角色-B");

    assert!(!mods.join("角色-B").exists());

    cx.update(|_, c| {

        let app = window.app.read(c);

        assert!(!app.modal.is_open());

        assert!(app.pages.library.read(c).versions["角色-B"].available());

        assert!(app.pages.community.as_ref().unwrap().read(c).download_tasks.is_empty());
    });

    fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn library_batch_only_includes_unambiguous_updates_and_opens_shared_drawer(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    cx.simulate_resize(size(px(940.), px(680.)));
    setup(&window, cx);
    window.edit(cx, |app, _, c| {
        let page = app.pages.library.read(c);
        assert!(page.versions["角色-组000-A"].available());
        assert_eq!(page.versions["角色-组001-A"], VersionState::Current);
        assert_eq!(page.versions["角色-组002-A"], VersionState::Unknown);
    });
    let check = cx.debug_bounds("mod-check-updates").unwrap();
    let all = cx.debug_bounds("mod-update-all").unwrap();
    let install = cx.debug_bounds("mod-install-all").unwrap();
    assert!(check.right() <= all.left() && all.right() <= install.left());
    assert_eq!(check.top(), install.top());
    assert_eq!(all.bottom(), install.bottom());
    assert!(cx.debug_bounds("mod-rescan").unwrap().right() <= px(940.));
    for (update_id, act_id) in [
        ("mod-update-角色-组000-A", "mod-act-角色-组000-A"),
        ("mod-update-角色-组002-A", "mod-act-角色-组002-A"),
    ] {
        let update = cx.debug_bounds(update_id).unwrap();
        let act = cx.debug_bounds(act_id).unwrap();
        assert_eq!(update.size, act.size, "{update_id}");
    }
    click(&window, cx, "mod-update-all");
    assert!(cx.debug_bounds("version-batch").is_some());
    window.edit(cx, |app, _, _| {
        let Some(ActiveModal::Versions(dialog)) = app.modal.active_mut() else {
            panic!()
        };
        let VersionDialog::Batch(plans) = dialog.as_ref() else {
            panic!()
        };
        assert_eq!(plans.len(), 1);
        assert_eq!(plans[0].0.name, "角色-组000-A");
        assert_eq!(plans[0].1.gamebanana_mark, Some((42, "3".into())));
    });
    click(&window, cx, "version-confirm");
    assert!(cx.debug_bounds("drawer-close").is_some());
    window.edit(cx, |app, _, c| {
        assert!(app.top_overlay == Some(Overlay::Downloads));
        assert_eq!(app.pages.community.as_ref().unwrap().read(c).download_tasks.len(), 1);
    });
    click(&window, cx, "drawer-close");
    assert!(cx.debug_bounds("drawer-close").is_none());
}

#[gpui::test]
fn context_menu_skips_empty_update_group_for_other_sources(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    populate_library(&window, cx);
    window.edit(cx, |app, _, c| {
        app.pages.library.update(c, |page, c| {
            page.mods[0].source_url = Some("https://ayakamods.com/mods/42".into());
            page.open_context_menu("角色-组000-A".into(), 300., 235., c.background_executor().now());
        });
    });
    window.settle(cx);
    assert!(cx.debug_bounds("ctx-link").is_none());
    assert!(cx.debug_bounds("ctx-check-updates").is_none());
    let install = cx.debug_bounds("ctx-install").unwrap();
    let gap = install.top() - cx.debug_bounds("ctx-rename").unwrap().bottom();
    assert_eq!(gap, cx.debug_bounds("ctx-repack").unwrap().top() - install.bottom());
}

#[gpui::test]
fn context_menu_fits_content_until_window_height_runs_out(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    cx.simulate_resize(size(px(1280.), px(1000.)));
    setup(&window, cx);
    window.edit(cx, |app, _, c| {
        app.pages.library.update(c, |page, c| {
            page.open_context_menu("角色-组000-A".into(), 300., 950., c.background_executor().now())
        });
    });
    window.settle(cx);
    let full = cx.debug_bounds("mod-context-scroll").unwrap();
    assert!(full.size.height > px(490.));
    assert!(full.bottom() < px(1000.));
    assert_eq!(full.top(), cx.debug_bounds("ctx-detail").unwrap().top());
    assert_eq!(full.bottom(), cx.debug_bounds("ctx-delete").unwrap().bottom());

    cx.simulate_resize(size(px(1280.), px(540.)));
    window.settle(cx);
    let limited = cx.debug_bounds("mod-context-scroll").unwrap();
    assert!(limited.top() > px(0.) && limited.bottom() < px(540.));
    assert!(limited.size.height > px(490.));
    assert!(limited.bottom() < cx.debug_bounds("ctx-delete").unwrap().bottom());
}

#[gpui::test]
fn context_menu_switches_to_archived_file_with_one_confirmation(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    cx.simulate_resize(size(px(940.), px(680.)));
    let mut profile = setup(&window, cx);
    Rc::make_mut(&mut profile).name = "社区模组名称较长时仍能选择归档文件".repeat(3);
    window.edit(cx, |app, _, c| {
        app.accept_update_profile(profile, c);
        app.pages.library.update(c, |page, c| {
            page.open_context_menu("角色-组000-A".into(), 300., 235., c.background_executor().now())
        });
    });
    window.settle(cx);
    let actions = [
        "ctx-check-updates",
        "ctx-update",
        "ctx-switch",
        "ctx-changes",
        "ctx-ignore",
        "ctx-link",
    ]
    .map(|id| cx.debug_bounds(id).unwrap_or_else(|| panic!("找不到菜单项：{id}")));
    let rename = cx.debug_bounds("ctx-rename").unwrap();
    let install = cx.debug_bounds("ctx-install").unwrap();
    assert!(rename.bottom() < actions[0].top());
    for pair in actions.windows(2) {
        assert_eq!(pair[0].bottom(), pair[1].top());
    }
    assert!(actions.last().unwrap().bottom() < install.top());
    click(&window, cx, "ctx-switch");
    let panel = cx.debug_bounds("version-select").unwrap();
    let header = cx.debug_bounds("version-select-header").unwrap();
    let subtitle = cx.debug_bounds("version-select-subtitle").unwrap();
    let first = cx.debug_bounds("version-file-0").unwrap();
    let last = cx.debug_bounds("version-file-2").unwrap();
    let confirm = cx.debug_bounds("version-confirm").unwrap();
    assert!(header.top() < subtitle.top() && subtitle.bottom() < header.bottom());
    assert!(header.bottom() < first.top());
    assert_eq!(subtitle.left(), first.left());
    assert!(subtitle.right() <= panel.right());
    assert!(last.bottom() < confirm.top() && confirm.bottom() < panel.bottom());
    click(&window, cx, "version-confirm");
    assert!(cx.debug_bounds("version-select").is_some());
    click(&window, cx, "version-file-2");
    assert!(cx.debug_bounds("drawer-close").is_none());
    click(&window, cx, "version-confirm");
    assert!(cx.debug_bounds("version-update").is_none());
    assert!(cx.debug_bounds("version-select").is_none());
    cx.update(|_, c| {
        let app = window.app.read(c);
        assert!(!app.modal.is_open());
        assert!(app.top_overlay == Some(Overlay::Downloads));
        let tasks = &app.pages.community.as_ref().unwrap().read(c).download_tasks;
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].mod_name, "角色-组000-A");
        assert_eq!(tasks[0].file_name, "sample_full_v1.zip");
    });
}

#[gpui::test]
fn installed_version_switch_blocks_running_game_and_allows_cancel(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    setup(&window, cx);
    window.edit(cx, |app, w, c| {
        app.handle_update_action(&UpdateAction::Switch("角色-组001-A".into()), w, c);
    });
    window.settle(cx);
    click(&window, cx, "version-file-0");
    window.edit(cx, |app, _, _| app.game_running = true);
    click(&window, cx, "version-confirm");
    assert!(cx.debug_bounds("version-select").is_some());
    assert!(cx.debug_bounds("version-update").is_none());
    click(&window, cx, "modal-cancel");
    cx.update(|_, c| {
        let app = window.app.read(c);
        assert!(!app.modal.is_open());
        assert!(app.pages.community.is_none());
    });
}

#[gpui::test]

fn association_by_id_and_search_preselects_archive_but_version_switch_stays_manual(cx: &mut gpui::TestAppContext) {

    let (window, cx) = TestWindow::open(cx);

    let mut profile = setup(&window, cx);

    Rc::make_mut(&mut profile).archived_files[0].md5 = Some("a".repeat(32));

    window.edit(cx, |app, w, c| {

        app.pages.library.update(c, |page, _| {

            page.mods[2].archive_md5 = Some("A".repeat(32));
        });

        app.accept_update_profile(profile, c);

        app.handle_update_action(&UpdateAction::Manage("角色-组002-A".into()), w, c);

        assert_eq!(app.selected_community_file(), Some(2));
    });

    window.settle(cx);

    cx.simulate_keystrokes("ctrl-a");

    cx.simulate_input("示例");

    window.settle(cx);

    window.edit(cx, |app, _, _| {

        let ticket = app.pending_mod_search("示例", 1);

        app.answer_mod_search(ticket, &[42], None);
    });

    click(&window, cx, "version-search-hit-42");

    window.edit(cx, |app, _, _| assert_eq!(app.selected_community_file(), Some(2)));

    click(&window, cx, "version-file-0");

    window.edit(cx, |app, _, _| assert_eq!(app.selected_community_file(), Some(0)));

    click(&window, cx, "modal-cancel");

    window.edit(cx, |app, w, c| {

        assert!(app.pages.library.read(c).mods[2].gamebanana.is_none());

        app.handle_update_action(&UpdateAction::Switch("角色-组002-A".into()), w, c);

        assert_eq!(app.selected_community_file(), None);
    });
}

#[gpui::test]
fn community_link_clears_file_selection_when_id_changes(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    setup(&window, cx);
    window.edit(cx, |app, w, c| {
        assert!(app.pages.community.is_none());
        app.handle_update_action(&UpdateAction::Manage("角色-组002-A".into()), w, c);
    });
    window.settle(cx);
    assert!(cx.debug_bounds("version-link").is_some());
    let cancel = cx.debug_bounds("modal-cancel").unwrap();
    let unlink = cx.debug_bounds("version-unlink").unwrap();
    let confirm = cx.debug_bounds("version-confirm").unwrap();
    assert!(cancel.right() < unlink.left() && unlink.right() < confirm.left());
    assert!(cx.debug_bounds("version-select").is_none());
    let field = cx.update(|_, c| window.app.read(c).modal.text_input.clone());
    assert_eq!(cx.update(|_, c| field.read(c).value()).as_ref(), "42");
    let id = format!("text-input-{}", field.entity_id()).leak();
    let input = cx.debug_bounds(id).unwrap();
    assert!(input.bottom() < cx.debug_bounds("version-file-0").unwrap().top());
    click(&window, cx, "version-file-2");
    window.edit(cx, |app, _, _| {
        let Some(ActiveModal::Versions(dialog)) = app.modal.active_mut() else { panic!() };
        assert!(dialog.can_confirm());
    });
    cx.simulate_click(input.center(), Modifiers::default());
    cx.simulate_keystrokes("ctrl-a backspace");
    window.settle(cx);
    assert!(cx.debug_bounds("version-file-0").is_none());
    assert!(cx.debug_bounds("version-unlink").is_some());
    cx.simulate_input("42");
    window.settle(cx);
    assert!(cx.debug_bounds("version-file-0").is_some());
    window.edit(cx, |app, _, _| {
        let Some(ActiveModal::Versions(dialog)) = app.modal.active_mut() else { panic!() };
        assert!(!dialog.can_confirm());
    });
    click(&window, cx, "modal-cancel");
}

#[gpui::test]
fn community_link_distinguishes_names_from_ids_and_restores_name_input(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    setup(&window, cx);
    window.edit(cx, |app, w, c| {
        app.pages.library.update(c, |page, _| page.mods[2].source_url = None);
        app.accept_update_profile(Rc::new(GameBananaMod { id: 41, ..Default::default() }), c);
        app.handle_update_action(&UpdateAction::Manage("角色-组002-A".into()), w, c);
    });
    window.settle(cx);
    assert!(cx.debug_bounds("version-link").is_some());
    assert!(cx.debug_bounds("version-unlink").is_none());
    let value = |cx: &mut VisualTestContext| cx.update(|_, c| window.app.read(c).modal.text_input.read(c).value());

    cx.simulate_input("  2B 示例  ");

    window.settle(cx);

    assert_eq!(value(cx).as_ref(), "  2B 示例  ");

    assert!(cx.debug_bounds("version-search-loading").is_some());

    window.edit(cx, |app, _, _| {

        let ticket = app.pending_mod_search("2B 示例", 1);

        app.answer_mod_search(ticket, &[], None);
    });

    assert!(cx.debug_bounds("version-search-empty").is_some());

    cx.simulate_keystrokes("ctrl-a");

    cx.simulate_input("   ");

    window.settle(cx);

    assert!(cx.debug_bounds("version-search-empty").is_none());

    assert!(cx.debug_bounds("version-search-loading").is_none());

    cx.simulate_keystrokes("ctrl-a");
    cx.simulate_input("0");
    window.settle(cx);
    cx.simulate_keystrokes("enter");
    assert!(cx.debug_bounds("version-link").is_some());
    assert!(cx.debug_bounds("version-file-0").is_none());
    cx.simulate_keystrokes("ctrl-a");
    cx.simulate_input("41");
    window.settle(cx);
    assert!(cx.debug_bounds("version-retry").is_some());
    assert!(cx.debug_bounds("version-file-0").is_none());
    cx.simulate_keystrokes("ctrl-a");
    cx.simulate_input("42");
    window.settle(cx);
    assert_eq!(value(cx).as_ref(), "42");
    assert!(cx.debug_bounds("version-retry").is_none());
    assert!(cx.debug_bounds("version-file-2").is_some());
    click(&window, cx, "modal-cancel");
    window.edit(cx, |app, w, c| {
        assert!(app.pages.library.read(c).mods[2].source_url.is_none());
        app.open_modal_with_text(ActiveModal::RenameMod { mod_name: "示例".into() }, "示例", w, c);
    });
    window.settle(cx);
    cx.simulate_keystrokes("ctrl-a");
    cx.simulate_input("测试名称");
    assert_eq!(value(cx).as_ref(), "测试名称");
}

#[gpui::test]

fn community_name_search_pages_retries_and_requires_a_fresh_file_choice(cx: &mut gpui::TestAppContext) {

    let (window, cx) = TestWindow::open(cx);

    cx.simulate_resize(size(px(940.), px(680.)));

    setup(&window, cx);

    window.edit(cx, |app, w, c| {

        app.handle_update_action(&UpdateAction::Manage("角色-组002-A".into()), w, c);
    });

    window.settle(cx);

    click(&window, cx, "version-file-0");

    let input = cx.update(|_, c| window.app.read(c).modal.text_input.clone());

    let input_id = format!("text-input-{}", input.entity_id()).leak();

    click(&window, cx, input_id);

    cx.simulate_keystrokes("ctrl-a");

    cx.simulate_input("示");

    window.settle(cx);

    assert!(cx.debug_bounds("version-file-0").is_none());

    let mut old = uuid::Uuid::nil();

    window.edit(cx, |app, _, _| old = app.pending_mod_search("示", 1));

    cx.simulate_input("例");

    window.settle(cx);

    window.edit(cx, |app, _, _| {

        app.assert_search_expired(old);

        let ticket = app.pending_mod_search("示例", 1);

        app.answer_mod_search(ticket, &(26..=40).collect::<Vec<_>>(), Some(2));
    });

    let next = cx.debug_bounds("version-search-next").unwrap();

    let first = cx.debug_bounds("version-search-hit-26").unwrap();

    assert!(first.bottom() < next.top() && next.bottom() < cx.debug_bounds("version-confirm").unwrap().top());

    assert!(cx.debug_bounds("version-search-hit-40").unwrap().top() > next.top());

    cx.simulate_event(ScrollEvent {
        position: first.center(),
        delta: ScrollDelta::Lines(point(0., -100.)),
        ..Default::default()
    });

    window.settle(cx);

    assert_eq!(cx.debug_bounds("version-search-next"), Some(next));

    assert!(cx.debug_bounds("version-search-hit-40").unwrap().bottom() < next.top());

    click(&window, cx, "version-search-next");

    window.edit(cx, |app, _, _| {

        old = app.pending_mod_search("示例", 2);

        app.reject_mod_search(old);
    });

    click(&window, cx, "version-search-retry");

    window.edit(cx, |app, _, _| {

        app.assert_search_expired(old);

        let ticket = app.pending_mod_search("示例", 2);

        app.answer_mod_search(ticket, &[41, 42], None);
    });

    assert!(cx.debug_bounds("version-search-next").is_none());

    let first = cx.debug_bounds("version-search-hit-41").unwrap();

    let second = cx.debug_bounds("version-search-hit-42").unwrap();

    let back = cx.debug_bounds("version-search-prev").unwrap();

    assert!(cx.debug_bounds(input_id).unwrap().bottom() < first.top());

    assert!(first.bottom() < second.top() && second.bottom() < back.top());

    assert!(back.bottom() < cx.debug_bounds("version-confirm").unwrap().top());

    click(&window, cx, "version-search-hit-42");

    assert!(cx.debug_bounds("version-search-back").is_none());

    assert_eq!(cx.update(|_, c| input.read(c).value()).as_ref(), "示例");

    assert!(cx.debug_bounds("version-file-2").is_some());

    assert!(cx.debug_bounds("version-search-hit-41").is_none());

    click(&window, cx, "version-file-2");

    window.edit(cx, |app, w, c| {

        let Some(ActiveModal::Versions(dialog)) = app.modal.active_mut() else {

            panic!()
        };

        assert!(dialog.can_confirm());

        input.update(c, |state, c| state.set_value("其他", w, c));
    });

    click(&window, cx, "version-confirm");

    assert!(cx.debug_bounds("version-link").is_some());

    click(&window, cx, input_id);

    cx.simulate_keystrokes("ctrl-a");

    cx.simulate_input("示例");

    window.settle(cx);

    window.edit(cx, |app, _, _| {

        let ticket = app.pending_mod_search("示例", 1);

        app.answer_mod_search(ticket, &[42], None);
    });

    assert!(cx.debug_bounds("version-file-2").is_none());

    click(&window, cx, "version-search-hit-42");

    window.edit(cx, |app, _, _| {

        let Some(ActiveModal::Versions(dialog)) = app.modal.active_mut() else {

            panic!()
        };

        assert!(!dialog.can_confirm());
    });

    click(&window, cx, "version-file-0");

    click(&window, cx, input_id);

    cx.simulate_keystrokes("ctrl-a");

    cx.simulate_input("示例新");

    window.settle(cx);

    assert!(cx.debug_bounds("version-file-0").is_none());

    window.edit(cx, |app, _, _| old = app.pending_mod_search("示例新", 1));

    click(&window, cx, "modal-cancel");

    window.edit(cx, |app, _, _| {

        app.assert_search_expired(old);

        assert!(app.pages.community.is_none());
    });
}

#[gpui::test]
fn community_files_toggle_local_and_archived_groups_independently(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    cx.simulate_resize(size(px(1050.), px(1000.)));
    let profile = setup(&window, cx);
    window.edit(cx, |app, w, c| {
        app.switch_page(AppPage::GameBanana, w, c);
        app.community_page(w, c).update(c, |page, _| {
            page.mods.push((*profile).clone());
            page.detail_dialog_presence.snap_present((*profile).clone());
            page.detail_profile = DetailRequest::Ready(profile);
            page.detail_updates = DetailRequest::Ready(Vec::new().into());
        });
    });
    window.settle(cx);
    let files = cx.debug_bounds("gb-files-content").unwrap();
    let local = cx.debug_bounds("gb-collapse-local-versions").unwrap();
    let archived = cx.debug_bounds("gb-collapse-archived-files").unwrap();
    assert!(files.top() <= local.top() && archived.bottom() <= files.bottom());
    assert_eq!(local.left(), archived.left());
    assert_eq!(local.size, archived.size);
    assert!(cx.debug_bounds("gb-local-info-0").is_some());
    assert!(cx.debug_bounds("gb-local-switch-1").is_some());
    assert!(cx.debug_bounds("gb-dl-archived-1").is_none());
    click(&window, cx, "gb-collapse-local-versions");
    assert!(cx.debug_bounds("gb-local-info-0").is_none());
    assert!(cx.debug_bounds("gb-local-switch-1").is_none());
    assert!(cx.debug_bounds("gb-dl-active-3").is_some());
    assert!(cx.debug_bounds("gb-dl-archived-1").is_none());
    click(&window, cx, "gb-collapse-local-versions");
    let info = cx.debug_bounds("gb-local-info-0").unwrap();
    let first = cx.debug_bounds("gb-local-update-0").unwrap();
    let second = cx.debug_bounds("gb-local-switch-1").unwrap();
    let third = cx.debug_bounds("gb-local-link-2").unwrap();
    let source = cx.debug_bounds("gb-detail-source-btn").unwrap();
    for button in [first, second, third, cx.debug_bounds("gb-local-ignore-0").unwrap()] {
        assert_eq!(button.size.height, source.size.height);
    }
    assert!(local.bottom() < info.top() && info.right() < first.left());
    assert_eq!(info.top(), first.top());
    assert!(first.bottom() < second.top() && second.bottom() < third.top());

    assert!(cx.debug_bounds("gb-local-update-1").is_none());

    assert!(third.bottom() < cx.debug_bounds("gb-dl-active-3").unwrap().top());
    click(&window, cx, "gb-local-update-0");
    let header = cx.debug_bounds("version-update-header").unwrap();
    let subtitle = cx.debug_bounds("version-update-subtitle").unwrap();
    assert!(header.top() < subtitle.top() && subtitle.bottom() < header.bottom());
    click(&window, cx, "modal-cancel");
    click(&window, cx, "gb-local-switch-1");
    click(&window, cx, "version-file-0");
    click(&window, cx, "version-confirm");
    assert!(cx.debug_bounds("version-update").is_none());
    assert!(cx.debug_bounds("drawer-close").is_some());
    cx.update(|_, c| {
        let tasks = &window.app.read(c).pages.community.as_ref().unwrap().read(c).download_tasks;
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].mod_name, "角色-组001-A");
        assert_eq!(tasks[0].file_name, "sample_full_v3.zip");
    });
    click(&window, cx, "drawer-close");
    window.edit(cx, |app, w, c| {
        app.community_page(w, c).read(c).detail_scroll.set_offset(point(px(0.), px(-5000.)));
    });
    window.settle(cx);
    click(&window, cx, "gb-collapse-archived-files");
    assert!(cx.debug_bounds("gb-dl-archived-1").is_some());
    assert!(cx.debug_bounds("gb-local-switch-0").is_some());
    click(&window, cx, "gb-collapse-archived-files");
    assert!(cx.debug_bounds("gb-dl-archived-1").is_none());
    assert!(cx.debug_bounds("gb-local-switch-0").is_some());
}

#[gpui::test]

fn community_update_requires_a_choice_for_an_unmatched_new_file(cx: &mut gpui::TestAppContext) {

    let (window, cx) = TestWindow::open(cx);

    cx.simulate_resize(size(px(640.), px(880.)));

    let profile = setup(&window, cx);

    window.edit(cx, |app, w, c| {

        app.pages.library.update(c, |page, _| {

            page.mods.truncate(1);

            page.mods[0].gamebanana = Some(profile.files[0].release(profile.id));
        });

        app.sync_update_states(c);

        app.switch_page(AppPage::GameBanana, w, c);

        app.community_page(w, c).update(c, |page, _| {

            page.detail_dialog_presence.snap_present((*profile).clone());

            page.detail_profile = DetailRequest::Ready(profile);

            page.detail_updates = DetailRequest::Ready(Vec::new().into());
        });
    });

    window.settle(cx);

    click(&window, cx, "gb-local-update-0");

    assert!(cx.debug_bounds("version-select").is_some());

    assert!(cx.debug_bounds("version-update").is_none());

    cx.update(|_, c| {

        let page = window.app.read(c).pages.community.as_ref().unwrap().read(c);

        assert!(page.download_tasks.is_empty());
    });
}

#[gpui::test]
fn community_files_keep_local_actions_in_narrow_view_when_downloads_are_gone(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    cx.simulate_resize(size(px(640.), px(880.)));
    let mut profile = setup(&window, cx);
    let detail = Rc::make_mut(&mut profile);
    detail.files.clear();
    detail.archived_files.clear();
    window.edit(cx, |app, w, c| {
        app.switch_page(AppPage::GameBanana, w, c);
        app.community_page(w, c).update(c, |page, _| {
            page.detail_dialog_presence.snap_present((*profile).clone());
            page.detail_profile = DetailRequest::Ready(profile);
            page.detail_updates = DetailRequest::Ready(Vec::new().into());
        });
    });
    window.settle(cx);
    let files = cx.debug_bounds("gb-files-content").unwrap();
    let info = cx.debug_bounds("gb-local-info-2").unwrap();
    let link = cx.debug_bounds("gb-local-link-2").unwrap();
    assert!(files.top() < info.top() && info.bottom() < link.top());
    assert!(link.right() < files.right() && link.bottom() < files.bottom());
    assert!(cx.debug_bounds("gb-collapse-archived-files").is_none());
    window.edit(cx, |app, _, c| app.pages.library.update(c, |page, _| page.mods.clear()));
    window.settle(cx);
    assert!(cx.debug_bounds("gb-collapse-local-versions").is_none());
    assert!(cx.debug_bounds("gb-files-content").is_some());
}

#[gpui::test]
fn community_keeps_search_next_to_downloads_and_only_shows_feed_cards(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    cx.simulate_resize(size(px(940.), px(660.)));
    setup(&window, cx);
    window.edit(cx, |app, w, c| {
        app.switch_page(AppPage::GameBanana, w, c);
        app.community_page(w, c).update(c, |page, _| {
            page.mods.push(GameBananaMod {
                id: 55,
                name: "未下载".into(),
                ..Default::default()
            });
        });
    });
    window.settle(cx);
    assert!(cx.debug_bounds("gb-card-55").is_some());
    assert!(cx.debug_bounds("gb-card-42").is_none());
    assert!(cx.debug_bounds("gb-filter").is_none());
    let input = cx.update(|_, c| {
        let page = window.app.read(c).pages.community.as_ref().unwrap().read(c);
        page.search_input.entity_id()
    });
    let search = cx.debug_bounds(format!("text-input-{input}").leak()).unwrap();
    let drawer = cx.debug_bounds("gb-open-drawer").unwrap();
    let reload = cx.debug_bounds("btn-reload-gb").unwrap();
    assert_eq!(drawer.left() - search.right(), reload.left() - drawer.right());
    click(&window, cx, "gb-open-drawer");
    assert!(cx.debug_bounds("drawer-close").is_some());
}

#[gpui::test]
fn review_cancel_and_copy_release_waiting_task(cx: &mut gpui::TestAppContext) {
    use modstudio_mods::repository::updates::UpdateChoice;

    use crate::app::updates::Review;
    let (window, cx) = TestWindow::open(cx);
    for (button, choice) in [
        ("version-copy", UpdateChoice::ImportCopy),
        ("version-confirm", UpdateChoice::Replace),
        ("modal-cancel", UpdateChoice::Skip),
    ] {
        let (result, decision) = std::sync::mpsc::channel();
        window.edit(cx, |app, _, c| {
            app.open_modal(
                ActiveModal::Versions(Box::new(VersionDialog::Review(Review {
                    name: "示例".into(),
                    warning: "有本地修改。".into(),
                    result,
                }))),
                c,
            );
        });
        window.settle(cx);
        click(&window, cx, button);
        assert_eq!(decision.try_recv().unwrap(), choice);
    }
}
