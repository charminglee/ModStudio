use std::time::Duration;

use crate::button::Button;
use crate::motion::{OneShotTransition, PresenceTransition};
use crate::theme::ThemeManager;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, ClickEvent, Context, ElementId, InteractiveElement as _, IntoElement,
    ParentElement as _, RenderOnce, Role, SharedString, StatefulInteractiveElement as _,
    Styled as _, Task, Transformation, Window, div, size, svg,
};

#[cfg(test)]
#[path = "tests/feedback.rs"]
mod tests;

#[derive(IntoElement)]
pub struct InlineNotice {
    id: ElementId,
    message: SharedString,
    activity_icon: Option<SharedString>,
}

impl InlineNotice {
    pub fn new(id: impl Into<ElementId>, message: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            message: message.into(),
            activity_icon: None,
        }
    }

    pub fn activity_icon(mut self, path: impl Into<SharedString>) -> Self {
        self.activity_icon = Some(path.into());
        self
    }
}

impl RenderOnce for InlineNotice {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = ThemeManager::current(cx);
        let d = theme.dimensions;
        let c = theme.colors;
        div()
            .debug_selector(|| self.id.to_string())
            .id(self.id)
            .role(Role::Status)
            .aria_label(self.message.clone())
            .flex()
            .items_center()
            .gap(d.gap)
            .w_full()
            .min_w_0()
            .flex_shrink_0()
            .overflow_hidden()
            .px(d.padding)
            .py(d.gap)
            .rounded(d.control_radius)
            .bg(c.highlight)
            .border(d.border)
            .border_color(c.rule)
            .text_color(c.text)
            .text_size(theme.typography.caption)
            .when_some(self.activity_icon, |row, path| {
                row.child(
                    svg()
                        .path(path)
                        .size(d.icon)
                        .flex_shrink_0()
                        .text_color(c.accent)
                        .with_timed_transformation(gpui::TimedTransformation::rotation(
                            theme.motion.spin,
                            Transformation::default(),
                        )),
                )
            })
            .child(div().flex_1().min_w_0().truncate().child(self.message))
    }
}

#[derive(IntoElement)]
pub struct Dialog {
    id: ElementId,
    title: SharedString,
    subtitle: Option<SharedString>,
    description: Option<SharedString>,
    notice: Option<SharedString>,
    content: Vec<AnyElement>,
    actions: Vec<AnyElement>,
}

impl Dialog {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            subtitle: None,
            description: None,
            notice: None,
            content: Vec::new(),
            actions: Vec::new(),
        }
    }

    pub fn subtitle(mut self, subtitle: impl Into<SharedString>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    pub fn notice(mut self, message: impl Into<SharedString>) -> Self {
        self.notice = Some(message.into());
        self
    }

    pub fn body(mut self, element: impl IntoElement) -> Self {
        self.content.push(element.into_any_element());
        self
    }

    pub fn action(mut self, element: impl IntoElement) -> Self {
        self.actions.push(element.into_any_element());
        self
    }
}

impl RenderOnce for Dialog {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = ThemeManager::current(cx);
        let c = theme.colors;
        let d = theme.dimensions;
        let ty = theme.typography;
        let inner_radius = (d.dialog_radius - d.border * 2.0).max(gpui::px(0.0));
        let header = div()
            .debug_selector(|| format!("{}-header", self.id))
            .rounded_t(inner_radius)
            .px(d.dialog_padding)
            .pt(d.gap * 3.0 - d.border)
            .pb(d.gap * 2.5)
            .bg(c.inverse_header)
            .border_b(d.border)
            .border_color(c.inverse_rule)
            .text_size(ty.dialog_heading)
            .font_weight(ty.semibold)
            .child(self.title.clone())
            .when_some(self.subtitle, |header, text| {
                header.flex().flex_col().gap(d.small_gap).child(
                    div()
                        .debug_selector(|| format!("{}-subtitle", self.id))
                        .text_size(ty.subtitle)
                        .line_height(ty.subheading_line)
                        .font_weight(ty.medium)
                        .text_color(c.inverse_body)
                        .child(text),
                )
            });

