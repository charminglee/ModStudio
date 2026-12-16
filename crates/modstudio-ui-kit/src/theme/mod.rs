use std::collections::BTreeMap;
use std::rc::Rc;

use crate::tokens::{
    ButtonOverride, CategoryPaint, Colors, ComponentTokens, Dimensions, Elevation, MotionTokens,
    Typography,
};

mod manager;
mod nte;
pub use manager::ThemeManager;
pub use nte::{NTE, nte};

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
            ty.line_height,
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
            theme.elevation.shadow_blur,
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
            || !f32::from(theme.elevation.shadow_offset).is_finite()
            || theme.typography.family.trim().is_empty()
            || theme.typography.mono_family.trim().is_empty()
            || !(0.0..=1.0).contains(&theme.colors.background_mask.a)
            || !(0.0..=1.0).contains(&theme.elevation.disabled_opacity)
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
