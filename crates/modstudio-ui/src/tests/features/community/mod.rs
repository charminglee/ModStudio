use image::codecs::gif::GifEncoder;
use image::{Delay, Rgba, RgbaImage};

use super::*;

#[gpui::test]
fn community_cards_wrap_all_three_sections_and_size_independently(cx: &mut gpui::TestAppContext) {
    use gpui::{px, size};

    let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
    cx.update(|cx| {
        gpui::init(cx);
        crate::app::Session::start(runtime.handle().clone(), cx);
    });
    let (_, cx) = cx.add_window_view(|window, cx| {
        let mut page = CommunityPage::new(BrandImages::load(), window, cx);
        page.mods = (1..=5)
            .map(|id| GameBananaMod {
                id,
                name: "示例模组".into(),
                authors: "作者".into(),
                ..Default::default()
            })
            .collect();
        page.mods[0].name = "全命座插图解锁 / ConstellationIllustrationUnlockExtendedEdition".into();
        page.mods[0].authors = "charminggg、ChatGPT、蓝色工作室、测试作者、合作作者".into();
        page.mods[0].downloads = 12_345_678;
        page.mods[0].likes = 123_456;
        page.mods[0].views = 123_456_789;
        page.mods[0].comments = 12_345;
        page
    });
    cx.simulate_resize(size(px(735.), px(960.)));
    cx.run_until_parked();
    let card = cx.debug_bounds("gb-card-1").unwrap();
    let title = cx.debug_bounds("gb-card-title-1").unwrap();
    let authors = cx.debug_bounds("gb-card-authors-1").unwrap();
    let metrics = cx.debug_bounds("gb-card-metrics-1").unwrap();
    let short = cx.debug_bounds("gb-card-4").unwrap();
    let short_metrics = cx.debug_bounds("gb-card-metrics-4").unwrap();
    let next = cx.debug_bounds("gb-card-5").unwrap();
    let ty = cx.read(|cx| ThemeManager::current(cx).typography);
    assert!(title.size.height > ty.subheading_line);
    assert!(authors.size.height > ty.caption_line);
    assert!(metrics.size.height > ty.hint_line);
    assert!(title.bottom() < authors.top() && authors.bottom() < metrics.top());
    assert!(metrics.bottom() < card.bottom());
    assert_eq!(short.top(), card.top());
    assert!(short.bottom() < card.bottom());
    assert_eq!(
        short.bottom() - short_metrics.bottom(),
        card.bottom() - metrics.bottom()
    );
    assert!(card.bottom() < next.top() && next.size.height < card.size.height);
    assert!(cx.debug_bounds("gb-list-end").unwrap().top() >= next.bottom());

    cx.simulate_resize(size(px(1920.), px(960.)));
    cx.run_until_parked();
    let wide = cx.debug_bounds("gb-card-1").unwrap();
    assert!(wide.size.height < card.size.height);
    assert!(cx.debug_bounds("gb-card-metrics-1").unwrap().bottom() < wide.bottom());
    assert!(cx.debug_bounds("gb-card-5").unwrap().top() > wide.bottom());
}

#[gpui::test]
fn queued_review_animates_over_an_idle_download_drawer(cx: &mut gpui::TestAppContext) {
    use std::time::Duration;

    use crate::app::updates::Review;

    let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
    cx.update(|cx| {
        gpui::init(cx);
        crate::app::Session::start(runtime.handle().clone(), cx);
    });
    let (app, cx) = cx.add_window_view(|window, cx| {
        let mut app = crate::ModStudioApp::new(window, cx, Default::default());
        app.pages.community = Some(cx.new(|cx| {
            let mut page = CommunityPage::new(app.brand_images.clone(), window, cx);
            page.drawer_presence.snap_present(());
            page
        }));
        app
    });
    let advance = |cx: &mut gpui::VisualTestContext, elapsed| {
        cx.update(|window, cx| {
            cx.background_executor().advance_clock(elapsed);
            window.simulate_next_frame(cx);
        });
        cx.run_until_parked();
    };
    advance(cx, Duration::from_secs(1));
    assert!(cx.debug_bounds("drawer-close").is_some());
    let (result, _decision) = std::sync::mpsc::channel();
    cx.update(|_, cx| {
        app.update(cx, |app, cx| {
            app.pages.community.as_ref().unwrap().update(cx, |page, _| {
                page.pending_reviews.push_back(Review {
                    name: "示例".into(),
                    warning: "有本地修改。".into(),
                    result,
                });
            });
            cx.notify();
        });
    });
    cx.run_until_parked();
    let start = cx.debug_bounds("version-review").unwrap();
    advance(cx, Duration::from_millis(64));
    let entering = cx.debug_bounds("version-review").unwrap();
    advance(cx, Duration::from_secs(1));
    let settled = cx.debug_bounds("version-review").unwrap();
    assert!(start.size.width < entering.size.width && entering.size.width < settled.size.width);
    assert!(start.top() > entering.top() && entering.top() > settled.top());
    let header = cx.debug_bounds("version-review-header").unwrap();
    let subtitle = cx.debug_bounds("version-review-subtitle").unwrap();
    assert!(header.top() < subtitle.top() && subtitle.bottom() < header.bottom());
}

