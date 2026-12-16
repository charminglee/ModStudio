use crate::motion::{Interaction, Motion, mix_color};
use crate::theme::ThemeManager;
use gpui::component::input::Input;
pub use gpui::component::input::{InputEvent, InputState};
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, ClickEvent, ElementId, Entity, Focusable, FontWeight, InteractiveElement as _,
    IntoElement, MouseButton, ParentElement as _, Pixels, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use std::time::Instant;

#[cfg(test)]
mod tests;

fn progress(id: ElementId, active: bool, motion: Motion, window: &mut Window, cx: &mut App) -> f32 {
    let state = window.use_keyed_state(id, cx, |_, _| Interaction::new(active));
    state.update(cx, |value, _| {
        let now = Instant::now();
        value.redirect(active, motion, now);
        value.frame(now, motion, window)
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ControlSurface {
    #[default]
    Panel,
    Inverse,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToggleKind {
    Switch,
    Checkbox,
}

type OnChange = Box<dyn Fn(&bool, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Toggle {
    id: ElementId,
    kind: ToggleKind,
    label: SharedString,
    checked: bool,
    disabled: bool,
    surface: ControlSurface,
    row_reveal: Option<f32>,
    on_change: Option<OnChange>,
}

impl Toggle {
    pub fn new(id: impl Into<ElementId>, kind: ToggleKind, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            kind,
            label: label.into(),
            checked: false,
            disabled: false,
            surface: ControlSurface::Panel,
            row_reveal: None,
            on_change: None,
        }
    }

    pub fn checked(mut self, value: bool) -> Self {
        self.checked = value;
        self
    }

    pub fn disabled(mut self, value: bool) -> Self {
        self.disabled = value;
        self
    }

    pub fn surface(mut self, value: ControlSurface) -> Self {
        self.surface = value;
        self
    }

    pub fn row_reveal(mut self, opacity: f32) -> Self {
        self.row_reveal = Some(opacity.clamp(0.0, 1.0));
        self
    }

    pub fn on_change(mut self, callback: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Box::new(callback));
        self
    }
}

impl RenderOnce for Toggle {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let switch = self.kind == ToggleKind::Switch;
        let inverse = self.surface == ControlSurface::Inverse;
        let motion = ThemeManager::current(cx).motion;
        let t = progress(
            self.id.clone(),
            self.checked,
            if switch { motion.normal } else { motion.fast },
            window,
            cx,
        );
        let theme = ThemeManager::current(cx);
        let c = theme.colors;
        let d = theme.dimensions;
        let focus = if inverse { c.canvas } else { c.text };
        let button = div()
            .debug_selector(|| self.id.to_string())
            .id(self.id)
            .role(if switch { Role::Switch } else { Role::CheckBox })
            .aria_label(self.label)
            .aria_toggled(self.checked.into())
            .when_some(self.row_reveal, |el, alpha| el.opacity(alpha))
            .relative()
            .flex_shrink_0()
            .when(self.disabled, |el| {
                el.opacity(theme.elevation.disabled_opacity)
            })
            .when(!self.disabled, |el| {
                el.cursor_pointer()
                    .focusable()
                    .tab_stop(true)
                    .focus_visible(|s| s.opacity(1.0).shadow(d.focus_ring(focus)))
                    .hover(|s| s.opacity(0.85))
                    .active(|s| s.opacity(0.7))
                    .when_some(self.on_change, |el, change| {
                        el.on_click(move |_: &ClickEvent, window, cx| {
                            cx.stop_propagation();
                            change(&!self.checked, window, cx);
                        })
                    })
            });
        if switch {
            let track = if inverse {
                c.inverse_track
            } else {
                c.switch_track
            };
            let inset = d.border * 2.0;
            button
                .w(d.switch_width)
                .h(d.switch_height)
                .rounded_full()
                .bg(mix_color(track, c.accent, t))
                .child(
                    div()
                        .absolute()
                        .left(inset + (d.switch_width - d.switch_height) * t)
                        .top(inset)
                        .size(d.switch_height - inset * 2.0)
                        .rounded_full()
                        .bg(c.switch_thumb)
                        .when(!inverse, |el| {
                            el.border(d.border).border_color(c.inverse.opacity(0.12))
                        }),
                )
        } else {
            let check = div()
                .flex_shrink_0()
                .size(d.check_size)
                .rounded(d.gap * 0.5)
                .border(d.border)
                .border_color(mix_color(
                    if inverse { c.canvas } else { c.text_muted },
                    c.accent,
                    t,
                ))
                .bg(c.accent.opacity(t))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .opacity(t)
                        .text_size(theme.typography.caption)
                        .line_height(d.check_size)
                        .font_weight(FontWeight::BOLD)
                        .text_color(c.on_accent)
                        .child("✓"),
                );
            button
                .size(if self.row_reveal.is_some() {
                    d.row_check_size
                } else {
                    d.check_size
                })
                .rounded(d.control_radius)
                .flex()
                .items_center()
                .justify_center()
                .child(check)
        }
    }
}

#[derive(IntoElement)]
pub struct TextInput {
    leading_icon: Option<SharedString>,
    state: Entity<InputState>,
    disabled: bool,
    invalid: bool,
    surface: ControlSurface,
}

impl TextInput {
    pub fn new(state: &Entity<InputState>) -> Self {
        Self {
            state: state.clone(),
            leading_icon: None,
            disabled: false,
            invalid: false,
            surface: ControlSurface::Panel,
        }
    }

    pub fn disabled(mut self, value: bool) -> Self {
        self.disabled = value;
        self
    }

    pub fn leading_icon(mut self, path: impl Into<SharedString>) -> Self {
        self.leading_icon = Some(path.into());
        self
    }

    pub fn invalid(mut self, value: bool) -> Self {
        self.invalid = value;
        self
    }

    pub fn surface(mut self, value: ControlSurface) -> Self {
        self.surface = value;
        self
    }
}

impl RenderOnce for TextInput {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let handle = self.state.focus_handle(cx);
        let focused = !self.disabled && handle.is_focused(window);
        let motion = ThemeManager::current(cx).motion.fast;
        let t = progress(
            ("input-focus", self.state.entity_id()).into(),
            focused,
            motion,
            window,
            cx,
        );
        let theme = ThemeManager::current(cx);
        let d = theme.dimensions;
        let c = theme.colors;
        let inverse = self.surface == ControlSurface::Inverse;
        let edge = if inverse { c.inverse_border } else { c.border };
        let border = if self.invalid {
            c.danger
        } else {
            mix_color(edge, c.focus, t)
        };
        div()
            .debug_selector(|| format!("text-input-{}", self.state.entity_id()))
            .flex_grow(1.0)
            .min_w_0()
            .h(if inverse {
                d.control_height + d.border * 2.0
            } else {
                d.control_height
            })
            .px(if inverse { d.gap * 1.5 } else { d.gap * 1.25 })
            .rounded(d.control_radius)
            .bg(c.surface)
            .text_color(c.text)
            .border(d.border)
            .border_color(border)
            .when(!self.disabled, |el| {
                el.cursor_text()
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                        if !handle.is_focused(window) {
                            window.focus(&handle, cx);
                        }
                    })
            })
            .flex()
            .items_center()
            .when(self.disabled, |el| {
                el.opacity(theme.elevation.disabled_opacity)
            })
            .when_some(self.leading_icon, |el, path| {
                el.gap(d.gap).child(
                    gpui::svg()
                        .path(path)
                        .size(d.icon)
                        .flex_shrink_0()
                        .text_color(c.text_muted),
                )
            })
            .child(
                div().flex_1().min_w_0().child(
                    Input::new(&self.state)
                        .disabled(self.disabled)
                        .appearance(false),
                ),
            )
    }
}

