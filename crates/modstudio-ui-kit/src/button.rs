use std::time::Instant;

#[cfg(test)]
mod tests;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    App, ClickEvent, ElementId, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, RenderOnce, Role, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, div,
};

use crate::motion::{Motion, mix, mix_color};
use crate::theme::ThemeManager;
use crate::tokens::{ButtonOverride, ButtonTokens};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonVariant {
    Primary,
    #[default]
    Secondary,
    Danger,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonSize {
    Small,
    #[default]
    Medium,
}

type OnClick = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    label: SharedString,
    variant: ButtonVariant,
    size: ButtonSize,
    disabled: bool,
    loading: bool,
    tokens: ButtonOverride,
    on_click: Option<OnClick>,
}

impl Button {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            label: SharedString::default(),
            variant: ButtonVariant::default(),
            size: ButtonSize::default(),
            disabled: false,
            loading: false,
            tokens: ButtonOverride::default(),
            on_click: None,
        }
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = label.into();
        self
    }

    pub fn variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
        self
    }

    pub fn size(mut self, size: ButtonSize) -> Self {
        self.size = size;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn loading(mut self, loading: bool) -> Self {
        self.loading = loading;
        self
    }

    pub fn token_override(mut self, tokens: ButtonOverride) -> Self {
        self.tokens = tokens;
        self
    }

    pub fn on_click(
        mut self,
        callback: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(callback));
        self
    }
}

struct Hover {
    start: Instant,
    from: f32,
    over: bool,
}

impl Hover {
    fn sample(&self, now: Instant, motion: Motion) -> f32 {
        mix(
            self.from,
            f32::from(self.over),
            motion.progress(self.start, now),
        )
    }
}

impl RenderOnce for Button {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let blocked = self.disabled || self.loading;
        let now = Instant::now();
        let hover = (!blocked).then(|| {
            window.use_keyed_state(self.id.clone(), cx, |_, _| Hover {
                start: now,
                from: 0.0,
                over: false,
            })
        });
        let theme = ThemeManager::current(cx);
        let c = theme.colors;
        let d = theme.dimensions;
        let ty = theme.typography;
        let motion = theme.motion.fast;
        let (base, over, down, border) = match self.variant {
            ButtonVariant::Primary => (
                theme.components.primary_button,
                c.accent_hover,
                c.accent_pressed,
                c.accent,
            ),
            ButtonVariant::Secondary => (
                ButtonTokens {
                    background: c.surface,
                    foreground: c.text,
                },
                c.surface_hover,
                c.surface_pressed,
                c.border,
            ),
            ButtonVariant::Danger => (
                ButtonTokens {
                    background: c.danger,
                    foreground: c.on_accent,
                },
                c.danger_hover,
                c.danger_pressed,
                c.danger,
            ),
        };
        let base = base.with_override(self.tokens);
        let focus = if self.variant == ButtonVariant::Secondary {
            c.focus
        } else {
            c.text
        };
        let (height, padding, font) = match self.size {
            ButtonSize::Small => (d.control_height - d.gap, d.gap, ty.caption),
            ButtonSize::Medium => (d.control_height, d.padding, ty.body),
        };
        let progress = hover.as_ref().map_or(0.0, |state| {
            let state = state.read(cx);
            let value = state.sample(now, motion);
            if value != f32::from(state.over) {
                window.request_animation_frame();
            }
            value
        });
        let label = if self.loading {
            "处理中…".into()
        } else {
            self.label
        };
        div()
            .debug_selector(|| self.id.to_string())
            .id(self.id)
            .role(Role::Button)
            .aria_label(label.clone())
            .h(height)
            .px(padding)
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .rounded(d.control_radius)
            .border(d.border)
            .border_color(border)
            .bg(mix_color(base.background, over, progress))
            .text_color(base.foreground)
            .font_weight(FontWeight::SEMIBOLD)
            .text_size(font)
            .when(blocked, |el| el.opacity(theme.elevation.disabled_opacity))
            .when_some(hover, |el, state| {
                el.cursor_pointer()
                    .focusable()
                    .tab_stop(true)
                    .focus_visible(|style| style.border_color(focus).border_2())
                    .active(|style| style.bg(down))
                    .on_hover(move |over, _, cx| {
                        state.update(cx, |value, cx| {
                            if value.over != *over {
                                let now = Instant::now();
                                value.from = value.sample(now, motion);
                                value.start = now;
                                value.over = *over;
                                cx.notify();
                            }
                        })
                    })
                    .when_some(self.on_click, |el, click| el.on_click(click))
            })
            .child(label)
    }
}
