#[cfg(test)]
#[path = "tests/button.rs"]
mod tests;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    App, ClickEvent, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
};

use crate::motion::{Interaction, mix_color};
use crate::theme::{ResolvedTheme, ThemeManager};
use crate::tokens::{ButtonOverride, ButtonTokens};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonVariant {
    Primary,
    #[default]
    Secondary,
    Danger,
    Inverse,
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
    icon: Option<SharedString>,
    icon_only: bool,
    spin_icon: bool,
    disclosure: Option<(SharedString, bool)>,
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
            icon: None,
            icon_only: false,
            spin_icon: false,
            disclosure: None,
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

    pub fn icon(mut self, path: impl Into<SharedString>) -> Self {
        self.icon = Some(path.into());
        self
    }

    pub fn disclosure(mut self, accessible_label: impl Into<SharedString>, expanded: bool) -> Self {
        self.disclosure = Some((accessible_label.into(), expanded));
        self
    }

    pub fn spin_icon(mut self, active: bool) -> Self {
        self.spin_icon = active;
        self
    }

    pub fn icon_only(
        mut self,
        path: impl Into<SharedString>,
        accessible_label: impl Into<SharedString>,
    ) -> Self {
        self.icon = Some(path.into());
        self.label = accessible_label.into();
        self.icon_only = true;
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

    pub(crate) fn is_blocked(&self) -> bool {
        self.disabled || self.loading
    }

    pub fn with_content(
        self,
        content: impl IntoElement,
        theme: &ResolvedTheme,
        foreground: gpui::Hsla,
    ) -> gpui::Stateful<gpui::Div> {
        let blocked = self.is_blocked();
        let disclosure = self.disclosure.is_some();
        let d = theme.dimensions;
        let inverse = self.variant == ButtonVariant::Inverse;
        let (height, padding) = match self.size {
            ButtonSize::Small => (d.control_height - d.gap, d.gap),
            ButtonSize::Medium if inverse => (d.control_height, d.gap * 2.),
            ButtonSize::Medium => (d.control_height, d.padding),
        };
        div()
            .debug_selector(|| self.id.to_string())
            .id(self.id.clone())
            .role(Role::Button)
            .aria_label(if self.loading {
                "处理中…".into()
            } else {
                self.label
            })
            .when_some(self.disclosure, |el, (name, expanded)| {
                el.aria_label(name)
                    .aria_expanded(expanded)
                    .flex_row_reverse()
            })
            .h(height)
            .when(self.icon_only, |el| el.w(height))
            .when(!self.icon_only, |el| el.px(padding))
            .gap(d.gap)
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .rounded(d.control_radius)
            .border(d.border)
            .when_some(self.icon.filter(|_| !self.loading), |el, path| {
                el.child(
                    gpui::svg()
                        .debug_selector(|| {
                            format!("{}-{}", self.id, if disclosure { "arrow" } else { "icon" })
                        })
                        .path(path)
                        .size(d.icon)
                        .flex_shrink_0()
                        .text_color(foreground)
                        .when(self.spin_icon && !blocked, |icon| {
                            icon.with_timed_transformation(gpui::TimedTransformation::rotation(
                                theme.motion.spin,
                                gpui::Transformation::default(),
                            ))
                        }),
                )
            })
            .when(!self.icon_only, |el| el.child(content))
            .when(self.icon_only && self.loading, |el| el.child("…"))
            .when_some(self.on_click.filter(|_| !blocked), |el, click| {
                el.on_click(click)
            })
    }
}

impl RenderOnce for Button {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let blocked = self.is_blocked();
        let now = cx.background_executor().now();
        let hover = (!blocked)
            .then(|| window.use_keyed_state(self.id.clone(), cx, |_, _| Interaction::new(false)));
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
            ButtonVariant::Inverse => (
                ButtonTokens {
                    background: c.surface.opacity(0.),
                    foreground: c.inverse_heading,
                },
                c.surface.opacity(0.08),
                c.inverse_control_hover,
                c.inverse_border,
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
        let inverse = self.variant == ButtonVariant::Inverse;
        let focus = match self.variant {
            ButtonVariant::Secondary => c.focus,
            ButtonVariant::Inverse => c.canvas,
            _ => c.text,
        };
        let disabled_opacity = if inverse {
            theme.elevation.inverse_disabled_opacity
        } else {
            theme.elevation.disabled_opacity
        };
        let font = match self.size {
            ButtonSize::Small => ty.caption,
            ButtonSize::Medium => ty.body,
        };
        let progress = hover
            .as_ref()
            .map_or(0.0, |state| state.read(cx).frame(now, window));
        let label = if self.loading {
            "处理中…".into()
        } else {
            self.label.clone()
        };
        self.with_content(label, theme, base.foreground)
            .border_color(border)
            .bg(mix_color(base.background, over, progress))
            .text_color(base.foreground)
            .font_weight(ty.semibold)
            .text_size(font)
            .when(blocked, |el| el.opacity(disabled_opacity))
            .when_some(hover, |el, state| {
                el.cursor_pointer()
                    .focusable()
                    .tab_stop(true)
                    .focus_visible(|style| style.shadow(d.focus_ring(focus)))
                    .active(|style| style.bg(down))
                    .on_hover(move |over, _, cx| {
                        state.update(cx, |value, cx| {
                            value.redirect(*over, motion, cx.background_executor().now());
                            cx.notify();
                        })
                    })
            })
    }
}
