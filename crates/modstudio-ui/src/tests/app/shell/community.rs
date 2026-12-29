use nyui::gpui;

use super::*;

#[gpui::test]
fn community_card_menu_targets_clicked_mod_and_dismisses(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    window.edit(cx, |app, w, c| {
        app.active_page = AppPage::GameBanana;
        app.page_enter = crate::motion::OneShotTransition::settled();
        app.community_page(w, c).update(c, |page, c| {
            page.show(AppPage::GameBanana, c);
            page.mods = vec![modstudio_community::GameBananaMod {
                id: 42,
                name: "社区模组".into(),
                ..Default::default()
            }];
        });
    });
    for escape in [true, false] {
        let pos = cx.debug_bounds("gb-card-42").unwrap().center();
        cx.simulate_mouse_down(pos, MouseButton::Right, Modifiers::default());
        cx.simulate_mouse_up(pos, MouseButton::Right, Modifiers::default());
        window.settle(cx);
        let detail = cx.debug_bounds("gb-menu-detail").unwrap();
        let source = cx.debug_bounds("gb-menu-source").unwrap();
        let like = cx.debug_bounds("gb-menu-like").unwrap();
        let download = cx.debug_bounds("gb-menu-download").unwrap();
        assert!(detail.center().y < source.center().y);
        assert!(like.top() - source.bottom() > source.top() - detail.bottom());
        assert_eq!(download.top() - like.bottom(), source.top() - detail.bottom());
        cx.update(|_, c| {
            let page = window.app.read(c).pages.community.as_ref().unwrap().read(c);
            assert_eq!(page.card_menu.value().unwrap().id, 42);
            assert!(!page.is_detail_open());
        });
        cx.simulate_click(download.center(), Modifiers::default());
        window.settle(cx);
        cx.update(|_, c| assert!(!window.app.read(c).modal.is_open()));
        assert!(cx.debug_bounds("gb-menu-download").is_some());
        if escape {
            cx.simulate_keystrokes("escape");
        } else {
            cx.simulate_click(point(px(20.), px(300.)), Modifiers::default());
        }
        window.settle(cx);
        assert!(cx.debug_bounds("gb-menu-detail").is_none());
    }
}

#[gpui::test]

fn community_card_copies_the_clicked_id_and_profile_without_opening_details(cx: &mut gpui::TestAppContext) {

    use modstudio_community::GameBananaMod;

    let (window, cx) = TestWindow::open(cx);

    let link = "https://gamebanana.com/mods/42/";

    window.edit(cx, |app, w, c| {

        app.switch_page(AppPage::GameBanana, w, c);

        app.community_page(w, c).update(c, |page, _| {

            page.mods = vec![
                GameBananaMod {
                    id: 41,
                    ..Default::default()
                },
                GameBananaMod {
                    id: 42,
                    profile_url: link.into(),
                    ..Default::default()
                },
            ];
        });
    });

    window.settle(cx);

    for (card, copy_id, expected) in [
        ("gb-card-42", true, "42"),
        ("gb-card-42", false, link),
        ("gb-card-41", false, "https://gamebanana.com/mods/41"),
    ] {

        let pos = cx.debug_bounds(card).unwrap().center();

        cx.simulate_mouse_down(pos, MouseButton::Right, Modifiers::default());

        cx.simulate_mouse_up(pos, MouseButton::Right, Modifiers::default());

        window.settle(cx);

        let download = cx.debug_bounds("gb-menu-download").unwrap();

        let id = cx.debug_bounds("gb-menu-copy-id").unwrap();

        let link = cx.debug_bounds("gb-menu-copy-link").unwrap();

        assert!(id.top() - download.bottom() > link.top() - id.bottom());

        assert!(link.top() >= id.bottom());

        cx.simulate_click(if copy_id { id } else { link }.center(), Modifiers::default());

        window.settle(cx);

        cx.update(|_, c| {

            let app = window.app.read(c);

            let page = app.pages.community.as_ref().unwrap().read(c);

            assert!(!app.modal.is_open() && !page.is_detail_open() && !page.card_menu.is_mounted());

            assert!(page.download_tasks.is_empty());

            assert_eq!(
                c.read_from_clipboard().and_then(|item| item.text()).as_deref(),
                Some(expected)
            );
        });
    }
}

