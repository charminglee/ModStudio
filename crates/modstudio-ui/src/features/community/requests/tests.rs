use super::*;
use crate::{app::AppPage, assets::BrandImages};
use gpui::TestAppContext;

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
            page.request(ReadKey::Profile, async { Ok(1) }, cx, |_, _| {
                panic!("已关闭的详情仍返回结果")
            });
            page.reduced_motion = true;
            page.close_gamebanana_detail(cx);
            assert!(page.pending.is_empty());
            page.request(ReadKey::Profile, async { Ok(2) }, cx, |_, _| {
                panic!("旧请求覆盖重试")
            });
            page.request(ReadKey::Profile, async { Ok(3) }, cx, |page, id| {
                page.detail_profile = DetailRequest::Ready(Rc::new(GameBananaMod {
                    id: id.unwrap(),
                    ..Default::default()
                }));
            });
            page.request(
                ReadKey::Translation("描述".into()),
                async { Ok(()) },
                cx,
                |_, _| panic!("已清除的译文仍返回结果"),
            );
            page.detail_translations
                .entry("描述".into())
                .or_default()
                .loading = true;
            page.clear_translation_cache();
            assert!(!page.detail_translations["描述"].loading);
            for url in ["清理", "隐藏"] {
                page.request(ReadKey::Image(url.into()), async { Ok(()) }, cx, |_, _| {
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
