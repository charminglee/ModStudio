use std::rc::Rc;
use std::time::Duration;

use nyui::components::HighlightPaint;
use nyui::gpui::{BoxShadow, Hsla, hsla, px, rgb, rgba};
use nyui::theme::{ThemeBuilder, ThemeDefinition};
use nyui::tokens::Elevation;

use super::tokens::{DIMENSIONS, TYPOGRAPHY};
use super::{Colors, MotionTokens, ResolvedTheme};
use crate::motion::{Easing, Motion, PresenceMotion, Stagger};

const PAPER: u32 = 0xF3EFE6;
const CREAM: u32 = 0xFFFCF6;
const WHITE: u32 = 0xFFFFFF;
const INK: u32 = 0x20201E;
const CHARCOAL: u32 = 0x3A3A37;
const UMBER: u32 = 0x655C50;
const SAND_100: u32 = 0xE7E2D8;
const SAND_200: u32 = 0xE7DFD1;
const SAND_300: u32 = 0xDAD0BF;
const SAND_400: u32 = 0xD4CCBF;
const SAND_500: u32 = 0xBDB5A7;
const PEACH: u32 = 0xF4E3DE;
const RED_500: u32 = 0xCE3E35;
const RED_600: u32 = 0xB93028;
const RED_700: u32 = 0xB3322A;
const RED_800: u32 = 0x9F2720;
const RED_900: u32 = 0x9B2720;
const JADE: u32 = 0x376552;
const AMBER: u32 = 0x9B5C0B;