#[derive(IntoElement)]
pub struct FormField {
    title: SharedString,
    help: Option<SharedString>,
    error: Option<SharedString>,
    label_width: Option<Pixels>,
    control: AnyElement,
}

impl FormField {
    pub fn new(title: impl Into<SharedString>, control: impl IntoElement) -> Self {
        Self {
            title: title.into(),
            control: control.into_any_element(),
            help: None,
            error: None,
            label_width: None,
        }
    }

    pub fn help(mut self, help: impl Into<SharedString>) -> Self {
        self.help = Some(help.into());
        self
    }

    pub fn error(mut self, error: impl Into<SharedString>) -> Self {
        self.error = Some(error.into());
        self
    }

    pub fn label_width(mut self, width: Pixels) -> Self {
        self.label_width = Some(width);
        self
    }
}

impl RenderOnce for FormField {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = ThemeManager::current(cx);
        let c = theme.colors;
        let d = theme.dimensions;
        let ty = theme.typography;
        let invalid = self.error.is_some();
        div()
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .gap(ty.line_height)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .gap(d.gap * 0.75)
                    .when_some(self.label_width, |el, w| el.w(w).flex_shrink_0())
                    .when(self.label_width.is_none(), |el| el.flex_1())
                    .child(
                        div()
                            .text_size(ty.body + px(1.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(c.text)
                            .child(self.title),
                    )
                    .when_some(self.error.or(self.help), |el, help| {
                        el.child(
                            div()
                                .text_size(ty.caption - px(1.0))
                                .text_color(if invalid { c.danger } else { c.help })
                                .child(help),
                        )
                    }),
            )
            .child(
                div()
                    .min_w_0()
                    .when(self.label_width.is_some(), |el| el.flex_1())
                    .child(self.control),
            )
    }
}
