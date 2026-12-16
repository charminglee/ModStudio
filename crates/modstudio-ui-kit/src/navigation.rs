use crate::category::{CategoryEffect, Ripple};
use crate::motion::Interaction;
use crate::theme::ThemeManager;
use crate::tokens::CategoryPaint;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    App, Bounds, ClickEvent, FontWeight, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, Pixels, Point, RenderImage, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, Transformation, Window, canvas, div, img, size,
    svg,
};
use std::cell::Cell;
use std::sync::Arc;

#[cfg(test)]
mod tests;

pub enum NavigationIcon {
    Svg(&'static str),
    Avatar(Arc<RenderImage>),
    Number(usize),
}

struct RowState {
    bounds: Cell<Bounds<Pixels>>,
    hover: Interaction,
    press: Interaction,
}

type OnSelect = Box<dyn Fn(&Point<Pixels>, &mut Window, &mut App)>;
type OnBounds = Box<dyn Fn(&SharedString, Bounds<Pixels>)>;

#[derive(IntoElement)]
pub struct NavigationItem {
    id: SharedString,
    label: SharedString,
    icon: Option<NavigationIcon>,
    count: Option<usize>,
    selected: bool,
    disabled: bool,
    paint: Option<CategoryPaint>,
    ripple: Option<Ripple>,
    external_highlight: bool,
    on_select: Option<OnSelect>,
    on_bounds: Option<OnBounds>,
}

impl NavigationItem {
    pub fn new(id: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            icon: None,
            count: None,
            selected: false,
            disabled: false,
            paint: None,
            ripple: None,
            external_highlight: false,
            on_select: None,
            on_bounds: None,
        }
    }

