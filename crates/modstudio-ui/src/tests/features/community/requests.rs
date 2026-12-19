use super::*;
use crate::{app::AppPage, assets::BrandImages};
use gpui::TestAppContext;

#[test]
fn partial_likes_keep_previous_marks_until_complete_and_never_mix_accounts() {
    let mut account = GameBananaAccount::default();
    account.sign_in(1, "A".into());
    account.append(vec![41, 42], None);
    account.refresh();
    account.append(vec![42, 43], Some(2));
    assert!(account.has_liked(41) && account.has_liked(43));
    account.refresh();
    assert!(account.has_liked(41) && account.has_liked(43));
    account.append(vec![42, 43, 43], None);
    assert!(!account.has_liked(41));
    assert!(account.has_liked(42) && account.has_liked(43));
    assert_eq!(account.liked.len(), 2);
    account.sign_in(2, "B".into());
    assert!(!account.has_liked(42));
    account.append(vec![10], Some(2));
    assert!(account.has_liked(10));
    account = GameBananaAccount::default();
    assert!(account.sync.is_none() && !account.has_liked(10));
}

#[test]
fn incoming_likes_do_not_reverse_confirmed_changes() {
    let mut account = GameBananaAccount::default();
    account.sign_in(5, "Example".into());
    account.append(vec![1, 2], Some(2));
    account.set_liked(1, false);
    account.set_liked(3, true);
    account.append(vec![1, 4], None);
    assert!(!account.has_liked(1));
    assert!(account.has_liked(2) && account.has_liked(3) && account.has_liked(4));
    account.refresh();
    account.set_liked(3, false);
    account.set_liked(3, true);
    account.append(vec![], None);
    assert!(account.has_liked(3));
}

#[test]
fn pending_like_only_affects_the_target_mod_and_account() {
    let mut account = GameBananaAccount::default();
    account.sign_in(5, "Example".into());
    let item = GameBananaMod {
        id: 42,
        likes: 7,
        ..Default::default()
    };
    let other = GameBananaMod { id: 41, ..item.clone() };
    for (liked, expected, limit) in [(true, 8, u64::MAX), (false, 6, 0)] {
        account.set_liked(42, !liked);
        account.pending = Some(GameBananaAction::Like {
            mod_id: 42,
            member: 5,
            liked,
        });
        assert_eq!(account.has_liked(42), liked);
        assert_eq!(account.like_count(&item), expected);
        assert_eq!(account.like_count(&other), 7);
        let boundary = GameBananaMod { likes: limit, ..item.clone() };
        assert_eq!(account.like_count(&boundary), limit);
        account.pending = None;
        assert_eq!(account.has_liked(42), !liked);
        assert_eq!(account.like_count(&item), 7);
    }
    account.set_liked(42, true);
    account.pending = Some(GameBananaAction::Like {
        mod_id: 42,
        member: 6,
        liked: false,
    });
    assert!(account.has_liked(42));
    assert_eq!(account.like_count(&item), 7);
}

#[test]
fn account_prefers_member_ids_and_forgets_the_previous_user() {
    let mut account = GameBananaAccount::default();
    let mut author = GameBananaAuthor {
        id: 23,
        name: "Example".into(),
        ..Default::default()
    };
    assert!(!account.is_me(&GameBananaAuthor::default()));
    account.sign_in(23, "example".into());
    assert!(account.is_me(&author));
    account.member_id = Some(42);
    assert!(!account.is_me(&author));
    author.id = 42;
    author.name = "Old name".into();
    assert!(account.is_me(&author));
    account.sign_in(33, "Other".into());
    assert!(!account.is_me(&author));
    account = GameBananaAccount::default();
    assert!(!account.is_me(&author));
}