#[gpui::test]
fn community_card_menu_toggles_the_selected_mod_without_opening_details(cx: &mut gpui::TestAppContext) {
    use modstudio_community::{GameBananaAuthor, GameBananaMod};

    use crate::integrations::webview::{GameBananaAction, GameBananaReply};

    let (window, cx) = TestWindow::open(cx);
    window.edit(cx, |app, w, c| {
        app.switch_page(AppPage::GameBanana, w, c);
        app.community_page(w, c).update(c, |page, _| {
            page.mods = vec![
                GameBananaMod {
                    id: 41,
                    author: GameBananaAuthor {
                        id: 11,
                        ..Default::default()
                    },
                    ..Default::default()
                },
                GameBananaMod {
                    id: 42,
                    ..Default::default()
                },
            ];
        });
    });
    window.settle(cx);
    let click_like = |card: &'static str, cx: &mut VisualTestContext| {
        let pos = cx.debug_bounds(card).unwrap().center();
        cx.simulate_mouse_down(pos, MouseButton::Right, Modifiers::default());
        cx.simulate_mouse_up(pos, MouseButton::Right, Modifiers::default());
        window.settle(cx);
        let like = cx.debug_bounds("gb-menu-like").unwrap();
        cx.simulate_click(like.center(), Modifiers::default());
        window.settle(cx);
    };
    click_like("gb-card-42", cx);
    window.edit(cx, |app, w, c| {
        assert_eq!(
            c.global::<Session>().gamebanana_account.pending,
            Some(GameBananaAction::Login)
        );
        app.finish_gamebanana(GameBananaAction::Login, Ok(GameBananaReply::Cancelled), w, c);
        c.global_mut::<Session>().gamebanana_account.sign_in(11, "Player".into());
    });
    for liked in [true, false] {
        click_like("gb-card-42", cx);
        assert!(cx.debug_bounds("gb-menu-like").is_none());
        assert_eq!(cx.debug_bounds("gb-liked-42").is_some(), liked);
        assert!(cx.debug_bounds("gb-liked-41").is_none());
        let action = GameBananaAction::Like {
            mod_id: 42,
            member: 11,
            liked,
        };
        window.edit(cx, |app, w, c| {
            assert_eq!(c.global::<Session>().gamebanana_account.pending, Some(action));
            assert!(!app.pages.community.as_ref().unwrap().read(c).is_detail_open());
            app.finish_gamebanana(
                action,
                Ok(GameBananaReply::Liked {
                    liked,
                    count: u64::from(liked),
                }),
                w,
                c,
            );
        });
        assert_eq!(cx.debug_bounds("gb-liked-42").is_some(), liked);
        assert!(cx.debug_bounds("gb-liked-41").is_none());
    }
    click_like("gb-card-41", cx);
    assert!(cx.debug_bounds("gb-menu-like").is_some());
    cx.update(|_, c| assert!(c.global::<Session>().gamebanana_account.pending.is_none()));
}

