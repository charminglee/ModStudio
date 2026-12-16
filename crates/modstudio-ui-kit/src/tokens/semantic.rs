use crate::motion::{Motion, PresenceMotion, Stagger, mix, mix_color};
use gpui::{Hsla, Pixels};
use std::time::Duration;

// 新增语义色时同步纳入过渡，避免遗漏某个通道。
macro_rules! semantic_colors {
    ($($name:ident),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq)]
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
    pub mono: Pixels,
    pub line_height: Pixels,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dimensions {
    pub gap: Pixels,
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
    pub(crate) fn focus_ring(self, color: Hsla) -> Vec<gpui::BoxShadow> {
        vec![
            gpui::BoxShadow::new(gpui::px(0.0), gpui::px(0.0), color)
                .spread_radius(self.border * 2.0),
        ]
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Elevation {
    pub disabled_opacity: f32,
    pub shadow_color: Hsla,
    pub shadow_offset: Pixels,
    pub shadow_blur: Pixels,
}

impl Elevation {
    pub(crate) fn blend(self, target: Self, t: f32) -> Self {
        Self {
            disabled_opacity: mix(self.disabled_opacity, target.disabled_opacity, t),
            shadow_color: mix_color(self.shadow_color, target.shadow_color, t),
            shadow_offset: self.shadow_offset + (target.shadow_offset - self.shadow_offset) * t,
            shadow_blur: self.shadow_blur + (target.shadow_blur - self.shadow_blur) * t,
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
