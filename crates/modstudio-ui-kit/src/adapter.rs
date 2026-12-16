use crate::theme::ResolvedTheme;
use gpui::App;
use gpui::component::theme::Theme;

pub(crate) fn sync(theme: &ResolvedTheme, update_layout: bool, cx: &mut App) {
    Theme::update(cx, |kit| {
        if update_layout {
            kit.font_family = theme.typography.family.into();
            kit.mono_font_family = theme.typography.mono_family.into();
            kit.font_size = theme.typography.base;
            kit.mono_font_size = theme.typography.mono;
            kit.radius = theme.dimensions.control_radius;
            kit.radius_lg = theme.dimensions.panel_radius;
        }

        let c = &mut kit.colors;
        let s = theme.colors;
        let button = theme.components.primary_button;
        c.background = s.canvas;
        c.foreground = s.text;
        c.border = s.border;
        c.input = s.input;
        c.ring = s.focus;
        c.accent = s.highlight;
        c.accent_foreground = s.on_highlight;
        c.muted = s.muted;
        c.muted_foreground = s.text_muted;
        c.selection = s.selection;
        c.primary = s.accent;
        c.primary_hover = s.accent_hover;
        c.primary_active = s.accent_pressed;
        c.primary_foreground = s.on_accent;
        c.button_primary = button.background;
        c.button_primary_hover = s.accent_hover;
        c.button_primary_active = s.accent_pressed;
        c.button_primary_foreground = button.foreground;
        c.secondary = s.surface;
        c.secondary_hover = s.surface_hover;
        c.secondary_active = s.surface_pressed;
        c.secondary_foreground = s.text;
        c.button = s.surface;
        c.button_hover = s.surface_hover;
        c.button_active = s.surface_pressed;
        c.button_foreground = s.text;
        c.button_secondary = s.surface;
        c.button_secondary_hover = s.surface_hover;
        c.button_secondary_active = s.surface_pressed;
        c.button_secondary_foreground = s.text;
        c.danger = s.danger;
        c.danger_hover = s.danger_hover;
        c.danger_active = s.danger_pressed;
        c.danger_foreground = s.on_accent;
        c.button_danger = s.danger;
        c.button_danger_hover = s.danger_hover;
        c.button_danger_active = s.danger_pressed;
        c.button_danger_foreground = s.on_accent;
        c.success = s.success;
        c.success_foreground = s.on_accent;
        c.warning = s.warning;
        c.warning_foreground = s.on_accent;
        c.popover = s.surface;
        c.popover_foreground = s.text;
        c.switch = s.switch_track;
        c.switch_thumb = s.switch_thumb;
    });
}
