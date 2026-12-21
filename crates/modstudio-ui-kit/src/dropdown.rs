#[cfg(test)]
#[path = "tests/dropdown.rs"]
mod tests;

use gpui::assets::IconName;
use gpui::base::Popover;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    Anchor, AnyElement, App, Axis, Bounds, Context, InteractiveElement as _, IntoElement, ObjectFit, ParentElement as _,
    Pixels, Point, RenderImage, RenderOnce, Role, ScrollHandle, SharedString, StatefulInteractiveElement as _,
    Styled as _, StyledImage as _, Window, anchored, div, img, point, px, svg,
};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use crate::button::Button;
use crate::motion::{
    InteractionMotionBank, PresenceFrame, PresenceTransition, fade, mix_color, slide,
};
use crate::theme::{ResolvedTheme, ThemeManager};
use crate::tokens::Colors;

pub const MENU_ICON_SIZE: f32 = 15.0;

pub struct Dropdown {
    button: Button,
    name: SharedString,
}

impl Dropdown {
    pub fn new(button: Button, name: impl Into<SharedString>) -> Self {
        Self {
            button,
            name: name.into(),
        }
    }

    pub fn trigger(self, expanded: bool) -> Button {
        self.button
            .disclosure(self.name, expanded)
            .icon(if expanded {
                IconName::ChevronUp.path()
            } else {
                IconName::ChevronDown.path()
            })
    }

    pub fn menu<T: Clone + PartialEq + 'static>(
        self,
        menu: DropdownMenu<T>,
        theme: &ResolvedTheme,
    ) -> impl IntoElement + use<T> {
        if self.button.is_blocked() {
            return self.trigger(false).into_any_element();
        }
        Popover::new(menu.id.clone())
            .offset(theme.dimensions.compact_gap)
            .trigger_with(move |open, _, _| self.trigger(open).into_any_element())
            .content(move |_, window, cx| {
                menu.surface(
                    window.viewport_size().height * 0.5,
                    None,
                    cx.listener(|menu, _, window, cx| menu.dismiss(window, cx)),
                    ThemeManager::current(cx),
                )
            })
            .into_any_element()
    }
}

#[derive(Default)]
pub struct DropdownMenuState {
    index: usize,
    items: InteractionMotionBank,
    scroll: ScrollHandle,
}

impl DropdownMenuState {
    pub fn new(index: usize, keyboard: bool, cx: &App) -> Self {
        let mut state = Self {
            index,
            ..Self::default()
        };
        if keyboard {
            state.highlight(index, true, cx);
        }
        state.scroll.scroll_to_item(index);
        state
    }

    pub fn advance(&mut self, now: Instant) -> bool {
        self.items.advance(now)
    }

    fn highlight(&mut self, index: usize, active: bool, cx: &App) {
        let motion = ThemeManager::current(cx).motion;
        let now = cx.background_executor().now();
        let mut set = |i: usize, hovered| {
            self.items
                .set_hover(&i.to_string(), hovered, motion.hover, motion.slide, now);
        };
        if active && index != self.index {
            set(self.index, false);
            self.index = index;
        }
        set(index, active);
    }

    pub fn handle_key(&mut self, key: &str, count: usize, cx: &App) -> Option<MenuKey> {
        if count == 0 {
            return None;
        }
        let index = match key {
            "down" => (self.index + 1) % count,
            "up" => (self.index + count - 1) % count,
            "home" => 0,
            "end" => count - 1,
            "enter" | "space" => return Some(MenuKey::Select(self.index.min(count - 1))),
            _ => return None,
        };
        self.highlight(index, true, cx);
        self.scroll.scroll_to_item(index);
        Some(MenuKey::Move)
    }
}

pub enum MenuKey {
    Move,
    Select(usize),
}

type Change<T> = Box<dyn Fn(&T, &mut Window, &mut App)>;

enum Selection<T> {
    Single(T, Change<T>),
    Multiple(Vec<T>, Change<[T]>),
}

impl<T: Clone + PartialEq> Selection<T> {
    fn checked(&self, value: &T) -> bool {
        match self {
            Self::Single(current, _) => value == current,
            Self::Multiple(current, _) => current.contains(value),
        }
    }