    pub fn icon(mut self, icon: NavigationIcon) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn count(mut self, count: usize) -> Self {
        self.count = Some(count);
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn category(mut self, paint: CategoryPaint, ripple: Option<Ripple>) -> Self {
        self.paint = Some(paint);
        self.ripple = ripple;
        self
    }

    pub fn standard_selection(&self) -> Option<&str> {
        (self.selected && self.paint.is_none()).then_some(self.id.as_ref())
    }

    pub fn external_highlight(mut self, active: bool) -> Self {
        self.external_highlight = active;
        self
    }

    pub fn on_bounds(mut self, callback: impl Fn(&SharedString, Bounds<Pixels>) + 'static) -> Self {
        self.on_bounds = Some(Box::new(callback));
        self
    }

    pub fn on_select(
        mut self,
        callback: impl Fn(&Point<Pixels>, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_select = Some(Box::new(callback));
        self
    }
}

impl RenderOnce for NavigationItem {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state(self.id.clone(), cx, |_, _| RowState {
            bounds: Cell::default(),
            hover: Interaction::new(false),
            press: Interaction::new(false),
        });
        let t = ThemeManager::current(cx);
        let (c, d, ty, motion) = (t.colors, t.dimensions, t.typography, t.motion);
        let now = cx.background_executor().now();
        let row = state.read(cx);
        let hover = row.hover.frame(now, window);
        let press = row.press.frame(now, window);
        let numbered = matches!(self.icon, Some(NavigationIcon::Number(_)));
        let center = self.icon.is_none() && self.count.is_none();
        let scale = (1.0 + 0.05 * hover) * (1.0 - 0.025 * press);
        let radius = if self.paint.is_some() {
            d.panel_radius + d.border * 2.0
        } else {
            d.control_radius
        };
        let bg = if self.selected {
            if self.external_highlight || self.paint.is_some() {
                gpui::transparent_black()
            } else {
                c.accent
            }
        } else {
            c.inverse_hover.opacity(hover)
        };
        let mut content = div()
            .relative()
            .top(d.border * (0.6 * press))
            .size_full()
            .flex()
            .items_center()
            .gap(if numbered { d.padding } else { d.gap * 1.25 });
        if let Some(icon) = self.icon {
            let slot = div().flex_shrink_0().flex().items_center().justify_center();
            content = content.child(match icon {
                NavigationIcon::Avatar(image) => slot
                    .size(d.avatar)
                    .rounded_full()
                    .overflow_hidden()
                    .child(img(image).size(d.avatar * scale)),
                NavigationIcon::Svg(path) => slot.size(d.avatar).child(
                    svg()
                        .path(path)
                        .size(d.navigation_icon)
                        .text_color(c.canvas)
                        .with_transformation(Transformation::scale(size(scale, scale))),
                ),
                NavigationIcon::Number(index) => slot
                    .font_family(ty.mono_family)
                    .text_size(ty.caption)
                    .opacity(0.75)
                    .child(format!("{index:02}")),
            });
        }
        let content = content
            .child(
                div()
                    .relative()
                    .left(d.border * (3.0 * hover))
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .when(center, |el| el.text_center())
                    .text_size(if numbered {
                        ty.body
                    } else {
                        ty.body + d.border
                    })
                    .font_weight(if numbered {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::BOLD
                    })
                    .child(self.label.clone()),
            )
            .when_some(self.count, |el, count| {
                el.child(
                    div()
                        .pr(d.border * 2.0)
                        .text_size(ty.body - d.border)
                        .child(count.to_string()),
                )
            });
        let capture = state.clone();
        div()
            .debug_selector(|| self.id.to_string())
            .id(self.id.clone())
            .role(Role::Button)
            .aria_label(self.label)
            .aria_selected(self.selected)
            .relative()
            .h(if numbered {
                d.control_height + d.gap
            } else {
                d.navigation_height
            })
            .w_full()
            .flex_shrink_0()
            .text_color(c.canvas)
            .px(if numbered { d.padding } else { d.gap })
            .rounded(radius)
            .overflow_hidden()
            .when(self.disabled, |el| el.opacity(t.elevation.disabled_opacity))
            .when(!self.disabled, |el| {
                let hover_state = state.clone();
                let down = state.clone();
                let up = state.clone();
                el.focusable()
                    .tab_stop(true)
                    .cursor_pointer()
                    .on_hover(move |active, _, cx| {
                        hover_state.update(cx, |s, cx| {
                            let now = cx.background_executor().now();
                            s.hover.redirect(*active, motion.normal, now);
                            if !active {
                                s.press.redirect(false, motion.fast, now);
                            }
                            cx.notify();
                        });
                    })
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        down.update(cx, |s, cx| {
                            s.press
                                .redirect(true, motion.fast, cx.background_executor().now());
                            cx.notify();
                        });
                    })
                    .on_mouse_up(MouseButton::Left, move |_, _, cx| {
                        up.update(cx, |s, cx| {
                            s.press
                                .redirect(false, motion.fast, cx.background_executor().now());
                            cx.notify();
                        });
                    })
                    .focus_visible(|s| s.shadow(d.focus_ring(c.canvas)))
                    .when_some(self.on_select, |el, select| {
                        el.on_click(move |event, window, cx| {
                            let bounds = state.read(cx).bounds.get();
                            let local = match event {
                                ClickEvent::Keyboard(key) => key.bounds.center(),
                                _ => event.position(),
                            } - bounds.origin;
                            select(&local, window, cx);
                        })
                    })
            })
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, _, cx| {
                        capture.read(cx).bounds.set(bounds);
                        if let Some(report) = &self.on_bounds {
                            report(&self.id, bounds);
                        }
                    },
                )
                .absolute()
                .inset_0(),
            )
            .child(
                div()
                    .absolute()
                    .inset(d.border * (1.1 * press))
                    .rounded(radius)
                    .bg(bg),
            )
            .when_some(self.paint.filter(|_| self.selected), |el, paint| {
                el.child(CategoryEffect::new(paint).ripple(self.ripple))
            })
            .child(content)
    }
}
