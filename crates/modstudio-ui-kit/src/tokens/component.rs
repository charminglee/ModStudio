use super::Colors;
use crate::motion::{Easing, mix_color};
use gpui::Hsla;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ButtonOverride {
    pub background: Option<Hsla>,
    pub foreground: Option<Hsla>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ButtonTokens {
    pub background: Hsla,
    pub foreground: Hsla,
}

impl ButtonTokens {
    pub fn with_override(self, values: ButtonOverride) -> Self {
        Self {
            background: values.background.unwrap_or(self.background),
            foreground: values.foreground.unwrap_or(self.foreground),
        }
    }

    pub(crate) fn blend(self, target: Self, t: f32) -> Self {
        Self {
            background: mix_color(self.background, target.background, t),
            foreground: mix_color(self.foreground, target.foreground, t),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ComponentTokens {
    pub primary_button: ButtonTokens,
}

impl ComponentTokens {
    pub(crate) fn resolve(colors: Colors, primary_button: ButtonOverride) -> Self {
        Self {
            primary_button: ButtonTokens {
                background: colors.accent,
                foreground: colors.on_accent,
            }
            .with_override(primary_button),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CategoryPaint {
    Static(Hsla),
    Gradient(Hsla, Hsla),
    Cycle([Hsla; 4]),
}

impl CategoryPaint {
    pub fn is_animated(self) -> bool {
        matches!(self, Self::Cycle(_))
    }

    /// 返回边框两端颜色。纯色与循环色在同一时刻两端相同。
    pub fn stops(self, phase: f32) -> [Hsla; 2] {
        match self {
            Self::Static(color) => [color; 2],
            Self::Gradient(start, end) => [start, end],
            Self::Cycle(colors) => {
                let scaled = phase.rem_euclid(1.0) * 4.0;
                let i = scaled as usize % 4;
                let t = Easing::EaseInOut.sample(scaled.fract());
                [mix_color(colors[i], colors[(i + 1) % 4], t); 2]
            }
        }
    }
}