#[test]
fn gif_preserves_frames_delays_and_bgra_colors() {
    let mut data = Vec::new();
    {
        let mut encoder = GifEncoder::new(&mut data);
        for (color, ms) in [([255, 0, 0, 255], 40), ([0, 0, 255, 255], 90)] {
            let pixels = RgbaImage::from_pixel(1, 1, Rgba(color));
            encoder
                .encode_frame(Frame::from_parts(pixels, 0, 0, Delay::from_numer_denom_ms(ms, 1)))
                .unwrap();
        }
    }
    let cached = decode_gif(&data, || false).unwrap();
    let image = cached.image;
    assert_eq!(image.frame_count(), 2);
    assert_eq!(image.delay(0).numer_denom_ms(), (40, 1));
    assert_eq!(image.delay(1).numer_denom_ms(), (90, 1));
    assert_eq!(image.as_bytes(0).unwrap(), [0, 0, 255, 255]);
    assert_eq!(image.as_bytes(1).unwrap(), [255, 0, 0, 255]);
}

#[test]
fn long_gif_keeps_every_frame_and_supports_cancellation() {
    let mut data = Vec::new();
    {
        let mut encoder = GifEncoder::new(&mut data);
        for i in 0..2003 {
            let pixels = RgbaImage::from_pixel(1, 1, Rgba([i as u8, 0, 0, 255]));
            let delay = Delay::from_numer_denom_ms(if i % 2 == 0 { 30 } else { 40 }, 1);
            encoder.encode_frame(Frame::from_parts(pixels, 0, 0, delay)).unwrap();
        }
    }
    let image = decode_gif(&data, || false).unwrap().image;
    assert_eq!(image.frame_count(), 2003);
    assert_eq!(image.delay(0).numer_denom_ms(), (30, 1));
    assert_eq!(image.delay(2001).numer_denom_ms(), (40, 1));
    assert_eq!(image.as_bytes(2002).unwrap()[2], 2002_u32 as u8);
    assert!(decode_gif(&data, || true).is_none());
}

#[gpui::test]
fn closing_detail_releases_gif_before_exit_animation_ends(cx: &mut gpui::TestAppContext) {
    let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
    cx.update(|cx| {
        gpui::init(cx);
        crate::app::Session::start(runtime.handle().clone(), cx);
    });
    let (entity, cx) = cx.add_window_view(|w, cx| CommunityPage::new(BrandImages::load(), w, cx));
    let image = cx.update(|_, cx| {
        entity.update(cx, |page, cx| {
            page.show(AppPage::GameBanana, cx);
            let now = cx.background_executor().now();
            page.detail_dialog_presence.reopen(GameBananaMod::default(), now);
            let gif = CachedCommunityImage {
                image:  Arc::new(RenderImage::new(smallvec![Frame::new(RgbaImage::new(1, 1))])),
                width:  1,
                height: 1,
                is_gif: true,
            };
            let image = Arc::downgrade(&gif.image);
            page.images.insert("post".into(), Some(gif));
            page.close_gamebanana_detail(cx);
            assert!(!page.images.contains_key("post"));
            image
        })
    });
    cx.run_until_parked();
    assert!(image.upgrade().is_none());
}
