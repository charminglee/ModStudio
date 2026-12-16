use std::time::Duration;

use gpui::{BoxShadow, FontWeight, Hsla, px, rgb, rgba};

use modstudio_ui_kit::motion::{Easing, Motion, PresenceMotion, Stagger};
use modstudio_ui_kit::theme::{ThemeDefinition, ThemeId};
use modstudio_ui_kit::tokens::{
    ButtonOverride, CategoryPaint, Colors, Dimensions, Elevation, MotionTokens, Typography,
    primitive::*,
};

pub const ID: ThemeId = ThemeId("SP");

const SILVER_50: u32 = 0xf6f7fb;
const SILVER_100: u32 = 0xe6e6ec;
const SILVER_200: u32 = 0xdfe3ee;
const SILVER_300: u32 = 0xc8cddb;
const SILVER_400: u32 = 0x9ba4ba;
const NOCTURNE_INK: u32 = 0x131724;
const NOCTURNE_MUTED: u32 = 0x4e566b;
const MIDNIGHT: u32 = 0x101524;
const COBALT_700: u32 = 0x1c3899;
const COBALT_800: u32 = 0x142a78;
const COBALT_TINT: u32 = 0xdce4f7;
const GOLD_200: u32 = 0xf4e8c4;
const GOLD_300: u32 = 0xdec68c;
const GOLD_500: u32 = 0x8d774c;
const GOLD_600: u32 = 0xb08a3e;
const CRIMSON_300: u32 = 0xf0858f;
const CRIMSON_600: u32 = 0xb43240;
const CRIMSON_700: u32 = 0x942430;
const VERDIGRIS_600: u32 = 0x2b6e56;
const AMBER_GOLD: u32 = 0x996617;