#[gpui::test]
fn community_card_download_confirms_single_or_selected_archived_file(cx: &mut gpui::TestAppContext) {
    use modstudio_community::{GameBananaFile, GameBananaMod};

    let (window, cx) = TestWindow::open(cx);
    for multiple in [false, true] {
        window.edit(cx, |app, w, c| {
            app.active_page = AppPage::GameBanana;
            app.page_enter = crate::motion::OneShotTransition::settled();
            app.community_page(w, c).update(c, |page, c| {
                page.show(AppPage::GameBanana, c);
                let mut item = GameBananaMod {
                    id: 42,
                    name: "社区模组".into(),
                    files: vec![GameBananaFile {
                        id: "1".into(),
                        name: "new.zip".into(),
                        download_url: "https://example.org/new.zip".into(),
                        ..Default::default()
                    }],
                    ..Default::default()
                };
                if multiple {
                    c.global_mut::<Session>().gamebanana_account.sign_in(11, "Player".into());
                    item.author.id = 11;
                    item.archived_files.push(GameBananaFile {
                        id: "2".into(),
                        name: "old.zip".into(),
                        download_url: "https://example.org/old.zip".into(),
                        archived: true,
                        ..Default::default()
                    });
                }
                page.mods = vec![item];
            });
        });
        let pos = cx.debug_bounds("gb-card-42").unwrap().center();
        cx.simulate_mouse_down(pos, MouseButton::Right, Modifiers::default());
        cx.simulate_mouse_up(pos, MouseButton::Right, Modifiers::default());
        window.settle(cx);
        let download = cx.debug_bounds("gb-menu-download").unwrap();
        if multiple {
            cx.simulate_mouse_move(download.center(), None, Modifiers::default());
            window.settle(cx);
            assert!(cx.debug_bounds("gb-download-file-1").is_some());
            let like = cx.debug_bounds("gb-menu-like").unwrap();
            cx.simulate_mouse_move(like.center(), None, Modifiers::default());
            window.settle(cx);
            assert!(cx.debug_bounds("gb-download-file-1").is_none());
            cx.simulate_mouse_move(download.center(), None, Modifiers::default());
            window.settle(cx);
            assert!(cx.debug_bounds("gb-download-file-1").is_some());
            cx.simulate_keystrokes("escape");
            window.settle(cx);
            assert!(cx.debug_bounds("gb-download-file-1").is_none());
            assert!(cx.debug_bounds("gb-menu-download").is_some());
        }
        cx.simulate_click(download.center(), Modifiers::default());
        window.settle(cx);
        if multiple {
            assert!(cx.debug_bounds("gb-download-file-0").is_some());
            let archived = cx.debug_bounds("gb-download-file-1").unwrap();
            cx.simulate_click(archived.center(), Modifiers::default());
            window.settle(cx);
        }
        window.edit(cx, |app, _, c| {
            let Some(ActiveModal::CommunityDownload { file, .. }) = app.modal.active_mut() else {
                panic!("未打开下载确认框");
            };
            assert_eq!(file.name, if multiple { "old.zip" } else { "new.zip" });
            assert_eq!(file.gamebanana_mark, Some((42, if multiple { "2" } else { "1" }.into())));
            assert_eq!(app.modal.text_input.read(c).value().as_ref(), "社区模组");
        });
        cx.simulate_keystrokes("escape");
        window.settle(cx);
    }
}