    fn select(&self, value: Option<&T>, window: &mut Window, cx: &mut App) {
        match self {
            Self::Single(_, change) => {
                if let Some(value) = value {
                    change(value, window, cx);
                }
            }
            Self::Multiple(current, change) => {
                let Some(value) = value else {
                    return change(&[], window, cx);
                };
                let mut next = current.clone();
                if self.checked(value) {
                    next.retain(|v| v != value);
                } else {
                    next.push(value.clone());
                }
                change(&next, window, cx);
            }
        }
    }
}

enum OptionIcon {
    Svg(SharedString),
    Image(Arc<RenderImage>),
}

struct OptionRow<T> {
    id: SharedString,
    label: SharedString,
    icon: Option<OptionIcon>,
    value: Option<T>,
}

pub struct DropdownMenu<T> {
    id: SharedString,
    title: Option<SharedString>,
    width: Pixels,
    max_height: Option<Pixels>,
    clear: bool,
    selection: Selection<T>,
    options: Vec<OptionRow<T>>,
}

type Hover = Rc<dyn Fn(&(usize, bool), &mut Window, &mut App)>;

struct Overlay<'a> {
    frame: PresenceFrame<'a, DropdownMenuState>,
    now: Instant,
    hover: Hover,
}

impl<T: Clone + PartialEq + 'static> DropdownMenu<T> {
    pub fn single(
        id: impl Into<SharedString>,
        selected: T,
        on_change: impl Fn(&T, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self::new(id.into(), Selection::Single(selected, Box::new(on_change)))
    }

    pub fn multiple(
        id: impl Into<SharedString>,
        selected: Vec<T>,
        on_change: impl Fn(&[T], &mut Window, &mut App) + 'static,
    ) -> Self {
        Self::new(
            id.into(),
            Selection::Multiple(selected, Box::new(on_change)),
        )
    }

    fn new(id: SharedString, selection: Selection<T>) -> Self {
        Self {
            id,
            title: None,
            width: px(120.),
            max_height: None,
            clear: false,
            selection,
            options: Vec::new(),
        }
    }

    pub fn title(mut self, label: impl Into<SharedString>) -> Self {
        self.title = Some(label.into());
        self
    }

    pub fn min_width(mut self, width: Pixels) -> Self {
        self.width = width;
        self
    }

    pub fn max_height(mut self, height: Pixels) -> Self {
        self.max_height = Some(height);
        self
    }

    pub fn clearable(mut self) -> Self {
        self.clear = true;
        self
    }

    pub fn option(self, id: impl Into<SharedString>, label: impl Into<SharedString>, value: T) -> Self {
        self.push_option(id.into(), label.into(), value, None)
    }

    pub fn option_with_icon(
        self,
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        value: T,
        icon: impl Into<SharedString>,
    ) -> Self {
        self.push_option(id.into(), label.into(), value, Some(OptionIcon::Svg(icon.into())))
    }

    pub fn option_with_image(
        self,
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        value: T,
        image: Arc<RenderImage>,
    ) -> Self {
        self.push_option(id.into(), label.into(), value, Some(OptionIcon::Image(image)))
    }

    fn push_option(mut self, id: SharedString, label: SharedString, value: T, icon: Option<OptionIcon>) -> Self {
        self.options.push(OptionRow {
            id,
            label,
            icon,
            value: Some(value),
        });
        self
    }

    pub fn overlay<V: 'static>(
        self,
        anchor: Bounds<Pixels>,
        align: Anchor,
        frame: PresenceFrame<'_, DropdownMenuState>,
        picker: fn(&mut V) -> &mut PresenceTransition<DropdownMenuState>,
        window: &Window,
        cx: &Context<V>,
    ) -> impl IntoElement + use<T, V> {
        let theme = ThemeManager::current(cx);
        let d = theme.dimensions;
        let space = anchor
            .top()
            .max(window.viewport_size().height - anchor.bottom());
        let gap = d.compact_gap;
        let height = space - d.gap - gap - (d.compact_gap + d.border) * 2.;
        let overlay = Overlay {
            frame,
            now: cx.background_executor().now(),
            hover: Rc::new(cx.listener(move |this, &(index, active), _, cx| {
                if let Some(state) = picker(this).active_mut() {
                    state.highlight(index, active, cx);
                    cx.notify();
                }
            })),
        };
        let dismiss = cx.listener(move |this, _, _, cx| {
            picker(this).close(cx.background_executor().now());
            cx.notify();
        });
        anchored()
            .anchor(align)
            .attach(anchor, align.other_side_along(Axis::Vertical))
            .offset(point(px(0.), gap))
            .snap_to_window_with_margin(d.gap)
            .child(self.surface(height, Some(overlay), dismiss, theme))
    }

    fn surface(
        self,
        height: Pixels,
        overlay: Option<Overlay<'_>>,
        dismiss: impl Fn(&(), &mut Window, &mut App) + 'static,
        theme: &ResolvedTheme,
    ) -> gpui::AnyElement {
        let d = theme.dimensions;
        let ty = theme.typography;
        let c = theme.colors;
        let exiting = overlay.as_ref().is_some_and(|o| o.frame.exiting);
        let progress = overlay.as_ref().map_or(1., |o| o.frame.progress);
        let multiple = matches!(self.selection, Selection::Multiple(..));
        let selection = Rc::new(self.selection);
        let dismiss = Rc::new(dismiss);
        let height = if self.title.is_some() {
            height - ty.line_height - (d.small_gap + d.compact_gap) * 2. - d.border
        } else {
            height
        };
        let title = self.title.as_ref().map(|title| {
            div()
                .debug_selector(|| format!("{}-menu-title", self.id))
                .mx(d.compact_gap)
                .px(d.gap)
                .py(d.small_gap)
                .text_size(ty.label)
                .line_height(ty.line_height)
                .child(title.clone())
        });
        let options_id = SharedString::from(format!("{}-options", self.id));
        let mut options = div()
            .id(options_id.clone())
            .debug_selector(|| options_id.to_string())
            .role(Role::Menu)
            .when_some(self.title, |el, title| el.aria_label(title))
            .max_w(px(320.) - d.border * 2.)
            .max_h(self.max_height.unwrap_or(height).min(height).max(px(0.)))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .when_some(overlay.as_ref(), |el, o| {
                el.track_scroll(&o.frame.value.scroll)
            });
        let clear = (self.clear && multiple).then(|| OptionRow {
            id: format!("{}-clear", self.id).into(),
            label: "清除".into(),
            icon: None,
            value: None,
        });
        for (index, OptionRow { id, label, icon, value }) in clear.into_iter().chain(self.options).enumerate() {
            let checked = value.as_ref().is_some_and(|v| selection.checked(v));
            let clear = value.is_none();
            let t = overlay.as_ref().map_or(0., |o| {
                o.frame
                    .value
                    .items
                    .sample(&index.to_string(), o.now)
                    .hover_fast
            });
            let fg = mix_color(c.text, c.on_highlight, t);
            let selection = selection.clone();
            let dismiss = dismiss.clone();
            let has_icon = icon.is_some();
            let row = div()
                .id(id.clone())
                .debug_selector(|| id.to_string())
                .role(if clear {
                    Role::MenuItem
                } else if multiple {
                    Role::MenuItemCheckBox
                } else {
                    Role::MenuItemRadio
                })
                .aria_label(label.clone())
                .when(!clear, |row| row.aria_toggled(checked.into()))
                .mx(d.compact_gap)
                .px(d.gap)
                .py(d.small_gap)
                .gap(d.gap)
                .rounded(d.control_radius)
                .text_size(ty.label)
                .line_height(ty.line_height)
                .text_color(fg)
                .bg(c.highlight.opacity(t))
                .flex()
                .flex_shrink_0()
                .items_center()
                .justify_between()
                .when_some(icon, |row, icon| {
                    let slot = div()
                        .debug_selector(|| format!("{id}-icon"))
                        .size(px(MENU_ICON_SIZE))
                        .flex_shrink_0();
                    row.child(match icon {
                        OptionIcon::Svg(path) => slot.child(svg().path(path).size_full().text_color(fg)),
                        OptionIcon::Image(image) => slot.child(img(image).size_full().object_fit(ObjectFit::Contain)),
                    })
                })
                .child(
                    div()
                        .when(has_icon, |label| label.flex_grow(1.))
                        .min_w_0()
                        .truncate()
                        .debug_selector(|| format!("{id}-label"))
                        .child(label),
                )
                .child(
                    div()
                        .size(d.check_size)
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(checked && !multiple, |slot| {
                            slot.child(
                                div()
                                    .debug_selector(|| format!("{id}-dot"))
                                    .size(d.check_size * 0.5)
                                    .rounded_full()
                                    .bg(fg),
                            )
                        })
                        .when(checked && multiple, |slot| {
                            slot.child(
                                svg()
                                    .debug_selector(|| format!("{id}-check"))
                                    .path(IconName::Check.path())
                                    .size(d.check_size)
                                    .text_color(fg),
                            )
                        }),
                )
                .when(!exiting, |row| {
                    row.tab_index(0)
                        .cursor_pointer()
                        .focus_visible(|s| s.shadow(d.focus_ring(c.focus)))
                        .when(overlay.is_none(), |row| {
                            row.hover(|s| s.bg(c.highlight).text_color(c.on_highlight))
                        })
                        .when_some(overlay.as_ref(), |row, o| {
                            let hover = o.hover.clone();
                            row.on_hover(move |over, w, cx| hover(&(index, *over), w, cx))
                        })
                        .on_click(move |_, window, cx| {
                            cx.stop_propagation();
                            if !multiple || clear {
                                dismiss(&(), window, cx);
                            }
                            selection.select(value.as_ref(), window, cx);
                        })
                });
            options = options.child(row);
            if clear {
                options = options.child(div().flex_shrink_0().child(popup_menu_separator(&c)));
            }
        }
        let content = div()
            .id(self.id)
            .flex()
            .flex_col()
            .on_click(|_, _, cx| cx.stop_propagation())
            .when_some(title, |el, title| {
                el.child(title).child(popup_menu_separator(&c))
            })
            .child(options);
        popup_menu_surface(theme, self.width.into(), progress, exiting, content).into_any_element()
    }
}

