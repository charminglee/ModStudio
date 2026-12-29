use std::rc::Rc;
use std::time::Duration;

use nyui::components::HighlightPaint;
use nyui::gpui::{BoxShadow, Hsla, px, rgb, rgba};
use nyui::theme::{ThemeBuilder, ThemeDefinition};
use nyui::tokens::Elevation;

use super::tokens::{DIMENSIONS, TYPOGRAPHY};
use super::{Colors, MotionTokens, ResolvedTheme};
use crate::motion::{Easing, Motion, PresenceMotion, Stagger};

const SILVER_50: u32 = 0xF6F7FB;
const SILVER_100: u32 = 0xE6E6EC;
const SILVER_200: u32 = 0xDFE3EE;
const SILVER_300: u32 = 0xC8CDDB;
const SILVER_400: u32 = 0x9BA4BA;
const NOCTURNE_INK: u32 = 0x131724;
const NOCTURNE_MUTED: u32 = 0x4E566B;
const MIDNIGHT: u32 = 0x101524;
const COBALT_700: u32 = 0x1C3899;
const COBALT_800: u32 = 0x142A78;
const COBALT_TINT: u32 = 0xDCE4F7;
const GOLD_200: u32 = 0xF4E8C4;
const GOLD_300: u32 = 0xDEC68C;
const GOLD_500: u32 = 0x8D774C;
const GOLD_600: u32 = 0xB08A3E;
const CRIMSON_300: u32 = 0xF0858F;
const CRIMSON_600: u32 = 0xB43240;
const CRIMSON_700: u32 = 0x942430;
const VERDIGRIS_600: u32 = 0x2B6E56;
const AMBER_GOLD: u32 = 0x996617;