pub fn definition() -> ThemeDefinition {
    let categories = [
        ("娜娜莉", [0xF56B85, 0xBF254C, 0xFFF1E4, 0xA298A7]),
        ("九原", [0x9789EC, 0x645B7A, 0xF0D8CF, 0x8B879B]),
        ("薄荷", [0x62D5E1, 0x1E8FAA, 0x89FEFF, 0xD8AEB8]),
        ("伊洛伊", [0x71D6B7, 0x65938C, 0xBCDBC7, 0xA8727F]),
        ("安魂曲", [0xDC76AA, 0xAD0B39, 0xD8D3EB, 0x917686]),
        ("主角", [0xC3C1CC, 0x7A7283, 0xE5E5EA, 0x9A98A7]),
        ("哈尼娅", [0xDA65AC, 0xBF4B8F, 0xF597D8, 0xD0C0BF]),
        ("哈索尔", [0xF5E2D9, 0x908E8F, 0xDFDEE0, 0xB0B2B7]),
        ("小吱", [0xC27A98, 0xA9637F, 0xE3AEC0, 0x8F92A1]),
        ("早雾", [0x97B4CE, 0xBD3436, 0xFDECE2, 0xC6C1CB]),
        ("明音凛", [0xD8967A, 0x8C8897, 0xFCDFBB, 0xC0896F]),
        ("曳尔沐", [0x8793B5, 0x726F8C, 0xD8DEEE, 0xF4E0DA]),
        ("残虹", [0xC1C7DC, 0x8489A1, 0xF8E6E2, 0x7F7983]),
        ("法帝娅", [0x987CC2, 0x7D1240, 0xE6D5E0, 0x7152A4]),
        ("浔", [0xC57578, 0x8D7779, 0xF6E3DF, 0xD2A5AA]),
        ("海月", [0xEA84AD, 0x5D67AA, 0xFFDCE6, 0x89577E]),
        ("灵可", [0x7ECABE, 0xC774AA, 0xF0C3E0, 0x76A4AC]),
        ("真红", [0xDC5B9A, 0x575B7C, 0xF6DCDD, 0x9D5582]),
        ("达芙蒂尔", [0x6D94D5, 0x254394, 0xA1CBEE, 0xE0D1D4]),
        ("黑羽", [0xDCB55D, 0x697C8A, 0xF0D4BD, 0x9D7326]),
    ]
    .into_iter()
    .map(|(name, palette)| (name, HighlightPaint::Cycle(palette.map(|hex| rgb(hex).into()))))
    .collect();

    ResolvedTheme {
        colors:       Colors {
            canvas: rgb(PAPER).into(),
            page: rgba((PAPER << 8) | 0x66).into(),
            inverse_surface: rgba((INK << 8) | 0xA6).into(),
            inverse_text_muted: rgb(0xC2B9AA).into(),
            inverse_text_subtle: rgb(0xB3AA9C).into(),
            inverse_danger: rgb(0xFF9A88).into(),
            inverse_separator: rgb(0x554F44).into(),
            inverse_header_rule: rgb(0x867D6E).into(),
            surface: rgb(CREAM).into(),
            inverse: rgb(INK).into(),
            text: rgb(INK).into(),
            text_muted: rgb(UMBER).into(),
            rule: rgb(SAND_400).into(),
            border: rgb(SAND_500).into(),
            input: rgb(CHARCOAL).into(),
            focus: rgb(RED_500).into(),
            accent: rgb(RED_500).into(),
            accent_hover: rgba((RED_500 << 8) | 0xE6).into(),
            accent_pressed: rgb(RED_700).into(),
            on_accent: rgb(CREAM).into(),
            highlight: rgb(PEACH).into(),
            on_highlight: rgb(RED_900).into(),
            muted: rgb(SAND_100).into(),
            selection: rgba((RED_500 << 8) | 0x40).into(),
            surface_hover: rgb(SAND_200).into(),
            surface_pressed: rgb(SAND_300).into(),
            danger: rgb(RED_600).into(),
            danger_hover: rgba((RED_600 << 8) | 0xE6).into(),
            danger_pressed: rgb(RED_800).into(),
            success: rgb(JADE).into(),
            warning: rgb(AMBER).into(),
            help: rgb(0x514A42).into(),
            inverse_hover: rgb(0x35342F).into(),
            inverse_panel: rgb(0x272623).into(),
            inverse_header: rgb(0x302D28).into(),
            inverse_footer: rgb(0x24231F).into(),
            inverse_rule: rgb(0x59544C).into(),
            inverse_footer_rule: rgb(0x514B42).into(),
            inverse_warning: rgb(0xEFBF69).into(),
            inverse_border: rgb(0x82796C).into(),
            inverse_track: Hsla::from(rgb(PAPER)).opacity(0.22),
            switch_track: rgba((INK << 8) | 0x26).into(),
            switch_thumb: rgb(WHITE).into(),
            background_mask: Hsla::from(rgb(INK)).opacity(0.5),
            overlay: rgba(0x11100EC7).into(),
            inverse_brand_rule: rgb(0x65635B).into(),
            inverse_navigation_hover: rgb(0x393832).into(),
            drop_overlay: Hsla::from(rgb(0x11100E)).opacity(0.72),
            illustration: Hsla::from(rgb(0x8B8376)).opacity(0.28),
            surface_translucent: rgba((CREAM << 8) | 0x99).into(),
            syntax_comment: rgb(0x625B51).into(),
            syntax_keyword: rgb(0x9C362C).into(),
            syntax_property: rgb(0x244E76).into(),
            syntax_string: rgb(0x316149).into(),
            syntax_function: rgb(0x6E417F).into(),
            syntax_number: rgb(0x79532E).into(),
            inverse_surface_muted: rgb(0x3A3935).into(),
            inverse_body: rgb(0xD5C8B4).into(),
            inverse_link: rgb(0xF1B197).into(),
            inverse_emphasis: rgb(0xD6A084).into(),
            inverse_badge: rgb(0x554335).into(),
            inverse_alert: rgb(0x402A24).into(),
            inverse_media: rgb(0x1D1C1A).into(),
            lightbox: rgb(0x121210).into(),
            row: rgba((CREAM << 8) | 0x66).into(),
            row_hover: rgba(0xF4EDE299).into(),
            row_selected: rgba((PEACH << 8) | 0x9E).into(),
            card_border: rgb(0x886B50).into(),
            icon_border: rgb(0x655F54).into(),
            inverse_panel_border: rgb(0x726C61).into(),
            inverse_accent: rgb(0xCE725A).into(),
            inverse_heading: rgb(0xF3E9DC).into(),
            inverse_success: rgb(0x7AC79B).into(),
            inverse_subtle_hover: rgba((WHITE << 8) | 0x0D).into(),
            inverse_control_hover: rgba((WHITE << 8) | 0x20).into(),
            drawer_overlay: rgba(0x00000047).into(),
            placeholder_icon: rgb(0x9A8D7A).into(),
        },
        typography:   TYPOGRAPHY,
        dimensions:   DIMENSIONS,
        busy_opacity: 0.6,
        elevation:    Elevation {
            disabled_opacity: 0.5,
            inverse_disabled_opacity: 0.45,
            menu_shadow: Hsla::from(rgb(INK)).opacity(0.135),
            overlay_shadow: [
                BoxShadow::new(px(0.), px(20.), hsla(0., 0., 0., 0.1))
                    .blur_radius(px(25.))
                    .spread_radius(px(-5.)),
                BoxShadow::new(px(0.), px(8.), hsla(0., 0., 0., 0.1))
                    .blur_radius(px(10.))
                    .spread_radius(px(-6.)),
            ],
        },
        motion:       {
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
                sweep: Duration::from_millis(1400),
                shell: Motion::new(360, Easing::CssEaseOut),
                tint: Motion::new(240, Easing::CssEaseOut),
                reorder: Motion::new(260, Easing::Standard),
                accent_pop: Motion::new(280, Easing::Emphasized),
                media_hover: Motion::new(180, Easing::Ease),
                toolbar: PresenceMotion {
                    enter: hover,
                    exit:  Motion::new(140, Easing::EaseIn),
                },
                tooltip: PresenceMotion {
                    enter: appear,
                    exit:  Motion::new(100, Easing::EaseIn),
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
                    exit:  Motion::new(150, Easing::SlideOut),
                },
                bar: PresenceMotion {
                    enter: Motion::new(300, Easing::Emphasized),
                    exit,
                },
                popover: PresenceMotion {
                    enter: Motion::new(200, Easing::Standard),
                    exit:  Motion::new(120, Easing::EaseIn),
                },
                stagger: Stagger {
                    item:      Motion::new(300, Easing::Standard),
                    step:      Duration::from_millis(24),
                    max_delay: Duration::from_millis(72),
                    limit:     6,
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
        categories:   Rc::new(categories),
    }
    .build(ThemeBuilder::light("NTE"))
}
