use std::time::Duration;

use gpui::{px, rgb, rgba};

use super::{ThemeDefinition, ThemeId};
use crate::motion::{Easing, Motion};
use crate::tokens::{
    ButtonOverride, CategoryPaint, Colors, Dimensions, Elevation, MotionTokens, Typography,
    primitive::*,
};

pub const NTE: ThemeId = ThemeId("NTE");

pub fn nte() -> ThemeDefinition {
    let categories = [
        ("娜娜莉", [0xf56b85, 0xbf254c, 0xfff1e4, 0xa298a7]),
        ("九原", [0x9789ec, 0x645b7a, 0xf0d8cf, 0x8b879b]),
        ("薄荷", [0x62d5e1, 0x1e8faa, 0x89feff, 0xd8aeb8]),
        ("伊洛伊", [0x71d6b7, 0x65938c, 0xbcdbc7, 0xa8727f]),
        ("安魂曲", [0xdc76aa, 0xad0b39, 0xd8d3eb, 0x917686]),
        ("主角", [0xc3c1cc, 0x7a7283, 0xe5e5ea, 0x9a98a7]),
        ("哈尼娅", [0xda65ac, 0xbf4b8f, 0xf597d8, 0xd0c0bf]),
        ("哈索尔", [0xf5e2d9, 0x908e8f, 0xdfdee0, 0xb0b2b7]),
        ("小吱", [0xc27a98, 0xa9637f, 0xe3aec0, 0x8f92a1]),
        ("早雾", [0x97b4ce, 0xbd3436, 0xfdece2, 0xc6c1cb]),
        ("明音凛", [0xd8967a, 0x8c8897, 0xfcdfbb, 0xc0896f]),
        ("曳尔沐", [0x8793b5, 0x726f8c, 0xd8deee, 0xf4e0da]),
        ("残虹", [0xc1c7dc, 0x8489a1, 0xf8e6e2, 0x7f7983]),
        ("法帝娅", [0x987cc2, 0x7d1240, 0xe6d5e0, 0x7152a4]),
        ("浔", [0xc57578, 0x8d7779, 0xf6e3df, 0xd2a5aa]),
        ("海月", [0xea84ad, 0x5d67aa, 0xffdce6, 0x89577e]),
        ("灵可", [0x7ecabe, 0xc774aa, 0xf0c3e0, 0x76a4ac]),
        ("真红", [0xdc5b9a, 0x575b7c, 0xf6dcdd, 0x9d5582]),
        ("达芙蒂尔", [0x6d94d5, 0x254394, 0xa1cbee, 0xe0d1d4]),
        ("黑羽", [0xdcb55d, 0x697c8a, 0xf0d4bd, 0x9d7326]),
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
        id: NTE,
        colors: Colors {
            canvas: rgb(PAPER).into(),
            page: rgba((PAPER << 8) | 0x66).into(),
            inverse_surface: rgba((INK << 8) | 0xa6).into(),
            inverse_text_muted: rgb(0xc2b9aa).into(),
            inverse_text_subtle: rgb(0xb3aa9c).into(),
            inverse_danger: rgb(0xff9a88).into(),
            inverse_separator: rgb(0x554f44).into(),
            inverse_header_rule: rgb(0x867d6e).into(),
            surface: rgb(CREAM).into(),
            inverse: rgb(INK).into(),
            text: rgb(INK).into(),
            text_muted: rgb(UMBER).into(),
            rule: rgb(SAND_400).into(),
            border: rgb(SAND_500).into(),
            input: rgb(CHARCOAL).into(),
            focus: rgb(RED_500).into(),
            accent: rgb(RED_500).into(),
            accent_hover: rgba((RED_500 << 8) | 0xe6).into(),
            accent_pressed: rgb(RED_700).into(),
            on_accent: rgb(CREAM).into(),
            highlight: rgb(PEACH).into(),
            on_highlight: rgb(RED_900).into(),
            muted: rgb(SAND_100).into(),
            selection: rgba((RED_500 << 8) | 0x40).into(),
            surface_hover: rgb(SAND_200).into(),
            surface_pressed: rgb(SAND_300).into(),
            danger: rgb(RED_600).into(),
            danger_hover: rgba((RED_600 << 8) | 0xe6).into(),
            danger_pressed: rgb(RED_800).into(),
            success: rgb(JADE).into(),
            warning: rgb(AMBER).into(),
            help: rgb(0x514a42).into(),
            inverse_hover: rgb(0x35342f).into(),
            inverse_panel: rgb(0x272623).into(),
            inverse_header: rgb(0x302d28).into(),
            inverse_footer: rgb(0x24231f).into(),
            inverse_rule: rgb(0x59544c).into(),
            inverse_footer_rule: rgb(0x514b42).into(),
            inverse_warning: rgb(0xefbf69).into(),
            inverse_border: rgb(0x82796c).into(),
            inverse_track: gpui::Hsla::from(rgb(PAPER)).opacity(0.22),
            switch_track: rgba((INK << 8) | 0x26).into(),
            switch_thumb: rgb(WHITE).into(),
            background_mask: gpui::Hsla::from(rgb(INK)).opacity(0.5),
            overlay: rgba(0x11100ec7).into(),
        },
        typography: Typography {
            family: "Microsoft YaHei UI",
            mono_family: "Consolas",
            base: px(4.0 * UNIT),
            body: px(LARGE),
            caption: px(3.0 * UNIT),
            heading: px(7.0 * UNIT),
            dialog_heading: px(6.0 * UNIT),
            mono: px(13.0),
            line_height: px(5.0 * UNIT),
        },
        dimensions: Dimensions {
            gap: px(MEDIUM),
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
            border: px(HAIRLINE),
        },
        elevation: Elevation {
            disabled_opacity: 0.5,
            shadow_color: rgba((INK << 8) | 0x26).into(),
            shadow_offset: px(UNIT),
            shadow_blur: px(4.0 * UNIT),
        },
        motion: MotionTokens {
            fast: Motion::new(140, Easing::EaseOut),
            normal: Motion::new(240, Easing::EaseOut),
            slow: Motion::new(360, Easing::EaseOut),
            theme: Motion::new(500, Easing::EaseInOut),
            background: Motion::new(900, Easing::EaseInOut),
            ripple: Motion::new(620, Easing::EaseOut),
            cycle: Duration::from_secs(6),
            spin: Duration::from_secs(1),
        },
        primary_button: ButtonOverride::default(),
        categories,
    }
}