#[gpui::test]
fn community_grid_virtualizes_and_filters_names_and_authors(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    cx.simulate_resize(size(px(940.), px(660.)));
    window.edit(cx, |app, w, c| {
        app.active_page = AppPage::GameBanana;
        app.page_enter = crate::motion::OneShotTransition::settled();
        app.community_page(w, c).update(c, |page, c| {
            page.mods = (1..=2000)
                .map(|id| modstudio_community::GameBananaMod {
                    id,
                    name: format!("NTE 模组 {id:04}"),
                    authors: format!("作者 {id:04}"),
                    ..Default::default()
                })
                .collect();
            page.search_input
                .update(c, |input, c| input.set_value("nte", w, c));
        });
    });
    let card = cx.debug_bounds("gb-card-1").unwrap();
    assert!(cx.debug_bounds("gb-card-4").is_some());
    assert!(cx.debug_bounds("gb-card-2000").is_none());
    cx.simulate_event(ScrollEvent {
        position: card.center(),
        delta: ScrollDelta::Lines(point(0., -60.)),
        ..Default::default()
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("gb-card-1").is_none());
    for (query, id) in [
        ("作者 2000", Some("gb-card-2000")),
        ("模组 0140", Some("gb-card-140")),
        ("未匹配", None),
    ] {
        window.edit(cx, |app, w, c| {
            app.community_page(w, c)
                .read(c)
                .search_input
                .clone()
                .update(c, |input, c| input.set_value(query, w, c));
        });
        if let Some(id) = id {
            let hit = cx.debug_bounds(id).unwrap();
            assert_eq!(hit.left(), card.left());
            assert_eq!(hit.top(), card.top());
        }
        assert!(cx.debug_bounds("gb-card-1").is_none());
        assert!(cx.debug_bounds("gb-prev-page").is_none());
    }
}

#[gpui::test]
fn both_communities_reuse_the_same_drawer_and_search_state(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    window.edit(cx, |a, w, c| {
        assert!(a.pages.community.is_none());
        a.webview_building = true;
        a.dispatch(
            crate::app::navigation::AppIntent::Navigate(AppPage::GameBanana),
            w,
            c,
        );
    });
    let original = cx.update(|_, c| window.app.read(c).pages.community.clone().unwrap());
    window.edit(cx, |_, w, c| {
        original
            .read(c)
            .search_input
            .clone()
            .update(c, |input, c| input.set_value("示例作者", w, c));
        original.update(c, |page, c| page.open_drawer(c.background_executor().now()));
    });
    for page in [AppPage::Logs, AppPage::AyakaMods, AppPage::GameBanana] {
        window.edit(cx, |a, w, c| {
            a.dispatch(crate::app::navigation::AppIntent::Navigate(page), w, c)
        });
        cx.update(|_, c| {
            let app = window.app.read(c);
            assert_eq!(app.pages.community.as_ref(), Some(&original));
            assert_eq!(
                app.top_overlay == Some(Overlay::Downloads),
                page != AppPage::Logs
            );
            assert_eq!(
                original.read(c).search_input.read(c).value().as_str(),
                "示例作者"
            );
            assert!(original.read(c).is_drawer_open());
        });
    }
    cx.simulate_keystrokes("escape");
    cx.update(|_, c| assert!(!original.read(c).is_drawer_open()));
}

#[gpui::test]
fn clearing_download_history_preserves_active_tasks(cx: &mut gpui::TestAppContext) {
    use modstudio_community::DownloadTaskStatus::*;
    use modstudio_community::{CommunityDownloadTask, DownloadSource};
    let (window, cx) = TestWindow::open(cx);
    window.edit(cx, |a, w, c| {
        a.active_page = AppPage::GameBanana;
        a.community_page(w, c).update(c, |page, c| {
            page.open_drawer(c.background_executor().now());
            page.download_tasks = [
                Queued,
                Downloading,
                Importing,
                Installing,
                Completed,
                Partial,
                Failed,
            ]
            .into_iter()
            .enumerate()
            .map(|(i, status)| CommunityDownloadTask {
                id: i.to_string(),
                source: DownloadSource::GameBanana,
                mod_name: format!("模组 {i}"),
                file_name: format!("{i}.zip"),
                downloaded_bytes: 50,
                total_bytes: Some(100),
                status,
                message: "任务状态".into(),
            })
            .collect();
        });
    });
    window.settle(cx);
    let clear = cx.debug_bounds("drawer-clear-done").unwrap();
    cx.simulate_click(clear.center(), Modifiers::default());
    cx.update(|_, c| {
        let page = window.app.read(c).pages.community.as_ref().unwrap().read(c);
        assert_eq!(
            page.download_tasks
                .iter()
                .map(|task| task.status)
                .collect::<Vec<_>>(),
            [Queued, Downloading, Importing, Installing]
        );
        assert!(page.is_drawer_open());
    });
}

#[gpui::test]
fn queued_downloads_prompt_in_order_with_focus(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    let mut requests = Vec::new();
    window.edit(cx, |a, w, c| {
        a.active_page = AppPage::AyakaMods;
        a.webview_building = true;
        c.global_mut::<Session>().config.mods_directory.clear();
        for name in ["A.zip", "B.7z"] {
            let (start, request) = tokio::sync::mpsc::unbounded_channel();
            requests.push(request);
            a.community_page(w, c)
                .read(c)
                .ayaka_download_tx
                .send(crate::integrations::webview::InterceptedDownload {
                    start,
                    size: Some(1024),
                    source_url: None,
                    suggested_file_name: name.into(),
                })
                .unwrap();
        }
    });
    for (expected, mut request) in ["A.zip", "B.7z"].into_iter().zip(requests) {
        assert!(cx.debug_bounds("modal-community-dl-confirm").is_some());
        cx.simulate_keystrokes("enter");
        cx.update(|w, c| {
            window.app.update(c, |a, c| {
                let Some(ActiveModal::CommunityDownload { file, .. }) = a.modal.active_mut() else {
                    panic!()
                };
                assert_eq!(file.name, expected);
                assert_eq!(file.size, Some(1024));
                assert_eq!(
                    file.source(),
                    modstudio_community::DownloadSource::AyakaMods
                );
                assert_eq!(
                    a.modal.text_input.read(c).value(),
                    expected.split_once('.').unwrap().0
                );
                assert!(a.modal.text_input.focus_handle(c).is_focused(w));
            })
        });
        cx.simulate_keystrokes("escape");
        window.settle(cx);
        assert!(matches!(
            request.try_recv(),
            Err(tokio::sync::mpsc::error::TryRecvError::Disconnected)
        ));
    }
    cx.update(|_, c| assert!(!window.app.read(c).modal.is_open()));
}

#[gpui::test]
fn detail_heart_updates_immediately_and_rolls_back_on_failure(cx: &mut gpui::TestAppContext) {
    use modstudio_community::GameBananaMod;

    use crate::features::community::DetailRequest;
    use crate::integrations::webview::{GameBananaAction, GameBananaReply};

    let (window, cx) = TestWindow::open(cx);
    cx.simulate_resize(size(px(940.), px(680.)));
    let item = GameBananaMod {
        id: 42,
        likes: 7,
        name: "Example".into(),
        ..Default::default()
    };
    window.edit(cx, |app, w, c| {
        app.switch_page(AppPage::GameBanana, w, c);
        app.community_page(w, c).update(c, |page, _| {
            page.mods.push(item.clone());
            page.detail_dialog_presence.snap_present(item.clone());
            page.detail_profile = DetailRequest::Ready(item.into());
            page.detail_updates = DetailRequest::Ready(Vec::new().into());
        });
    });
    window.settle(cx);
    let like = cx.debug_bounds("gb-detail-like-btn").unwrap();
    let source = cx.debug_bounds("gb-detail-source-btn").unwrap();
    assert!(like.right() < source.left());
    assert_eq!(like.size.width, like.size.height);
    assert_eq!(like.top(), source.top());
    assert_eq!(like.bottom(), source.bottom());
    let click = |cx: &mut VisualTestContext| {
        cx.simulate_click(like.center(), Modifiers::default());
        window.settle(cx);
    };
    click(cx);
    window.edit(cx, |app, w, c| {
        assert_eq!(
            c.global::<Session>().gamebanana_account.pending,
            Some(GameBananaAction::Login)
        );
        app.finish_gamebanana(GameBananaAction::Login, Ok(GameBananaReply::Cancelled), w, c);
        c.global_mut::<Session>()
            .gamebanana_account
            .sign_in(11, "Player".into());
    });
    let action = |liked| GameBananaAction::Like {
        mod_id: 42,
        member: 11,
        liked,
    };
    click(cx);
    assert!(cx.debug_bounds("gb-detail-like-btn-icon").is_some());
    assert!(cx.debug_bounds("gb-liked-42").is_some());
    window.edit(cx, |app, w, c| {
        app.finish_gamebanana(action(true), Err(anyhow::anyhow!("模拟点赞失败")), w, c);
        assert!(!c.global::<Session>().gamebanana_account.has_liked(42));
        assert_eq!(app.pages.community.as_ref().unwrap().read(c).mods[0].likes, 7);
    });
    assert!(cx.debug_bounds("gb-liked-42").is_none());
    click(cx);
    click(cx);
    window.edit(cx, |app, w, c| {
        let account = &c.global::<Session>().gamebanana_account;
        assert_eq!(account.pending, Some(action(true)));
        assert!(account.has_liked(42));
        app.finish_gamebanana(
            action(true),
            Ok(GameBananaReply::Liked { liked: true, count: 10 }),
            w,
            c,
        );
        assert!(c.global::<Session>().gamebanana_account.has_liked(42));
        let page = app.pages.community.as_ref().unwrap().read(c);
        assert_eq!(page.mods[0].likes, 10);
        assert!(matches!(&page.detail_profile, DetailRequest::Ready(m) if m.likes == 10));
    });
    assert!(cx.debug_bounds("gb-liked-42").is_some());
    click(cx);
    assert!(cx.debug_bounds("gb-detail-like-btn-icon").is_some());
    assert!(cx.debug_bounds("gb-liked-42").is_none());
    window.edit(cx, |app, w, c| {
        assert_eq!(c.global::<Session>().gamebanana_account.pending, Some(action(false)));
        assert!(!c.global::<Session>().gamebanana_account.has_liked(42));
        app.finish_gamebanana(action(false), Err(anyhow::anyhow!("模拟取消点赞失败")), w, c);
        assert!(c.global::<Session>().gamebanana_account.has_liked(42));
        assert_eq!(app.pages.community.as_ref().unwrap().read(c).mods[0].likes, 10);
    });
    assert!(cx.debug_bounds("gb-liked-42").is_some());
    click(cx);
    window.edit(cx, |app, w, c| {
        app.community_page(w, c).update(c, |page, _| {
            page.detail_profile = DetailRequest::Ready(
                GameBananaMod {
                    id: 99,
                    likes: 3,
                    ..Default::default()
                }
                .into(),
            );
        });
        let cached = app.pages.community.take().unwrap();
        app.communities.insert("previous".into(), cached);
        app.finish_gamebanana(
            action(false),
            Ok(GameBananaReply::Liked { liked: false, count: 9 }),
            w,
            c,
        );
        app.pages.community = app.communities.remove("previous");
        assert!(!c.global::<Session>().gamebanana_account.has_liked(42));
        let page = app.pages.community.as_ref().unwrap().read(c);
        assert_eq!(page.mods[0].likes, 9);
        assert!(matches!(&page.detail_profile, DetailRequest::Ready(m) if m.id == 99 && m.likes == 3));
    });
    assert!(cx.debug_bounds("gb-liked-42").is_none());
}

#[gpui::test]
fn gamebanana_marks_own_mod_and_comments_including_nested_replies(cx: &mut gpui::TestAppContext) {
    use modstudio_community::{GameBananaAuthor, GameBananaComment, GameBananaMod};

    use crate::features::community::DetailRequest;

    let (window, cx) = TestWindow::open(cx);
    cx.simulate_resize(size(px(940.), px(760.)));
    let owner = GameBananaAuthor {
        id: 11,
        name: "Example".into(),
        ..Default::default()
    };
    let item = GameBananaMod {
        id: 42,
        name: "Example Mod".into(),
        author: owner.clone(),
        ..Default::default()
    };
    window.edit(cx, |app, w, c| {
        c.global_mut::<Session>().gamebanana_account.sign_in(11, "Example".into());
        app.switch_page(AppPage::GameBanana, w, c);
        app.community_page(w, c).update(c, |page, _| {
            page.detail_dialog_presence.snap_present(item.clone());
        });
    });
    assert!(cx.debug_bounds("gb-detail-owned").is_some());
    window.edit(cx, |app, w, c| {
        app.community_page(w, c).update(c, |page, _| {
            page.detail_profile = DetailRequest::Ready(item.into());
            page.detail_updates = DetailRequest::Ready(Vec::new().into());
            page.detail_comments = vec![GameBananaComment {
                id: "1".into(),
                author: GameBananaAuthor {
                    id: 22,
                    name: "Reader".into(),
                    ..Default::default()
                },
                replies: vec![GameBananaComment {
                    id: "2".into(),
                    author: owner,
                    ..Default::default()
                }],
                ..Default::default()
            }]
            .into();
        });
    });
    window.settle(cx);
    let title = cx.debug_bounds("gb-detail-title").unwrap();
    let owned = cx.debug_bounds("gb-detail-owned").unwrap();
    assert!(title.right() < owned.left() && owned.right() < px(940.));
    assert_eq!(title.center().y + px(2.), owned.center().y);
    let heart = cx.debug_bounds("gb-detail-like-btn").unwrap();
    assert!(owned.right() < heart.left());
    cx.simulate_click(heart.center(), Modifiers::default());
    window.settle(cx);
    cx.update(|_, c| assert!(c.global::<Session>().gamebanana_account.pending.is_none()));
    assert!(cx.debug_bounds("gb-me-overview").is_none());
    window.edit(cx, |app, w, c| {
        app.community_page(w, c)
            .read(c)
            .detail_scroll
            .set_offset(point(px(0.), px(-5000.)));
    });
    let name = cx.debug_bounds("gb-author-cmt-2").unwrap();
    let me = cx.debug_bounds("gb-me-cmt-2").unwrap();
    let author = cx.debug_bounds("gb-owner-cmt-2").unwrap();
    assert!(name.right() < me.left() && me.right() < author.left());
    assert_eq!(me.top(), author.top());
    assert_eq!(me.size.height, author.size.height);
    assert!(cx.debug_bounds("gb-me-cmt-1").is_none());
    assert!(cx.debug_bounds("gb-owner-cmt-1").is_none());
    window.edit(cx, |app, w, c| {
        c.global_mut::<Session>().gamebanana_account.sign_in(22, "Reader".into());
        app.community_page(w, c)
            .update(c, |page, c| page.show(AppPage::GameBanana, c));
    });
    assert!(cx.debug_bounds("gb-detail-owned").is_none());
    assert!(cx.debug_bounds("gb-me-cmt-1").is_some());
    assert!(cx.debug_bounds("gb-owner-cmt-1").is_none());
    assert!(cx.debug_bounds("gb-me-cmt-2").is_none());
    assert!(cx.debug_bounds("gb-owner-cmt-2").is_some());
}

#[gpui::test]
fn gamebanana_detail_and_lightbox_stack_and_handle_keys(cx: &mut gpui::TestAppContext) {
    use modstudio_community::{GameBananaAuthor, GameBananaMod, GameBananaScreenshot};

    use crate::features::community::DetailRequest;

    let (window, cx) = TestWindow::open(cx);

    let sample = GameBananaMod {
        id: 654321,
        name: "Lacrimosa_Christmas".into(),
        authors: "也许".into(),
        author: GameBananaAuthor {
            name: "也许".into(),
            ..Default::default()
        },
        profile_url: String::new(),
        description: "<p>Sample description</p>".into(),
        screenshots: vec![
            GameBananaScreenshot {
                url: "https://images.gamebanana.com/img/ss/mods/a.jpg".into(),
                thumbnail_url: "https://images.gamebanana.com/img/ss/mods/a_220.jpg".into(),
                width: 1280,
                height: 720,
            },
            GameBananaScreenshot {
                url: "https://images.gamebanana.com/img/ss/mods/b.jpg".into(),
                thumbnail_url: "https://images.gamebanana.com/img/ss/mods/b_220.jpg".into(),
                width: 1280,
                height: 720,
            },
            GameBananaScreenshot {
                url: "https://images.gamebanana.com/img/ss/mods/c.jpg".into(),
                thumbnail_url: "https://images.gamebanana.com/img/ss/mods/c_220.jpg".into(),
                width: 1280,
                height: 720,
            },
        ],
        ..GameBananaMod::default()
    };

    window.edit(cx, |a, w, c| {
        a.active_page = AppPage::GameBanana;
        a.community_page(w, c).update(c, |page, _| {
            page.loaded_once = true;
            page.detail_profile = DetailRequest::Ready(sample.clone().into());
            page.detail_updates = DetailRequest::Ready(Vec::new().into());
            page.detail_comments_next_page = None;
            page.detail_dialog_presence.snap_present(sample);
        });
    });

    cx.update(|_, c| {
        assert!(window.app.read(c).top_overlay == Some(Overlay::GameBananaDetail));
    });
    window.take_hits(cx);

    // 打开灯箱：浮层应切到灯箱，左右方向键切换索引并重置原始尺寸标记。
    window.edit(cx, |a, _, c| {
        a.pages.community.as_ref().unwrap().update(c, |page, c| {
            page.open_gamebanana_lightbox(0, c);
            page.lightbox_original_size = true;
        });
    });
    cx.update(|_, c| {
        let app = window.app.read(c);
        assert!(app.top_overlay == Some(Overlay::GameBananaLightbox));
        assert_eq!(
            app.pages
                .community
                .as_ref()
                .unwrap()
                .read(c)
                .lightbox_presence
                .value()
                .copied(),
            Some(0)
        );
    });

    cx.simulate_keystrokes("right");
    cx.update(|_, c| {
        let app = window.app.read(c);
        assert_eq!(
            app.pages
                .community
                .as_ref()
                .unwrap()
                .read(c)
                .lightbox_presence
                .value()
                .copied(),
            Some(1)
        );
        assert!(
            !app.pages
                .community
                .as_ref()
                .unwrap()
                .read(c)
                .lightbox_original_size
        );
    });

    cx.simulate_keystrokes("left");
    cx.update(|_, c| {
        assert_eq!(
            window
                .app
                .read(c)
                .pages
                .community
                .as_ref()
                .unwrap()
                .read(c)
                .lightbox_presence
                .value()
                .copied(),
            Some(0)
        );
    });

    window.settle(cx);
    let index = |cx: &mut VisualTestContext| {
        cx.update(|_, c| {
            *window
                .app
                .read(c)
                .pages
                .community
                .as_ref()
                .unwrap()
                .read(c)
                .lightbox_presence
                .value()
                .unwrap()
        })
    };
    for expected in [2, 0] {
        cx.simulate_keystrokes("tab enter");
        cx.simulate_event(gpui::KeyUpEvent {
            keystroke: gpui::Keystroke::parse("enter").unwrap(),
        });
        assert_eq!(index(cx), expected);
    }
    window.edit(cx, |a, _, c| {
        a.pages.community.as_ref().unwrap().update(c, |page, c| {
            if let DetailRequest::Ready(detail) = &mut page.detail_profile {
                std::rc::Rc::make_mut(detail).screenshots.truncate(1);
            }
            page.lightbox_original_size = true;
            c.notify();
        });
    });
    for id in ["gb-lightbox-prev", "gb-lightbox-next"] {
        let bounds = cx.debug_bounds(id).unwrap();
        cx.simulate_click(bounds.center(), Default::default());
        assert_eq!(index(cx), 0);
        cx.update(|_, c| {
            assert!(
                window
                    .app
                    .read(c)
                    .pages
                    .community
                    .as_ref()
                    .unwrap()
                    .read(c)
                    .lightbox_original_size
            )
        });
    }

    // 第一次 Escape 仅关闭灯箱，保留底层详情弹窗。第二次 Escape 关闭详情弹窗。
    cx.simulate_keystrokes("escape");
    window.settle(cx);
    cx.update(|_, c| {
        let app = window.app.read(c);
        assert!(
            !app.pages
                .community
                .as_ref()
                .unwrap()
                .read(c)
                .is_lightbox_open()
        );
        assert!(
            app.pages
                .community
                .as_ref()
                .unwrap()
                .read(c)
                .is_detail_open()
        );
        assert!(app.top_overlay == Some(Overlay::GameBananaDetail));
    });

    cx.simulate_keystrokes("escape");
    window.settle(cx);
    cx.update(|_, c| {
        let app = window.app.read(c);
        assert!(
            !app.pages
                .community
                .as_ref()
                .unwrap()
                .read(c)
                .is_detail_open()
        );
        assert!(app.top_overlay.is_none());
    });
}
