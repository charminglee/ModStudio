use std::time::Duration;

use gpui::{BoxShadow, FontWeight, hsla, px, rgb};

use super::{ThemeDefinition, ThemeId, ThemeRegistry};
use crate::motion::{Easing, Motion, PresenceMotion, Stagger};
use crate::tokens::{
    ButtonOverride, CategoryPaint, Colors, Dimensions, Elevation, MotionTokens, Typography,
};

pub const BASE: ThemeId = ThemeId("base");

pub fn registry() -> ThemeRegistry {
    let mut registry = ThemeRegistry::default();
    registry.register(definition()).unwrap();
    registry
}

pub fn definition() -> ThemeDefinition {
    ThemeDefinition {
        id: BASE,
        colors: Colors {
            canvas: rgb(0xf3efe6).into(),
            accent: rgb(0xce3e35).into(),
            success: rgb(0x008800).into(),
            warning: rgb(0xff8800).into(),
            inverse: rgb(0x222222).into(),
            background_mask: hsla(0., 0., 0., 0.5),
            ..Default::default()
        },
        typography: Typography {
            family: "Microsoft YaHei UI",
            mono_family: "Consolas",
            base: px(16.0),
            body: px(14.0),
            caption: px(12.0),
            heading: px(28.0),
            dialog_heading: px(24.0),
            badge: px(10.0),
            hint: px(11.0),
            label: px(13.0),
            emphasis: px(15.0),
            subtitle: px(17.0),
            section_heading: px(18.0),
            empty_heading: px(19.0),
            article_heading: px(22.0),
            preview_heading: px(26.0),
            metric: px(25.0),
            compact_metric: px(20.0),
            metric_line: px(32.0),
            compact_metric_line: px(26.0),
            detail_heading_line: px(36.0),
            compact_detail_heading_line: px(29.0),
            wordmark: px(30.0),
            display: px(40.0),
            hint_line: px(17.0),
            caption_line: px(18.0),
            label_line: px(21.0),
            empty_line: px(22.0),
            subheading_line: px(23.0),
            section_line: px(24.0),
            body_line: px(25.0),
            article_subtitle_line: px(27.0),
            article_heading_line: px(31.0),
            heading_line: px(34.0),
            display_line: px(44.0),
            medium: FontWeight::MEDIUM,
            semibold: FontWeight::SEMIBOLD,
            bold: FontWeight::BOLD,
            extrabold: FontWeight::EXTRA_BOLD,
            black: FontWeight::BLACK,
            mono: px(13.0),
            editor_line: px(21.45),
            line_height: px(20.0),
        },
        dimensions: Dimensions {
            gap: px(8.0),
            compact_gap: px(4.0),
            small_gap: px(6.0),
            inline_gap: px(9.0),
            control_gap: px(10.0),
            block_gap: px(12.0),
            section_gap: px(18.0),
            group_gap: px(22.0),
            field_gap: px(27.0),
            badge_radius: px(4.0),
            row_radius: px(5.0),
            padding: px(14.0),
            control_height: px(36.0),
            navigation_height: px(48.0),
            navigation_icon: px(20.0),
            avatar: px(35.0),
            icon: px(15.0),
            switch_width: px(36.0),
            switch_height: px(20.0),
            check_size: px(16.0),
            row_check_size: px(22.0),
            control_radius: px(6.0),
            panel_radius: px(8.0),
            dialog_radius: px(12.0),
            dialog_padding: px(30.0),
            toast_width: px(360.0),
            progress_height: px(4.0),
            progress_compact: px(3.0),
            border: px(1.0),
        },
        elevation: Elevation {
            disabled_opacity: 0.5,
            inverse_disabled_opacity: 0.45,
            busy_opacity: 0.6,
            menu_shadow: gpui::Hsla::from(rgb(0x222222)).opacity(0.135),
            overlay_shadow: [
                BoxShadow::new(px(0.0), px(20.0), hsla(0., 0., 0., 0.1))
                    .blur_radius(px(25.0))
                    .spread_radius(px(-5.0)),
                BoxShadow::new(px(0.0), px(8.0), hsla(0., 0., 0., 0.1))
                    .blur_radius(px(10.0))
                    .spread_radius(px(-6.0)),
            ],
        },
        motion: {
            let exit = Motion::new(160, Easing::EaseIn);
            let hover = Motion::new(140, Easing::CssEaseOut);
            let slide = Motion::new(240, Easing::Standard);
            let enter = Motion::new(360, Easing::Standard);
            let appear = Motion::new(140, Easing::Standard);
            MotionTokens {
                hover,
                press: Motion::new(70, Easing::CssEaseOut),
                slide,
                enter,
                appear,
                chrome: Motion::new(240, Easing::Ease),
                mask: Motion::new(360, Easing::Ease),
                progress: Motion::new(140, Easing::Linear),
                sweep: Motion::new(1400, Easing::SineInOut),
                shell: Motion::new(360, Easing::CssEaseOut),
                tint: Motion::new(240, Easing::CssEaseOut),
                reorder: Motion::new(260, Easing::Standard),
                accent_pop: Motion::new(280, Easing::Emphasized),
                media_hover: Motion::new(180, Easing::Ease),
                toolbar: PresenceMotion {
                    enter: hover,
                    exit: Motion::new(140, Easing::EaseIn),
                },
                tooltip: PresenceMotion {
                    enter: appear,
                    exit: Motion::new(100, Easing::EaseIn),
                },
                panel: PresenceMotion { enter: slide, exit },
                toast: PresenceMotion {
                    enter,
                    exit: Motion::new(240, Easing::EaseIn),
                },
                overlay: PresenceMotion { enter: hover, exit },
                dialog: PresenceMotion {
                    enter: Motion::new(280, Easing::Standard),
                    exit,
                },
                scrim: PresenceMotion {
                    enter: Motion::new(180, Easing::CssEaseOut),
                    exit,
                },
                drawer: PresenceMotion {
                    enter: Motion::new(180, Easing::SlideIn),
                    exit: Motion::new(150, Easing::SlideOut),
                },
                bar: PresenceMotion {
                    enter: Motion::new(300, Easing::Emphasized),
                    exit,
                },
                popover: PresenceMotion {
                    enter: Motion::new(200, Easing::Standard),
                    exit: Motion::new(120, Easing::EaseIn),
                },
                stagger: Stagger {
                    item: Motion::new(300, Easing::Standard),
                    step: Duration::from_millis(24),
                    max_delay: Duration::from_millis(72),
                    limit: 6,
                },
                refresh: Duration::from_millis(450),
                ambient: Duration::from_secs(40),
                fast: Motion::new(140, Easing::EaseOut),
                normal: Motion::new(240, Easing::EaseOut),
                slow: Motion::new(360, Easing::EaseOut),
                theme: Motion::new(500, Easing::EaseInOut),
                background: Motion::new(900, Easing::EaseInOut),
                ripple: Motion::new(620, Easing::EaseOut),
                cycle: Duration::from_secs(6),
                spin: Duration::from_secs(1),
            }
        },
        primary_button: ButtonOverride::default(),
        categories: [(
            "循环",
            CategoryPaint::Cycle(
                [0xf56b85, 0xbf254c, 0xfff1e4, 0xa298a7].map(|hex| rgb(hex).into()),
            ),
        )]
        .into(),
    }
}