        let body = div()
            .px(d.dialog_padding)
            .py(d.gap * 2.75)
            .flex()
            .flex_col()
            .gap(d.gap * 2.0)
            .when_some(self.description, |el, text| {
                el.child(div().text_size(ty.body).child(text))
            })
            .children(self.content)
            .when_some(self.notice, |el, message| {
                el.child(
                    div()
                        .text_size(ty.caption)
                        .text_color(c.inverse_warning)
                        .child(message),
                )
            });
        div()
            .debug_selector(|| self.id.to_string())
            .id(self.id)
            .role(Role::Dialog)
            .aria_label(self.title)
            .w_full()
            .max_h(window.viewport_size().height - d.gap * 5.0)
            .rounded(d.dialog_radius)
            .overflow_hidden()
            .bg(c.inverse_panel)
            .text_color(c.canvas)
            .border(d.border * 2.0)
            .border_color(c.inverse_border)
            .flex()
            .flex_col()
            .occlude()
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .id("dialog-content")
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(header)
                    .child(body),
            )
            .when(!self.actions.is_empty(), |el| {
                el.child(
                    div()
                        .flex_shrink_0()
                        .px(d.dialog_padding)
                        .py(d.gap * 2.0)
                        .bg(c.inverse_footer)
                        .rounded_b(inner_radius)
                        .border_t(d.border)
                        .border_color(c.inverse_footer_rule)
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_end()
                        .gap(d.gap)
                        .children(self.actions),
                )
            })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastKind {
    Success,
    Error,
}

const TOAST_AUTO_DISMISS: Duration = Duration::from_millis(4200);

type OnDismiss = Box<dyn Fn(&(), &mut Window, &mut App)>;

type ToastAction = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

struct ToastState {
    notification: Option<(ToastKind, SharedString, u64, bool)>,
    presence: PresenceTransition<()>,
    icon_enter: OneShotTransition,
    hovered: bool,
    dismiss: Option<OnDismiss>,
    task: Option<Task<()>>,
}

impl ToastState {
    fn restart_timer(&mut self, cx: &Context<Self>) {
        self.task = None;
        if self.hovered || self.dismiss.is_none() || !self.presence.is_open() {
            return;
        }
        self.task = Some(cx.spawn(async move |toast, cx| {
            cx.background_executor().timer(TOAST_AUTO_DISMISS).await;
            let _ = toast.update(cx, |state, cx| state.close(cx));
        }));
    }

    fn close(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.presence.is_open() {
            return false;
        }
        self.task = None;
        self.presence.close(cx.background_executor().now());
        cx.notify();
        true
    }
}

#[derive(IntoElement)]
pub struct Toast {
    id: ElementId,
    kind: ToastKind,
    message: SharedString,
    icon: Option<SharedString>,
    on_dismiss: Option<OnDismiss>,
    revision: u64,
    action: Option<(Button, ToastAction)>,
}

impl Toast {
    pub fn new(
        id: impl Into<ElementId>,
        kind: ToastKind,
        message: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            kind,
            message: message.into(),
            icon: None,
            on_dismiss: None,
            revision: 0,
            action: None,
        }
    }

    pub fn action(mut self, button: Button, callback: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.action = Some((button, Box::new(callback)));
        self
    }

    pub fn icon(mut self, path: impl Into<SharedString>) -> Self {
        self.icon = Some(path.into());
        self
    }

    /// 同一位置再次显示相同内容时，传入新的通知序号。
    pub fn revision(mut self, revision: u64) -> Self {
        self.revision = revision;
        self
    }

    pub fn on_dismiss(
        mut self,
        callback: impl Fn(&(), &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_dismiss = Some(Box::new(callback));
        self
    }
}