#[gpui::test]
fn card_badges_follow_download_history_and_account_independently(cx: &mut TestAppContext) {
    let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
    cx.update(|cx| {
        gpui::init(cx);
        Session::start(runtime.handle().clone(), cx);
    });
    let (entity, cx) = cx.add_window_view(|w, cx| CommunityPage::new(BrandImages::load(), w, cx));
    cx.simulate_resize(gpui::size(px(940.), px(660.)));
    cx.update(|_, cx| {
        entity.update(cx, |page, cx| {
            page.show(AppPage::GameBanana, cx);
            page.finish_list(
                1,
                Ok(vec![
                    GameBananaMod {
                        id: 1,
                        author: GameBananaAuthor { id: 5, ..Default::default() },
                        ..Default::default()
                    },
                    GameBananaMod {
                        id: 2,
                        likes: 100,
                        authors: "Example".into(),
                        ..Default::default()
                    },
                ]),
            );
            page.finish_list(2, Ok(Vec::new()));
            page.download_marks.insert(1, "123".into());
            let account = &mut cx.global_mut::<Session>().gamebanana_account;
            account.sign_in(5, "Example".into());
            account.append(vec![1], Some(2));
            cx.notify();
        });
    });
    cx.run_until_parked();
    let card = cx.debug_bounds("gb-card-1").unwrap();
    let heart = cx.debug_bounds("gb-liked-1").unwrap();
    let download = cx.debug_bounds("gb-downloaded-1").unwrap();
    let new = cx.debug_bounds("gb-new-1").unwrap();
    let owned = cx.debug_bounds("gb-owned-1").unwrap();
    assert!(heart.left() > card.center().x && heart.right() < card.right());
    assert!(new.right() < owned.left() && owned.right() < download.left());
    assert_eq!(heart.left() - download.right(), owned.left() - new.right());
    assert_eq!(download.top(), heart.top());
    assert_eq!(download.size, heart.size);
    assert_eq!(owned.top(), new.top());
    assert_eq!(heart.top(), new.top());
    assert_eq!(heart.size, new.size);
    assert_eq!(card.right() - heart.right(), new.left() - card.left());
    assert!(cx.debug_bounds("gb-downloaded-2").is_none());
    assert!(cx.debug_bounds("gb-liked-2").is_none());
    assert!(cx.debug_bounds("gb-owned-2").is_none());
    cx.simulate_mouse_move(heart.center(), None, Default::default());
    assert!(cx.debug_bounds("gb-new-1").is_none());
    assert_eq!(cx.debug_bounds("gb-owned-1").unwrap().origin, new.origin);
    assert_eq!(cx.debug_bounds("gb-downloaded-1"), Some(download));
    assert_eq!(cx.debug_bounds("gb-liked-1"), Some(heart));
    assert_eq!(cx.debug_bounds("gb-card-1"), Some(card));
    cx.update(|_, cx| {
        entity.update(cx, |page, cx| {
            page.hide();
            cx.global_mut::<Session>().gamebanana_account = GameBananaAccount::default();
            page.show(AppPage::GameBanana, cx);
        });
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("gb-liked-1").is_none());
    assert!(cx.debug_bounds("gb-owned-1").is_none());
    assert_eq!(cx.debug_bounds("gb-downloaded-1"), Some(heart));
    cx.update(|_, cx| {
        entity.update(cx, |page, cx| {
            page.clear_download_marks();
            cx.notify();
        });
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("gb-downloaded-1").is_none());
}

#[gpui::test]
fn new_badge_tracks_the_hovered_card_across_refreshes(cx: &mut TestAppContext) {
    let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
    cx.update(|cx| {
        gpui::init(cx);
        Session::start(runtime.handle().clone(), cx);
    });
    let (entity, cx) = cx.add_window_view(|w, cx| CommunityPage::new(BrandImages::load(), w, cx));
    cx.simulate_resize(gpui::size(px(940.), px(660.)));
    let refresh = |cx: &mut gpui::VisualTestContext, updated_at| {
        cx.update(|_, cx| {
            entity.update(cx, |page, cx| {
                page.show(AppPage::GameBanana, cx);
                let item = GameBananaMod {
                    id: 1,
                    uploaded_at: 10,
                    updated_at,
                    ..Default::default()
                };
                let other = GameBananaMod {
                    id: 2,
                    ..Default::default()
                };
                page.finish_list(1, Ok(vec![item, other]));
                page.finish_list(2, Ok(Vec::new()));
                cx.notify();
            });
        });
        cx.run_until_parked();
    };
    refresh(cx, 0);
    let card = cx.debug_bounds("gb-card-1").unwrap();
    let badge = cx.debug_bounds("gb-new-1").unwrap();
    assert!(card.contains(&badge.origin));
    assert!(badge.right() < card.center().x && badge.bottom() < card.center().y);
    cx.simulate_mouse_move(
        point(card.center().x, card.bottom() - px(12.)),
        None,
        Default::default(),
    );
    assert!(cx.debug_bounds("gb-new-1").is_none());
    assert!(cx.debug_bounds("gb-new-2").is_some());
    assert_eq!(cx.debug_bounds("gb-card-1").unwrap(), card);
    cx.simulate_mouse_move(point(px(0.), px(0.)), None, Default::default());
    refresh(cx, 10);
    assert!(cx.debug_bounds("gb-new-1").is_none());
    refresh(cx, 11);
    assert!(cx.debug_bounds("gb-new-1").is_some());
    cx.simulate_mouse_move(badge.center(), None, Default::default());
    assert!(cx.debug_bounds("gb-new-1").is_none());
    cx.update(|_, cx| assert_eq!(entity.read(cx).view_marks.get(&1), Some(&11)));
}

#[gpui::test]
fn obsolete_reads_cannot_repopulate_a_detail_or_cleared_cache(cx: &mut TestAppContext) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    cx.update(|cx| {
        gpui::init(cx);
        Session::start(runtime.handle().clone(), cx);
    });
    let (entity, cx) =
        cx.add_window_view(|window, cx| CommunityPage::new(BrandImages::load(), window, cx));
    cx.update(|_, cx| {
        entity.update(cx, |page, cx| {
            page.clear_download_marks();
            page.show(AppPage::GameBanana, cx);
            page.request(ReadKey::Account, async { Ok(()) }, cx, |_, _, _| {
                panic!("离开页面后仍收到点赞记录")
            });
            page.request(ReadKey::Profile, async { Ok(1) }, cx, |_, _, _| {
                panic!("已关闭的详情仍返回结果")
            });
            page.close_gamebanana_detail(cx);
            assert!(page.pending.contains_key(&ReadKey::Account));
            assert_eq!(page.pending.len(), 1);
            page.request(ReadKey::Profile, async { Ok(2) }, cx, |_, _, _| {
                panic!("旧请求覆盖重试")
            });
            page.request(ReadKey::Profile, async { Ok(3) }, cx, |page, id, _| {
                page.detail_profile = DetailRequest::Ready(Rc::new(GameBananaMod {
                    id: id.unwrap(),
                    ..Default::default()
                }));
            });
            page.request(
                ReadKey::Translation("描述".into()),
                async { Ok(()) },
                cx,
                |_, _, _| panic!("已清除的译文仍返回结果"),
            );
            page.detail_translations
                .entry("描述".into())
                .or_default()
                .loading = true;
            page.clear_translation_cache();
            assert!(!page.detail_translations["描述"].loading);
            for url in ["清理", "隐藏"] {
                page.request(ReadKey::Image(url.into()), async { Ok(()) }, cx, |_, _, _| {
                    panic!("已取消的图片仍返回结果")
                });
                if url == "清理" {
                    page.clear_image_cache();
                } else {
                    page.hide();
                }
            }
            assert_eq!(page.pending.len(), 1);
        })
    });
    runtime.block_on(tokio::task::yield_now());
    cx.run_until_parked();
    cx.update(|_, cx| {
        let page = entity.read(cx);
        assert!(page.pending.is_empty());
        assert!(matches!(&page.detail_profile, DetailRequest::Ready(detail) if detail.id==3));
    });
}

#[gpui::test]
fn comment_pages_skip_repeats_and_stop_when_paging_does_not_advance(cx: &mut TestAppContext) {
    use modstudio_community::{GameBananaComment, GameBananaCommentsPage};
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    cx.update(|cx| {
        gpui::init(cx);
        Session::start(runtime.handle().clone(), cx);
    });
    let (entity, cx) = cx.add_window_view(|w, cx| CommunityPage::new(BrandImages::load(), w, cx));
    cx.update(|_, cx| {
        entity.update(cx, |page, _| {
            for (n, ids) in [(1, ["a", "b", "a"]), (2, ["b", "c", "c"])] {
                page.append_comments(
                    n,
                    GameBananaCommentsPage {
                        comments: ids
                            .into_iter()
                            .map(|id| GameBananaComment {
                                id: id.into(),
                                ..Default::default()
                            })
                            .collect(),
                        next_page: Some(2),
                    },
                );
                assert_eq!(page.detail_comments_next_page, (n == 1).then_some(2));
            }
            assert_eq!(
                page.detail_comments
                    .iter()
                    .map(|c| c.id.as_str())
                    .collect::<Vec<_>>(),
                ["a", "b", "c"]
            );
        })
    });
}

#[gpui::test]
fn scrolling_appends_unique_mods_without_resetting_the_grid(cx: &mut TestAppContext) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    cx.update(|cx| {
        gpui::init(cx);
        Session::start(runtime.handle().clone(), cx);
    });
    let (entity, cx) = cx.add_window_view(|w, cx| CommunityPage::new(BrandImages::load(), w, cx));
    cx.simulate_resize(gpui::size(px(940.), px(660.)));
    let item = |id| GameBananaMod {
        id,
        ..Default::default()
    };
    cx.update(|_, cx| {
        entity.update(cx, |page, cx| {
            page.show(AppPage::GameBanana, cx);
            page.finish_list(1, Ok((1..=40).map(item).collect()));
            cx.notify();
        });
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("gb-list-end").is_none());
    let first = cx.debug_bounds("gb-card-1").unwrap();
    cx.simulate_event(gpui::ScrollEvent {
        position: first.center(),
        delta: gpui::ScrollDelta::Lines(point(0., -500.)),
        ..Default::default()
    });
    cx.run_until_parked();
    let last = cx.debug_bounds("gb-card-40").unwrap();
    cx.update(|_, cx| {
        entity.update(cx, |page, cx| {
            assert!(page.loading_list);
            assert_eq!(page.next_page, Some(2));
            page.pending.remove(&ReadKey::List);
            page.finish_list(2, Ok(vec![item(40), item(41), item(41)]));
            assert_eq!(page.matches.len(), 41);
            assert_eq!(page.next_page, Some(3));
            cx.notify();
        });
    });
    cx.run_until_parked();
    assert_eq!(cx.debug_bounds("gb-card-40").unwrap().top(), last.top());
    cx.update(|_, cx| {
        entity.update(cx, |page, cx| {
            page.finish_list(3, Ok(vec![item(41)]));
            assert_eq!(page.next_page, None);
            assert_eq!(page.mods.len(), 41);
            cx.notify();
        });
    });
    cx.run_until_parked();
    cx.simulate_event(gpui::ScrollEvent {
        position: first.center(),
        delta: gpui::ScrollDelta::Lines(point(0., -500.)),
        ..Default::default()
    });
    cx.run_until_parked();
    let end = cx.debug_bounds("gb-list-end").unwrap();
    assert!(end.top() >= cx.debug_bounds("gb-card-41").unwrap().bottom());
    assert!(end.bottom() <= px(660.));
    cx.simulate_event(gpui::ScrollEvent {
        position: first.center(),
        delta: gpui::ScrollDelta::Lines(point(0., 500.)),
        ..Default::default()
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("gb-list-end").is_none());
    cx.update(|_, cx| {
        entity.update(cx, |page, _| {
            page.finish_list(1, Ok(vec![item(42)]));
            assert_eq!(page.mods.len(), 1);
            page.finish_list(2, Ok(vec![]));
            assert_eq!(page.next_page, None);
        });
    });
}
