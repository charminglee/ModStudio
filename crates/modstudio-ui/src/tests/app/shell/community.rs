use super::*;

#[gpui::test]
fn community_grid_virtualizes_and_filters_names_and_authors(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    cx.simulate_resize(size(px(940.), px(660.)));
    window.edit(cx, |app, w, c| {
        app.active_page = AppPage::GameBanana;
        app.page_enter = modstudio_ui_kit::motion::OneShotTransition::settled();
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
    use modstudio_community::{CommunityDownloadTask, DownloadSource, DownloadTaskStatus::*};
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
fn gamebanana_detail_and_lightbox_stack_and_handle_keys(cx: &mut gpui::TestAppContext) {
    use crate::features::community::DetailRequest;
    use modstudio_community::{GameBananaAuthor, GameBananaMod, GameBananaScreenshot};

    let (window, cx) = TestWindow::open(cx);

    let sample = GameBananaMod {
        id: 654321,
        name: "Lacrimosa_Christmas".into(),
        authors: "也许".into(),
        author: GameBananaAuthor {
            name: "也许".into(),
            avatar_url: String::new(),
            profile_url: String::new(),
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