pub fn definition() -> ThemeDefinition {
    let categories = [
        ("侦探", [0xDDE1F0, 0x6F57B8, 0x2F54BD, 0xE8D5A3]),
        ("阿芙", [0xF095A8, 0xC8524B, 0xF2E4D8, 0x6E554D]),
        ("厄什栗", [0xF2C985, 0xD47D42, 0xF7EFE0, 0x5C73A6]),
        ("灰姑娘", [0xF2964B, 0xC94238, 0xF7D794, 0x6A5A6E]),
    ]
    .into_iter()
    .map(|(name, palette)| (name, HighlightPaint::Cycle(palette.map(|hex| rgb(hex).into()))))
    .collect();

    ResolvedTheme {
        colors:       Colors {
            canvas: rgb(SILVER_100).into(),
            page: rgba((SILVER_100 << 8) | 0x66).into(),
            inverse_surface: Hsla::from(rgb(MIDNIGHT)).opacity(0.82),
            inverse_text_muted: rgb(0xA3ABC0).into(),
            inverse_text_subtle: rgb(0x838CA3).into(),
            inverse_danger: rgb(CRIMSON_300).into(),
            inverse_separator: rgb(0x28324A).into(),
            inverse_header_rule: rgb(0x596480).into(),
            surface: rgb(SILVER_50).into(),
            inverse: rgb(MIDNIGHT).into(),
            text: rgb(NOCTURNE_INK).into(),
            text_muted: rgb(NOCTURNE_MUTED).into(),
            rule: rgb(SILVER_300).into(),
            border: rgb(SILVER_400).into(),
            input: rgb(0x3A4359).into(),
            focus: rgb(GOLD_600).into(),
            accent: rgb(COBALT_700).into(),
            accent_hover: rgb(0x2849B8).into(),
            accent_pressed: rgb(COBALT_800).into(),
            on_accent: rgb(SILVER_50).into(),
            highlight: rgb(COBALT_TINT).into(),
            on_highlight: rgb(0x112283).into(),
            muted: rgb(0xDCDFE8).into(),
            selection: Hsla::from(rgb(COBALT_700)).opacity(0.24),
            surface_hover: rgb(SILVER_200).into(),
            surface_pressed: rgb(0xCED5E6).into(),
            danger: rgb(CRIMSON_600).into(),
            danger_hover: rgb(0xC73C4B).into(),
            danger_pressed: rgb(CRIMSON_700).into(),
            success: rgb(VERDIGRIS_600).into(),
            warning: rgb(AMBER_GOLD).into(),
            help: rgb(0x555D73).into(),
            inverse_hover: rgb(0x1F2A45).into(),
            inverse_panel: rgb(0x141A2B).into(),
            inverse_header: rgb(0x1B2338).into(),
            inverse_footer: rgb(0x0F1422).into(),
            inverse_rule: rgb(0x2E3852).into(),
            inverse_footer_rule: rgb(0x273047).into(),
            inverse_warning: rgb(0xE5C171).into(),
            inverse_border: rgb(GOLD_500).into(),
            inverse_track: Hsla::from(rgb(SILVER_100)).opacity(0.24),
            switch_track: Hsla::from(rgb(NOCTURNE_INK)).opacity(0.22),
            switch_thumb: rgb(0xF7F3E4).into(),
            background_mask: Hsla::from(rgb(MIDNIGHT)).opacity(0.48),
            overlay: Hsla::from(rgb(0x090C17)).opacity(0.76),
            inverse_brand_rule: rgb(0x3E4966).into(),
            inverse_navigation_hover: rgb(0x222E4C).into(),
            drop_overlay: Hsla::from(rgb(0x0A0E1A)).opacity(0.72),
            illustration: Hsla::from(rgb(0x6D768F)).opacity(0.26),
            surface_translucent: Hsla::from(rgb(SILVER_50)).opacity(0.72),
            syntax_comment: rgb(0x626B82).into(),
            syntax_keyword: rgb(COBALT_700).into(),
            syntax_property: rgb(0x8A651D).into(),
            syntax_string: rgb(0x25664E).into(),
            syntax_function: rgb(0x5C3E99).into(),
            syntax_number: rgb(0x9E3547).into(),
            inverse_surface_muted: rgb(0x1F273D).into(),
            inverse_body: rgb(0xD5DAE8).into(),
            inverse_link: rgb(0x92B2FF).into(),
            inverse_emphasis: rgb(GOLD_300).into(),
            inverse_badge: rgb(0x26314C).into(),
            inverse_alert: rgb(0x3D2129).into(),
            inverse_media: rgb(0x0B0F1A).into(),
            lightbox: rgb(0x080B14).into(),
            row: Hsla::from(rgb(SILVER_50)).opacity(0.66),
            row_hover: Hsla::from(rgb(0xE3E7F4)).opacity(0.88),
            row_selected: Hsla::from(rgb(0xD4DEF7)).opacity(0.92),
            card_border: rgb(0x7C6D4C).into(),
            icon_border: rgb(0x5D667D).into(),
            inverse_panel_border: rgb(0x5D5A66).into(),
            inverse_accent: rgb(0x5980EB).into(),
            inverse_heading: rgb(GOLD_200).into(),
            inverse_success: rgb(0x6BC79F).into(),
            inverse_subtle_hover: Hsla::from(rgb(GOLD_200)).opacity(0.09),
            inverse_control_hover: Hsla::from(rgb(GOLD_200)).opacity(0.18),
            drawer_overlay: rgba(0x080C1758).into(),
            placeholder_icon: rgb(0x7F889E).into(),
        },
        typography:   TYPOGRAPHY,
        dimensions:   DIMENSIONS,
        busy_opacity: 0.6,
        elevation:    Elevation {
            disabled_opacity: 0.5,
            inverse_disabled_opacity: 0.45,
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
        motion:       {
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
                sweep: Duration::from_millis(1600),
                shell: Motion::new(400, Easing::CssEaseOut),
                tint: Motion::new(260, Easing::CssEaseOut),
                reorder: Motion::new(280, Easing::Standard),
                accent_pop: Motion::new(320, Easing::Emphasized),
                media_hover: Motion::new(200, Easing::Ease),
                toolbar: PresenceMotion {
                    enter: hover,
                    exit:  Motion::new(150, Easing::EaseIn),
                },
                tooltip: PresenceMotion {
                    enter: appear,
                    exit:  Motion::new(110, Easing::EaseIn),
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
                    exit:  Motion::new(170, Easing::SlideOut),
                },
                bar: PresenceMotion {
                    enter: Motion::new(320, Easing::Emphasized),
                    exit,
                },
                popover: PresenceMotion {
                    enter: Motion::new(220, Easing::Standard),
                    exit:  Motion::new(140, Easing::EaseIn),
                },
                stagger: Stagger {
                    item:      Motion::new(320, Easing::Standard),
                    step:      Duration::from_millis(28),
                    max_delay: Duration::from_millis(84),
                    limit:     6,
                },
                refresh: Duration::from_millis(480),
                ambient: Duration::from_secs(44),
                fast: Motion::new(160, Easing::EaseOut),
                normal: Motion::new(280, Easing::EaseOut),
                slow: Motion::new(420, Easing::EaseOut),
                theme: Motion::new(500, Easing::EaseInOut),
                background: Motion::new(960, Easing::EaseInOut),
                ripple: Motion::new(680, Easing::EaseOut),
                cycle: Duration::from_secs(7),
                spin: Duration::from_secs(1),
            }
        },
        categories:   Rc::new(categories),
    }
    .build(ThemeBuilder::light("SP"))
}
