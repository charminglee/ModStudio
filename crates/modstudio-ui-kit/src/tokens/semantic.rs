use crate::motion::{Motion, PresenceMotion, Stagger, mix, mix_color};
use gpui::{BoxShadow, FontWeight, Hsla, Pixels};
use std::time::Duration;

// 新增语义色时同步纳入过渡，避免遗漏某个通道。
macro_rules! semantic_colors {
    ($($name:ident),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq)]
        #[cfg_attr(test, derive(Default))]
        pub struct Colors {
            $(pub $name: Hsla,)+
        }

        impl Colors {
            pub(crate) fn blend(self, target: Self, t: f32) -> Self {
                Self { $($name: mix_color(self.$name, target.$name, t),)+ }
            }
        }
    };
}

semantic_colors!(
    canvas,
    page,
    inverse_surface,
    inverse_text_muted,
    inverse_text_subtle,
    inverse_danger,
    inverse_separator,
    inverse_header_rule,
    surface,
    inverse,
    text,
    text_muted,
    rule,
    border,
    input,
    focus,
    accent,
    accent_hover,
    accent_pressed,
    on_accent,
    highlight,
    on_highlight,
    muted,
    selection,
    surface_hover,
    surface_pressed,
    danger,
    danger_hover,
    danger_pressed,
    success,
    warning,
    help,
    inverse_hover,
    inverse_panel,
    inverse_header,
    inverse_footer,
    inverse_rule,
    inverse_footer_rule,
    inverse_warning,
    inverse_border,
    inverse_track,
    switch_track,
    switch_thumb,
    background_mask,
    overlay,
    row,
    row_hover,
    row_selected,
    card_border,
    icon_border,
    inverse_panel_border,
    inverse_accent,
    inverse_heading,
    inverse_success,
    inverse_subtle_hover,
    inverse_control_hover,
    drawer_overlay,
    placeholder_icon,
    inverse_surface_muted,
    inverse_body,
    inverse_link,
    inverse_emphasis,
    inverse_badge,
    inverse_alert,
    inverse_media,
    lightbox,
    surface_translucent,
    syntax_comment,
    syntax_keyword,
    syntax_property,
    syntax_string,
    syntax_function,
    syntax_number,
    inverse_brand_rule,
    inverse_navigation_hover,
    drop_overlay,
    illustration,
);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Typography {
    pub family: &'static str,
    pub mono_family: &'static str,
    pub base: Pixels,
    pub body: Pixels,
    pub caption: Pixels,
    pub heading: Pixels,
    pub dialog_heading: Pixels,
    pub badge: Pixels,
    pub hint: Pixels,
    pub label: Pixels,
    pub emphasis: Pixels,
    pub subtitle: Pixels,
    pub section_heading: Pixels,
    pub empty_heading: Pixels,
    pub article_heading: Pixels,
    pub preview_heading: Pixels,
    pub metric: Pixels,
    pub compact_metric: Pixels,
    pub metric_line: Pixels,
    pub compact_metric_line: Pixels,
    pub detail_heading_line: Pixels,
    pub compact_detail_heading_line: Pixels,
    pub wordmark: Pixels,
    pub display: Pixels,
    pub hint_line: Pixels,
    pub caption_line: Pixels,
    pub label_line: Pixels,
    pub empty_line: Pixels,
    pub subheading_line: Pixels,
    pub section_line: Pixels,
    pub body_line: Pixels,
    pub article_subtitle_line: Pixels,
    pub article_heading_line: Pixels,
    pub heading_line: Pixels,
    pub display_line: Pixels,
    pub medium: FontWeight,
    pub semibold: FontWeight,
    pub bold: FontWeight,
    pub extrabold: FontWeight,
    pub black: FontWeight,
    pub mono: Pixels,
    pub editor_line: Pixels,
    pub line_height: Pixels,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dimensions {
    pub gap: Pixels,
    pub compact_gap: Pixels,
    pub small_gap: Pixels,
    pub inline_gap: Pixels,
    pub control_gap: Pixels,
    pub block_gap: Pixels,
    pub section_gap: Pixels,
    pub group_gap: Pixels,
    pub field_gap: Pixels,
    pub badge_radius: Pixels,
    pub row_radius: Pixels,
    pub padding: Pixels,
    pub control_height: Pixels,
    pub navigation_height: Pixels,
    pub navigation_icon: Pixels,
    pub avatar: Pixels,
    pub icon: Pixels,
    pub switch_width: Pixels,
    pub switch_height: Pixels,
    pub check_size: Pixels,
    pub row_check_size: Pixels,
    pub control_radius: Pixels,
    pub panel_radius: Pixels,
    pub dialog_radius: Pixels,
    pub dialog_padding: Pixels,
    pub toast_width: Pixels,
    pub progress_height: Pixels,
    pub progress_compact: Pixels,
    pub border: Pixels,
}

impl Dimensions {
    pub fn focus_ring(self, color: Hsla) -> Vec<gpui::BoxShadow> {
        vec![
            gpui::BoxShadow::new(gpui::px(0.0), gpui::px(0.0), color)
                .spread_radius(self.border * 2.0),
        ]
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Elevation {
    pub disabled_opacity: f32,
    pub inverse_disabled_opacity: f32,
    pub busy_opacity: f32,
    pub menu_shadow: Hsla,
    pub overlay_shadow: [BoxShadow; 2],
}

impl Elevation {
    pub(crate) fn blend(&self, target: &Self, t: f32) -> Self {
        Self {
            disabled_opacity: mix(self.disabled_opacity, target.disabled_opacity, t),
            inverse_disabled_opacity: mix(
                self.inverse_disabled_opacity,
                target.inverse_disabled_opacity,
                t,
            ),
            busy_opacity: mix(self.busy_opacity, target.busy_opacity, t),
            menu_shadow: mix_color(self.menu_shadow, target.menu_shadow, t),
            overlay_shadow: std::array::from_fn(|i| {
                let from = &self.overlay_shadow[i];
                let to = &target.overlay_shadow[i];
                let lerp = |a: Pixels, b: Pixels| a + (b - a) * t;
                BoxShadow {
                    color: mix_color(from.color, to.color, t),
                    offset: gpui::point(
                        lerp(from.offset.x, to.offset.x),
                        lerp(from.offset.y, to.offset.y),
                    ),
                    blur_radius: lerp(from.blur_radius, to.blur_radius),
                    spread_radius: lerp(from.spread_radius, to.spread_radius),
                    inset: from.inset,
                }
            }),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MotionTokens {
    pub fast: Motion,
    pub normal: Motion,
    pub slow: Motion,
    pub hover: Motion,
    pub press: Motion,
    pub slide: Motion,
    pub enter: Motion,
    pub appear: Motion,
    pub chrome: Motion,
    pub mask: Motion,
    pub progress: Motion,
    pub sweep: Motion,
    pub shell: Motion,
    pub tint: Motion,
    pub reorder: Motion,
    pub accent_pop: Motion,
    pub media_hover: Motion,
    pub toolbar: PresenceMotion,
    pub tooltip: PresenceMotion,
    pub panel: PresenceMotion,
    pub toast: PresenceMotion,
    pub overlay: PresenceMotion,
    pub dialog: PresenceMotion,
    pub scrim: PresenceMotion,
    pub drawer: PresenceMotion,
    pub bar: PresenceMotion,
    pub popover: PresenceMotion,
    pub stagger: Stagger,
    pub refresh: Duration,
    pub ambient: Duration,
    pub theme: Motion,
    pub background: Motion,
    pub ripple: Motion,
    pub cycle: Duration,
    pub spin: Duration,
}