#[derive(IntoElement)]
pub struct ContextMenu {
    id: &'static str,
    position: Point<Pixels>,
    min_width: f32,
    progress: f32,
    exiting: bool,
    content: AnyElement,
}

impl ContextMenu {
    pub fn new(id: &'static str, position: Point<Pixels>, min_width: f32, content: impl IntoElement) -> Self {
        Self {
            id,
            position,
            min_width,
            progress: 1.,
            exiting: false,
            content: content.into_any_element(),
        }
    }

    pub fn transition<T>(mut self, frame: &PresenceFrame<'_, T>) -> Self {
        self.progress = frame.progress;
        self.exiting = frame.exiting;
        self
    }
}

impl RenderOnce for ContextMenu {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = ThemeManager::current(cx);
        let d = theme.dimensions;
        let max_height = window.viewport_size().height - (d.gap + d.compact_gap + d.border) * 2.;
        let content = div()
            .debug_selector(|| self.id.to_string())
            .id(self.id)
            .max_h(max_height.max(px(0.)))
            .overflow_y_scroll()
            .child(self.content);
        anchored()
            .position(self.position)
            .snap_to_window_with_margin(d.gap)
            .child(popup_menu_surface(theme, self.min_width, self.progress, self.exiting, content))
    }
}

pub fn popup_menu_surface<T: IntoElement>(
    theme: &ResolvedTheme,
    min_width_px: f32,
    progress: f32,
    exiting: bool,
    content: T,
) -> impl IntoElement + use<T> {
    let colors = &theme.colors;
    let d = theme.dimensions;
    let alpha = fade(progress);
    let inset_scale = slide(if exiting { 2.5 } else { 4.5 }, alpha);
    let shift_y = slide(if exiting { -2.0 } else { -4.0 }, alpha);
    let shadow_color = theme.elevation.menu_shadow.opacity(alpha);

    div()
        .occlude()
        .relative()
        .top(px(shift_y))
        .opacity(alpha)
        .min_w(px((min_width_px - inset_scale * 2.0).max(120.0)))
        .child(
            div()
                .absolute()
                .left(px(4.0))
                .top(px(5.0))
                .right(px(-4.0))
                .bottom(px(-5.0))
                .rounded(d.dialog_radius)
                .bg(shadow_color),
        )
        .child(
            div()
                .relative()
                .w_full()
                .py(d.compact_gap)
                .rounded(d.dialog_radius)
                .bg(colors.surface)
                .text_color(colors.text)
                .border(d.border)
                .border_color(colors.text)
                .flex()
                .flex_col()
                .child(content),
        )
}

pub fn popup_menu_separator(colors: &Colors) -> impl IntoElement + use<> {
    div().my(px(4.0)).h(px(1.0)).w_full().bg(colors.border)
}
