use std::collections::BTreeMap;
use std::rc::Rc;

use crate::tokens::{
    ButtonOverride, CategoryPaint, Colors, ComponentTokens, Dimensions, Elevation, MotionTokens,
    Typography,
};

mod manager;
mod nte;
mod sp;
pub use manager::ThemeManager;
pub use nte::{NTE, nte};
pub use sp::{SP, sp};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ThemeId(pub &'static str);

#[derive(Clone, Debug)]
pub struct ThemeDefinition {
    pub id: ThemeId,
    pub colors: Colors,
    pub typography: Typography,
    pub dimensions: Dimensions,
    pub elevation: Elevation,
    pub motion: MotionTokens,
    pub primary_button: ButtonOverride,
    pub categories: BTreeMap<&'static str, CategoryPaint>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedTheme {
    pub id: ThemeId,
    pub colors: Colors,
    pub typography: Typography,
    pub dimensions: Dimensions,
    pub elevation: Elevation,
    pub motion: MotionTokens,
    pub components: ComponentTokens,
    categories: Rc<BTreeMap<&'static str, CategoryPaint>>,
}

impl ResolvedTheme {
    pub fn category(&self, name: &str) -> Option<CategoryPaint> {
        self.categories.get(name).copied()
    }

    pub fn categories(&self) -> impl ExactSizeIterator<Item = (&'static str, CategoryPaint)> + '_ {
        self.categories.iter().map(|(&key, &paint)| (key, paint))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeError {
    Duplicate(ThemeId),
    Unknown(ThemeId),
    Invalid(ThemeId),
}

#[derive(Default)]
pub struct ThemeRegistry {
    themes: BTreeMap<ThemeId, ResolvedTheme>,
}

impl ThemeRegistry {
    pub fn builtins() -> Self {
        let mut registry = Self::default();
        registry.register(nte()).expect("内置 NTE 主题定义无效");
        registry.register(sp()).expect("内置白银之城主题定义无效");
        registry
    }

    pub fn register(&mut self, theme: ThemeDefinition) -> Result<(), ThemeError> {
        let id = theme.id;
        if self.themes.contains_key(&id) {
            return Err(ThemeError::Duplicate(id));
        }
        let d = theme.dimensions;
        let ty = theme.typography;
        let positive = [
            ty.base,
            ty.body,
            ty.caption,
            ty.heading,
            ty.dialog_heading,
            ty.mono,
            ty.editor_line,
            ty.line_height,
            ty.badge,
            ty.hint,
            ty.label,
            ty.emphasis,
            ty.subtitle,
            ty.section_heading,
            ty.empty_heading,
            ty.article_heading,
            ty.preview_heading,
            ty.metric,
            ty.compact_metric,
            ty.metric_line,
            ty.compact_metric_line,
            ty.detail_heading_line,
            ty.compact_detail_heading_line,
            ty.wordmark,
            ty.display,
            ty.hint_line,
            ty.caption_line,
            ty.label_line,
            ty.empty_line,
            ty.subheading_line,
            ty.section_line,
            ty.body_line,
            ty.article_subtitle_line,
            ty.article_heading_line,
            ty.heading_line,
            ty.display_line,
            d.control_height,
            d.navigation_height,
            d.navigation_icon,
            d.avatar,
            d.icon,
            d.switch_width,
            d.switch_height,
            d.check_size,
            d.row_check_size,
            d.toast_width,
            d.progress_height,
            d.progress_compact,
        ];
        let nonnegative = [
            d.gap,
            d.padding,
            d.control_radius,
            d.panel_radius,
            d.dialog_radius,
            d.dialog_padding,
            d.border,
            d.compact_gap,
            d.small_gap,
            d.inline_gap,
            d.control_gap,
            d.block_gap,
            d.section_gap,
            d.group_gap,
            d.field_gap,
            d.badge_radius,
            d.row_radius,
        ];
        if id.0.trim().is_empty()
            || d.navigation_height < d.avatar
            || d.row_check_size < d.check_size
            || d.switch_width < d.switch_height
            || d.switch_height <= d.border * 4.0
            || positive
                .into_iter()
                .any(|x| !f32::from(x).is_finite() || f32::from(x) <= 0.0)
            || nonnegative
                .into_iter()
                .any(|x| !f32::from(x).is_finite() || f32::from(x) < 0.0)
            || [ty.medium, ty.semibold, ty.bold, ty.extrabold, ty.black]
                .into_iter()
                .any(|weight| !(1.0..=1000.0).contains(&weight.0))
            || theme.elevation.overlay_shadow.iter().any(|shadow| {
                [
                    shadow.offset.x,
                    shadow.offset.y,
                    shadow.blur_radius,
                    shadow.spread_radius,
                ]
                .into_iter()
                .any(|p| !f32::from(p).is_finite())
                    || shadow.blur_radius < gpui::px(0.)
            })
            || theme.typography.family.trim().is_empty()
            || theme.typography.mono_family.trim().is_empty()
            || !(0.0..=1.0).contains(&theme.colors.background_mask.a)
            || [
                theme.elevation.disabled_opacity,
                theme.elevation.inverse_disabled_opacity,
                theme.elevation.busy_opacity,
            ]
            .into_iter()
            .any(|opacity| !(0.0..=1.0).contains(&opacity))
            || theme.motion.sweep.duration.is_zero()
            || theme.motion.cycle.is_zero()
            || theme.motion.spin.is_zero()
            || theme.motion.ambient.is_zero()
        {
            return Err(ThemeError::Invalid(id));
        }

        self.themes.insert(
            id,
            ResolvedTheme {
                id,
                colors: theme.colors,
                typography: theme.typography,
                dimensions: theme.dimensions,
                elevation: theme.elevation,
                motion: theme.motion,
                components: ComponentTokens::resolve(theme.colors, theme.primary_button),
                categories: Rc::new(theme.categories),
            },
        );
        Ok(())
    }

    pub fn ids(&self) -> impl ExactSizeIterator<Item = ThemeId> + '_ {
        self.themes.keys().copied()
    }

    pub fn get(&self, id: ThemeId) -> Result<&ResolvedTheme, ThemeError> {
        self.themes.get(&id).ok_or(ThemeError::Unknown(id))
    }
}
