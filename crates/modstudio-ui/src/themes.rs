use std::collections::BTreeMap;
use std::rc::Rc;

use nyui::components::HighlightPaint;
use nyui::gpui::App;
use nyui::motion::Interpolate;
use nyui::theme::{ThemeBuilder, ThemeDefinition, ThemeExtension, ThemeManager, ThemeRegistry};
use nyui::tokens::Elevation;

use crate::motion::{Easing, Motion};

mod tokens;

use tokens::Typography;
pub use tokens::{Colors, Dimensions, MotionTokens};

include!(concat!(env!("OUT_DIR"), "/themes.rs"));

pub const DEFAULT_THEME: &str = "NTE";

pub fn registry() -> ThemeRegistry {
    let mut registry = ThemeRegistry::default();
    for definition in DEFINITIONS {
        registry.register(definition()).expect("游戏主题注册失败");
    }
    registry
}

#[derive(Clone)]
struct ModStudioThemeExt(Rc<ResolvedTheme>);

#[derive(Clone)]
pub struct ResolvedTheme {
    pub colors:       Colors,
    pub typography:   Typography,
    pub dimensions:   Dimensions,
    pub elevation:    Elevation,
    pub busy_opacity: f32,
    pub motion:       MotionTokens,
    categories:       Rc<BTreeMap<&'static str, HighlightPaint>>,
}

impl ThemeExtension for ModStudioThemeExt {
    fn blend(&self, target: &Self, t: f32) -> Self {
        let (from, to) = (&self.0, &target.0);
        Self(Rc::new(ResolvedTheme {
            colors: from.colors.blend(to.colors, t),
            elevation: from.elevation.blend(&to.elevation, t),
            busy_opacity: from.busy_opacity.interpolate(&to.busy_opacity, t),
            ..(**from).clone()
        }))
    }
}

pub fn current(cx: &App) -> Rc<ResolvedTheme> {
    resolve(&ThemeManager::current(cx))
}

pub fn resolve(theme: &ThemeDefinition) -> Rc<ResolvedTheme> {
    theme
        .extension::<ModStudioThemeExt>()
        .expect("缺少游戏主题扩展")
        .0
        .clone()
}

impl ResolvedTheme {
    pub fn category(&self, name: &str) -> Option<HighlightPaint> {
        self.categories.get(name).copied()
    }

    fn build(self, builder: ThemeBuilder) -> ThemeDefinition {
        let c = self.colors;
        let ty = self.typography;
        let d = self.dimensions;
        let motion = self.motion;
        builder
            .accent(c.accent)
            .colors(|colors| {
                colors.canvas = c.canvas;
                colors.surface = c.surface;
                colors.surface_hover = c.surface_hover;
                colors.surface_pressed = c.surface_pressed;
                colors.surface_muted = c.muted;
                colors.scrim = c.overlay;
                colors.border = c.border;
                colors.rule = c.rule;
                colors.input_border = c.input;
                colors.focus = c.focus;
                colors.text = c.text;
                colors.text_muted = c.text_muted;
                colors.accent_hover = c.accent_hover;
                colors.accent_pressed = c.accent_pressed;
                colors.on_accent = c.on_accent;
                colors.highlight = c.highlight;
                colors.on_highlight = c.on_highlight;
                colors.selection = c.selection;
                colors.danger = c.danger;
                colors.danger_hover = c.danger_hover;
                colors.danger_pressed = c.danger_pressed;
                colors.on_danger = c.on_accent;
                colors.success = c.success;
                colors.warning = c.warning;
                colors.control_track = c.switch_track;
                colors.control_thumb = c.switch_thumb;
                colors.inverse_surface = c.inverse_panel;
                colors.inverse_header = c.inverse_header;
                colors.inverse_footer = c.inverse_footer;
                colors.inverse_hover = c.inverse_hover;
                colors.inverse_pressed = c.inverse_control_hover;
                colors.inverse_border = c.inverse_border;
                colors.inverse_rule = c.inverse_rule;
                colors.on_inverse = c.canvas;
                colors.on_inverse_muted = c.inverse_text_muted;
            })
            .syntax(|s| {
                s.comment = c.syntax_comment;
                s.keyword = c.syntax_keyword;
                s.property = c.syntax_property;
                s.string = c.syntax_string;
                s.function = c.syntax_function;
                s.number = c.syntax_number;
            })
            .typography(|t| {
                t.family = ty.family.into();
                t.mono_family = ty.mono_family.into();
                t.hint.size = ty.hint;
                t.hint.line_height = ty.hint_line;
                t.caption.size = ty.caption;
                t.caption.line_height = ty.caption_line;
                t.label.size = ty.label;
                t.label.weight = ty.semibold;
                t.label.line_height = ty.label_line;
                t.body.size = ty.body;
                t.body.line_height = ty.line_height;
                t.subtitle.size = ty.subtitle;
                t.subtitle.line_height = ty.subheading_line;
                t.heading.size = ty.heading;
                t.heading.line_height = ty.heading_line;
                t.mono.size = ty.mono;
                t.mono.line_height = ty.editor_line;
                t.medium = ty.medium;
                t.semibold = ty.semibold;
                t.bold = ty.bold;
            })
            .metrics(|m| {
                m.spacing.xs = d.compact_gap;
                m.spacing.sm = d.small_gap;
                m.spacing.md = d.gap;
                m.spacing.lg = d.block_gap;
                m.spacing.xl = d.padding;
                m.spacing.xxl = d.section_gap;
                m.radius.sm = d.control_radius;
                m.radius.md = d.panel_radius;
                m.radius.lg = d.dialog_radius;
                m.radius.xl = d.dialog_radius;
                m.border = d.border;
                m.padding = d.padding;
                m.dialog_padding = d.dialog_padding;
                m.control_height = d.control_height;
                m.control_height_sm = d.control_height - d.gap;
                m.nav_item_height = d.navigation_height;
                m.icon_size = d.icon;
                m.switch_width = d.switch_width;
                m.switch_height = d.switch_height;
                m.check_size = d.check_size;
                m.toast_width = d.toast_width;
            })
            .elevation(|e| *e = self.elevation.clone())
            .motion(|m| {
                m.fast = motion.fast.spec();
                m.normal = motion.normal.spec();
                m.slow = motion.slow.spec();
                m.hover = motion.hover.spec();
                m.press = motion.press.spec();
                m.slide = motion.slide.spec();
                m.popover = motion.popover.spec();
                m.dialog = motion.dialog.spec();
                m.toast = motion.toast.spec();
                m.theme = Motion::new(500, Easing::EaseInOut).spec();
                m.progress = motion.progress.spec();
                m.ripple = motion.ripple.spec();
                m.sweep = motion.sweep;
                m.cycle = motion.cycle;
                m.spin = motion.spin;
            })
            .extension(ModStudioThemeExt(Rc::new(self)))
            .build()
    }
}