impl RenderOnce for Toast {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let now = cx.background_executor().now();
        let motion = ThemeManager::current(cx).motion;
        let toast = window.use_keyed_state(self.id.clone(), cx, |_, _| ToastState {
            notification: None,
            presence: PresenceTransition::new(motion.toast),
            icon_enter: OneShotTransition::settled(),
            hovered: false,
            dismiss: None,
            task: None,
        });
        let dismissible = self.on_dismiss.is_some();
        let frame = toast.update(cx, |state, cx| {
            let notification = (self.kind, self.message.clone(), self.revision, dismissible);
            if state.notification.as_ref() != Some(&notification) {
                state.notification = Some(notification);
                state.presence = PresenceTransition::new(motion.toast);
                state.presence.open((), now);
                state.icon_enter = OneShotTransition::start(now, motion.accent_pop);
                state.dismiss = self.on_dismiss;
                state.restart_timer(cx);
            } else if state.presence.is_open() {
                state.dismiss = self.on_dismiss;
            }

            let moving = state.presence.advance(now);
            let Some(frame) = state.presence.sample(now) else {
                if let Some(dismiss) = state.dismiss.take() {
                    window.defer(cx, move |window, cx| dismiss(&(), window, cx));
                }
                return None;
            };
            if (state.icon_enter.advance(now) || moving) && window.is_visible() {
                window.request_animation_frame();
            }
            Some((frame.progress, state.icon_enter.sample(now), frame.exiting))
        });
        let Some((presence, icon_progress, exiting)) = frame else {
            return gpui::Empty.into_any_element();
        };
        let interactive = dismissible && !exiting;
        let action = self.action.map(|(button, callback)| {
            let toast = toast.clone();
            button
                .when(exiting, |b| b.disabled(true))
                .on_click(move |event, window, cx| {
                    cx.stop_propagation();
                    if toast.update(cx, ToastState::close) {
                        callback(event, window, cx);
                    }
                })
        });
        let theme = ThemeManager::current(cx);
        let c = theme.colors;
        let d = theme.dimensions;
        let ty = theme.typography;
        let border = match self.kind {
            ToastKind::Success => c.text,
            ToastKind::Error => c.accent,
        };
        let scale = (0.85 + 0.15 * icon_progress).clamp(0.82, 1.06);
        div()
            .debug_selector(|| self.id.to_string())
            .id(self.id)
            .role(if interactive {
                Role::Button
            } else {
                Role::Status
            })
            .aria_label(self.message.clone())
            .relative()
            .top(d.gap * (3.0 * (1.0 - presence)))
            .opacity(presence.clamp(0.0, 1.0))
            .w(d.toast_width)
            .max_w_full()
            .p(d.gap * 2.0)
            .rounded(d.panel_radius)
            .bg(c.surface)
            .text_color(c.text)
            .border(d.border)
            .border_color(border)
            .flex()
            .items_center()
            .gap(d.gap * 1.5)
            .occlude()
            .hover_listener_mode(gpui::HoverListenerMode::InputModalityIndependent)
            .on_hover({
                let toast = toast.clone();
                move |&hovered, _, cx| {
                    toast.update(cx, |state, cx| {
                        state.hovered = hovered;
                        state.restart_timer(cx);
                    });
                }
            })
            .when(interactive, |el| {
                el.cursor_pointer()
                    .focusable()
                    .tab_stop(true)
                    .focus_visible(|s| s.shadow(d.focus_ring(c.focus)))
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        toast.update(cx, ToastState::close);
                    })
            })
            .when_some(self.icon, |el, path| {
                el.child(
                    svg()
                        .path(path)
                        .size(d.gap * 2.5)
                        .flex_shrink_0()
                        .text_color(c.accent)
                        .with_transformation(
                            Transformation::scale(size(scale, scale))
                                .with_alpha(icon_progress.clamp(0.0, 1.0)),
                        ),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(ty.label)
                    .font_weight(ty.medium)
                    .child(self.message)
                    .when_some(action, |content, action| {
                        content
                            .flex()
                            .flex_col()
                            .gap(d.gap)
                            .child(div().flex().w_full().justify_end().child(action))
                    }),
            )
            .into_any_element()
    }
}