/// 白银之城档案主题：冷银石膏档案纸面、午夜靛蓝壳体、皇家钴蓝主强调与古铜香槟金焦点。
pub fn definition() -> ThemeDefinition {
    let categories = [
        ("侦探", [0xdde1f0, 0x6f57b8, 0x2f54bd, 0xe8d5a3]),
        ("阿芙", [0xf095a8, 0xc8524b, 0xf2e4d8, 0x6e554d]),
        ("厄什栗", [0xf2c985, 0xd47d42, 0xf7efe0, 0x5c73a6]),
        ("灰姑娘", [0xf2964b, 0xc94238, 0xf7d794, 0x6a5a6e]),
    ]
    .into_iter()
    .map(|(name, palette)| {
        (
            name,
            CategoryPaint::Cycle(palette.map(|hex| rgb(hex).into())),
        )
    })
    .collect();

    ThemeDefinition {
        id: ID,
        colors: Colors {
            canvas: rgb(SILVER_100).into(),
            page: rgba((SILVER_100 << 8) | 0x66).into(),
            inverse_surface: Hsla::from(rgb(MIDNIGHT)).opacity(0.82),
            inverse_text_muted: rgb(0xa3abc0).into(),
            inverse_text_subtle: rgb(0x838ca3).into(),
            inverse_danger: rgb(CRIMSON_300).into(),
            inverse_separator: rgb(0x28324a).into(),
            inverse_header_rule: rgb(0x596480).into(),
            surface: rgb(SILVER_50).into(),
            inverse: rgb(MIDNIGHT).into(),
            text: rgb(NOCTURNE_INK).into(),
            text_muted: rgb(NOCTURNE_MUTED).into(),
            rule: rgb(SILVER_300).into(),
            border: rgb(SILVER_400).into(),
            input: rgb(0x3a4359).into(),
            focus: rgb(GOLD_600).into(),
            accent: rgb(COBALT_700).into(),
            accent_hover: rgb(0x2849b8).into(),
            accent_pressed: rgb(COBALT_800).into(),
            on_accent: rgb(SILVER_50).into(),
            highlight: rgb(COBALT_TINT).into(),
            on_highlight: rgb(0x112283).into(),
            muted: rgb(0xdcdfe8).into(),
            selection: Hsla::from(rgb(COBALT_700)).opacity(0.24),
            surface_hover: rgb(SILVER_200).into(),
            surface_pressed: rgb(0xced5e6).into(),
            danger: rgb(CRIMSON_600).into(),
            danger_hover: rgb(0xc73c4b).into(),
            danger_pressed: rgb(CRIMSON_700).into(),
            success: rgb(VERDIGRIS_600).into(),
            warning: rgb(AMBER_GOLD).into(),
            help: rgb(0x555d73).into(),
            inverse_hover: rgb(0x1f2a45).into(),
            inverse_panel: rgb(0x141a2b).into(),
            inverse_header: rgb(0x1b2338).into(),
            inverse_footer: rgb(0x0f1422).into(),
            inverse_rule: rgb(0x2e3852).into(),
            inverse_footer_rule: rgb(0x273047).into(),
            inverse_warning: rgb(0xe5c171).into(),
            inverse_border: rgb(GOLD_500).into(),
            inverse_track: Hsla::from(rgb(SILVER_100)).opacity(0.24),
            switch_track: Hsla::from(rgb(NOCTURNE_INK)).opacity(0.22),
            switch_thumb: rgb(0xf7f3e4).into(),
            background_mask: Hsla::from(rgb(MIDNIGHT)).opacity(0.48),
            overlay: Hsla::from(rgb(0x090c17)).opacity(0.76),
            inverse_brand_rule: rgb(0x3e4966).into(),
            inverse_navigation_hover: rgb(0x222e4c).into(),
            drop_overlay: Hsla::from(rgb(0x0a0e1a)).opacity(0.72),
            illustration: Hsla::from(rgb(0x6d768f)).opacity(0.26),
            surface_translucent: Hsla::from(rgb(SILVER_50)).opacity(0.72),
            syntax_comment: rgb(0x626b82).into(),
            syntax_keyword: rgb(COBALT_700).into(),
            syntax_property: rgb(0x8a651d).into(),
            syntax_string: rgb(0x25664e).into(),
            syntax_function: rgb(0x5c3e99).into(),
            syntax_number: rgb(0x9e3547).into(),
            inverse_surface_muted: rgb(0x1f273d).into(),
            inverse_body: rgb(0xd5dae8).into(),
            inverse_link: rgb(0x92b2ff).into(),
            inverse_emphasis: rgb(GOLD_300).into(),
            inverse_badge: rgb(0x26314c).into(),
            inverse_alert: rgb(0x3d2129).into(),
            inverse_media: rgb(0x0b0f1a).into(),
            lightbox: rgb(0x080b14).into(),
            row: Hsla::from(rgb(SILVER_50)).opacity(0.66),
            row_hover: Hsla::from(rgb(0xe3e7f4)).opacity(0.88),
            row_selected: Hsla::from(rgb(0xd4def7)).opacity(0.92),
            card_border: rgb(0x7c6d4c).into(),
            icon_border: rgb(0x5d667d).into(),
            inverse_panel_border: rgb(0x5d5a66).into(),
            inverse_accent: rgb(0x5980eb).into(),
            inverse_heading: rgb(GOLD_200).into(),
            inverse_success: rgb(0x6bc79f).into(),
            inverse_subtle_hover: Hsla::from(rgb(GOLD_200)).opacity(0.09),
            inverse_control_hover: Hsla::from(rgb(GOLD_200)).opacity(0.18),
            drawer_overlay: rgba(0x080c1758).into(),
            placeholder_icon: rgb(0x7f889e).into(),
        },
        typography: Typography {
            family: "Microsoft YaHei UI",
            mono_family: "Consolas",
            base: px(4.0 * UNIT),
            body: px(LARGE),
            caption: px(3.0 * UNIT),
            heading: px(7.0 * UNIT),
            dialog_heading: px(6.0 * UNIT),
            badge: px(2.5 * UNIT),
            hint: px(11.),
            label: px(13.),
            emphasis: px(15.),
            subtitle: px(17.),
            section_heading: px(4.5 * UNIT),
            empty_heading: px(19.),
            article_heading: px(5.5 * UNIT),
            preview_heading: px(6.5 * UNIT),
            metric: px(25.),
            compact_metric: px(20.),
            metric_line: px(32.),
            compact_metric_line: px(26.),
            detail_heading_line: px(36.),
            compact_detail_heading_line: px(29.),
            wordmark: px(7.5 * UNIT),
            display: px(10. * UNIT),
            hint_line: px(17.),
            caption_line: px(4.5 * UNIT),
            label_line: px(21.),
            empty_line: px(5.5 * UNIT),
            subheading_line: px(23.),
            section_line: px(6. * UNIT),
            body_line: px(25.),
            article_subtitle_line: px(27.),
            article_heading_line: px(31.),
            heading_line: px(34.),
            display_line: px(11. * UNIT),
            medium: FontWeight::MEDIUM,
            semibold: FontWeight::SEMIBOLD,
            bold: FontWeight::BOLD,
            extrabold: FontWeight::EXTRA_BOLD,
            black: FontWeight::BLACK,
            mono: px(13.0),
            editor_line: px(13.0 * 1.65),
            line_height: px(5.0 * UNIT),
        },
        dimensions: Dimensions {
            gap: px(MEDIUM),
            compact_gap: px(UNIT),
            small_gap: px(SMALL),
            inline_gap: px(9.),
            control_gap: px(2.5 * UNIT),
            block_gap: px(3. * UNIT),
            section_gap: px(4.5 * UNIT),
            group_gap: px(5.5 * UNIT),
            field_gap: px(27.),
            badge_radius: px(UNIT),
            row_radius: px(5.),
            padding: px(LARGE),
            control_height: px(9.0 * UNIT),
            navigation_height: px(12.0 * UNIT),
            navigation_icon: px(5.0 * UNIT),
            avatar: px(9.0 * UNIT - HAIRLINE),
            icon: px(15.0),
            switch_width: px(9.0 * UNIT),
            switch_height: px(5.0 * UNIT),
            check_size: px(4.0 * UNIT),
            row_check_size: px(5.5 * UNIT),
            control_radius: px(SMALL),
            panel_radius: px(MEDIUM),
            dialog_radius: px(3.0 * UNIT),
            dialog_padding: px(7.5 * UNIT),
            toast_width: px(90.0 * UNIT),
            progress_height: px(UNIT),
            progress_compact: px(3. * HAIRLINE),
            border: px(HAIRLINE),
        },
        elevation: Elevation {
            disabled_opacity: 0.5,
            inverse_disabled_opacity: 0.45,
            busy_opacity: 0.6,
            menu_shadow: Hsla::from(rgb(MIDNIGHT)).opacity(0.18),
            overlay_shadow: [
                BoxShadow::new(px(0.), px(20.), Hsla::from(rgb(MIDNIGHT)).opacity(0.16))
                    .blur_radius(px(28.))
                    .spread_radius(px(-5.)),
                BoxShadow::new(px(0.), px(8.), Hsla::from(rgb(MIDNIGHT)).opacity(0.10))
                    .blur_radius(px(10.))
                    .spread_radius(px(-4.)),
            ],
        },
        motion: {
            let exit = Motion::new(180, Easing::EaseIn);
            let hover = Motion::new(160, Easing::CssEaseOut);
            let slide = Motion::new(260, Easing::Standard);
            let enter = Motion::new(400, Easing::Standard);
            let appear = Motion::new(160, Easing::Standard);
            MotionTokens {
                hover,
                press: Motion::new(80, Easing::CssEaseOut),
                slide,
                enter,
                appear,
                chrome: Motion::new(280, Easing::Ease),
                mask: Motion::new(420, Easing::Ease),
                progress: Motion::new(160, Easing::Linear),
                sweep: Motion::new(1600, Easing::SineInOut),
                shell: Motion::new(400, Easing::CssEaseOut),
                tint: Motion::new(260, Easing::CssEaseOut),
                reorder: Motion::new(280, Easing::Standard),
                accent_pop: Motion::new(320, Easing::Emphasized),
                media_hover: Motion::new(200, Easing::Ease),
                toolbar: PresenceMotion {
                    enter: hover,
                    exit: Motion::new(150, Easing::EaseIn),
                },
                tooltip: PresenceMotion {
                    enter: appear,
                    exit: Motion::new(110, Easing::EaseIn),
                },
                panel: PresenceMotion { enter: slide, exit },
                toast: PresenceMotion {
                    enter,
                    exit: Motion::new(260, Easing::EaseIn),
                },
                overlay: PresenceMotion { enter: hover, exit },
                dialog: PresenceMotion {
                    enter: Motion::new(320, Easing::Standard),
                    exit,
                },
                scrim: PresenceMotion {
                    enter: Motion::new(200, Easing::CssEaseOut),
                    exit,
                },
                drawer: PresenceMotion {
                    enter: Motion::new(210, Easing::SlideIn),
                    exit: Motion::new(170, Easing::SlideOut),
                },
                bar: PresenceMotion {
                    enter: Motion::new(320, Easing::Emphasized),
                    exit,
                },
                popover: PresenceMotion {
                    enter: Motion::new(220, Easing::Standard),
                    exit: Motion::new(140, Easing::EaseIn),
                },
                stagger: Stagger {
                    item: Motion::new(320, Easing::Standard),
                    step: Duration::from_millis(28),
                    max_delay: Duration::from_millis(84),
                    limit: 6,
                },
                refresh: Duration::from_millis(480),
                ambient: Duration::from_secs(44),
                fast: Motion::new(160, Easing::EaseOut),
                normal: Motion::new(280, Easing::EaseOut),
                slow: Motion::new(420, Easing::EaseOut),
                theme: Motion::new(560, Easing::EaseInOut),
                background: Motion::new(960, Easing::EaseInOut),
                ripple: Motion::new(680, Easing::EaseOut),
                cycle: Duration::from_secs(7),
                spin: Duration::from_secs(1),
            }
        },
        primary_button: ButtonOverride::default(),
        categories,
    }
}
