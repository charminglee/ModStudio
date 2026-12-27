#[cfg(test)]
#[path = "tests/dropdown.rs"]
mod tests;

use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use gpui::assets::IconName;
use gpui::base::{DeferredPopover, FocusTrapElement as _, GlobalState, POPUP_PRIORITY};
use gpui::prelude::FluentBuilder as _;
use gpui::{
    Anchor, AnyElement, App, Axis, Bounds, ClickEvent, Context, Element, ElementId, FocusHandle,
    Global, GlobalElementId, InspectorElementId, InteractiveElement as _, IntoElement,
    KeyDownEvent, LayoutId, ObjectFit, ParentElement as _, Pixels, Point, Position, RenderImage,
    RenderOnce, Role, ScrollHandle, SharedString, StatefulInteractiveElement as _, Style,
    Styled as _, StyledImage as _, WeakEntity, Window, anchored, canvas, deferred, div, img,
    point, px, svg,
};

use crate::button::Button;
use crate::motion::{
    InteractionMotionBank, PresenceFrame, PresenceMotion, PresenceTransition, fade, mix_color,
    slide,
};
use crate::theme::{ResolvedTheme, ThemeManager};
use crate::tokens::Colors;

pub const MENU_ICON_SIZE: f32 = 15.0;

#[derive(Default)]
struct ActiveDropdowns {
    items: Vec<WeakEntity<DropdownState>>,
}

impl Global for ActiveDropdowns {}

impl ActiveDropdowns {
    fn register(state: WeakEntity<DropdownState>, cx: &mut App) {
        if !cx.has_global::<Self>() {
            cx.set_global(Self::default());
        }
        let registry = cx.global_mut::<Self>();
        registry.items.retain(|item| item.upgrade().is_some());
        if !registry.items.iter().any(|item| item == &state) {
            registry.items.push(state);
        }
    }

    fn unregister(state: &WeakEntity<DropdownState>, cx: &mut App) {
        if cx.has_global::<Self>() {
            cx.global_mut::<Self>()
                .items
                .retain(|item| item != state && item.upgrade().is_some());
        }
    }
}

pub fn has_mounted_dropdown(cx: &App) -> bool {
    cx.try_global::<ActiveDropdowns>().is_some_and(|registry| {
        registry
            .items
            .iter()
            .filter_map(WeakEntity::upgrade)
            .any(|state| state.read(cx).presence.is_mounted())
    })
}

pub fn dismiss_dropdown(window: &mut Window, cx: &mut App) -> bool {
    let target = cx.try_global::<ActiveDropdowns>().and_then(|registry| {
        registry
            .items
            .iter()
            .rev()
            .filter_map(WeakEntity::upgrade)
            .find(|state| state.read(cx).presence.is_open())
    });
    let Some(state) = target else {
        return false;
    };
    state.update(cx, |s, cx| s.close(window, cx));
    true
}

type TriggerBuilder =
    Box<dyn FnOnce(Button, bool, &mut Window, &mut App) -> gpui::Stateful<gpui::Div>>;

pub struct Dropdown {
    button:  Button,
    name:    SharedString,
    anchor:  Anchor,
    focus:   Option<FocusHandle>,
    trigger: Option<TriggerBuilder>,
}

impl Dropdown {
    pub fn new(button: Button, name: impl Into<SharedString>) -> Self {
        Self {
            button,
            name: name.into(),
            anchor: Anchor::TopLeft,
            focus: None,
            trigger: None,
        }
    }

    pub fn anchor(mut self, anchor: Anchor) -> Self {
        self.anchor = anchor;
        self
    }

    pub fn focus_handle(mut self, handle: FocusHandle) -> Self {
        self.focus = Some(handle);
        self
    }

    pub fn trigger_with(
        mut self,
        builder: impl FnOnce(Button, bool, &mut Window, &mut App) -> gpui::Stateful<gpui::Div>+'static,
    ) -> Self {
        self.trigger = Some(Box::new(builder));
        self
    }

    pub fn menu<T: Clone+PartialEq+'static>(
        self,
        menu: DropdownMenu<T>,
    ) -> impl IntoElement+use<T> {
        DropdownHost {
            dropdown: self,
            menu,
        }
    }

    fn build_trigger(
        self,
        expanded: bool,
        focus_handle: Option<FocusHandle>,
        on_click: Option<impl Fn(&ClickEvent, &mut Window, &mut App)+'static>,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let mut button = self
            .button
            .disclosure(self.name, expanded)
            .icon(if expanded {
                IconName::ChevronUp.path()
            } else {
                IconName::ChevronDown.path()
            });
        if let Some(handle) = focus_handle {
            button = button.focus_handle(handle);
        }
        if let Some(click) = on_click {
            button = button.on_click(click);
        }
        match self.trigger {
            Some(build) => build(button, expanded, window, cx).into_any_element(),
            None => button.into_any_element(),
        }
    }
}

#[derive(IntoElement)]
struct DropdownHost<T: Clone+PartialEq+'static> {
    dropdown: Dropdown,
    menu:     DropdownMenu<T>,
}

impl<T: Clone+PartialEq+'static> RenderOnce for DropdownHost<T> {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = ThemeManager::current(cx);
        let popover_motion = theme.motion.popover;
        let now = cx.background_executor().now();
        let blocked = self.dropdown.button.is_blocked();
        let menu_id = ElementId::from(self.menu.id.clone());
        let state = window.use_keyed_state((menu_id.clone(), "dropdown"), cx, |_, cx| {
            DropdownState::new(popover_motion, cx)
        });
        if blocked {
            state.update(cx, |s, cx| s.dismiss(window, cx));
            return self
                .dropdown
                .build_trigger(false, None, None::<fn(&ClickEvent, &mut Window, &mut App)>, window, cx);
        }

        let (open, trigger_focus, focus_handle, anchor_bounds, captured, mounted) =
            state.update(cx, |s, cx| {
                let was_mounted = s.presence.is_mounted();
                let mut active = s.presence.advance(now);
                if let Some(menu) = s.presence.value_mut() {
                    active |= menu.advance(now);
                }
                if active && window.visibility().is_visible() {
                    window.request_animation_frame();
                }
                let mounted = s.presence.is_mounted();
                if was_mounted && !mounted {
                    s.finish_unmount(window, cx);
                }
                let trigger_focus = self
                    .dropdown
                    .focus
                    .clone()
                    .unwrap_or_else(|| s.trigger_focus.clone());
                (
                    s.presence.is_open(),
                    trigger_focus,
                    s.focus_handle.clone(),
                    s.anchor,
                    s.captured,
                    mounted,
                )
            });

        let align = self.dropdown.anchor;
        let initial_index = self.menu.initial_index();
        let open_state = state.clone();
        let open_focus = trigger_focus.clone();
        let trigger = self.dropdown.build_trigger(
            open,
            Some(trigger_focus),
            Some(move |event: &ClickEvent, window: &mut Window, cx: &mut App| {
                cx.stop_propagation();
                let motion = ThemeManager::current(cx).motion.popover;
                let menu = DropdownMenuState::new(initial_index, event.is_keyboard(), cx);
                open_state.update(cx, |s, cx| {
                    if s.presence.is_open() {
                        s.close(window, cx);
                    } else {
                        s.open(menu, open_focus.clone(), motion, window, cx);
                    }
                });
            }),
            window,
            cx,
        );

        let overlay = (mounted && captured).then(|| {
            let state_ref = state.read(cx);
            let frame = state_ref.presence.sample(now)?;
            let exiting = frame.exiting;
            let viewport = window.viewport_size();
            let theme = ThemeManager::current(cx);
            let d = theme.dimensions;
            let space = anchor_bounds
                .top()
                .max(viewport.height - anchor_bounds.bottom());
            let gap = d.compact_gap;
            let height = space - d.gap - gap - (d.compact_gap + d.border) * 2.;
            let (surface, key_handler) =
                self.menu
                    .surface(height, frame, now, state.clone(), focus_handle.clone(), theme);
            let menu_layer = anchored()
                .anchor(align)
                .attach(anchor_bounds, align.other_side_along(Axis::Vertical))
                .offset(point(px(0.), gap))
                .snap_to_window_with_margin(d.gap)
                .child(surface);
            let close_left = state.clone();
            let close_aux = state.clone();
            let layer = div()
                .id((menu_id.clone(), "overlay"))
                .absolute()
                .top_0()
                .left_0()
                .w(viewport.width)
                .h(viewport.height)
                .occlude()
                .tab_group()
                .focus_trap((menu_id, "trap"), &focus_handle)
                .when(exiting, |el| {
                    el.capture_key_down(|_, window, cx| {
                        window.prevent_default();
                        cx.stop_propagation();
                    })
                })
                .when(!exiting, |el| {
                    el.on_key_down(key_handler)
                        .on_click(move |_, window, cx| {
                            cx.stop_propagation();
                            close_left.update(cx, |s, cx| s.close(window, cx));
                        })
                        .on_aux_click(move |_, window, cx| {
                            cx.stop_propagation();
                            close_aux.update(cx, |s, cx| s.close(window, cx));
                        })
                })
                .child(menu_layer)
                .when(exiting, |el| el.child(div().absolute().inset_0().occlude()));
            Some(deferred(WindowLayer::new(layer)).with_priority(POPUP_PRIORITY))
        });

        div()
            .relative()
            .flex_shrink_0()
            .child(trigger)
            .child(
                canvas(
                    {
                        let state = state.clone();
                        move |bounds, window, cx| {
                            if mounted && !open {
                                return;
                            }
                            let sync = state.update(cx, |s, _| {
                                let changed = !s.captured || s.anchor != bounds;
                                s.anchor = bounds;
                                s.captured = true;
                                changed && s.presence.is_mounted()
                            });
                            if sync {
                                let state = state.clone();
                                window.defer(cx, move |_, cx| {
                                    state.update(cx, |_, cx| cx.notify());
                                });
                            }
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full()
                .top_0()
                .left_0(),
            )
            .when_some(overlay.flatten(), |el, overlay| el.child(overlay))
            .into_any_element()
    }
}

struct DropdownState {
    anchor:           Bounds<Pixels>,
    captured:         bool,
    presence:         PresenceTransition<DropdownMenuState>,
    trigger_focus:    FocusHandle,
    focus_handle:     FocusHandle,
    return_focus:     Option<FocusHandle>,
    deferred_context: Option<DeferredPopover>,
}

impl DropdownState {
    fn new(motion: PresenceMotion, cx: &mut Context<Self>) -> Self {
        Self {
            anchor:           Bounds::default(),
            captured:         false,
            presence:         PresenceTransition::new(motion),
            trigger_focus:    cx.focus_handle().tab_stop(true),
            focus_handle:     cx.focus_handle(),
            return_focus:     None,
            deferred_context: None,
        }
    }

    fn open(
        &mut self,
        menu: DropdownMenuState,
        return_focus: FocusHandle,
        motion: PresenceMotion,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let now = cx.background_executor().now();
        self.presence.set_motion(motion);
        self.presence.open(menu, now);
        self.return_focus = Some(return_focus);
        if self.deferred_context.is_none() {
            self.deferred_context = Some(GlobalState::register_deferred_popover(cx));
        }
        ActiveDropdowns::register(cx.weak_entity(), cx);
        window.release_pointer();
        window.focus(&self.focus_handle, cx);
        window.refresh();
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.presence.is_open() {
            return;
        }
        if self.focus_handle.contains_focused(window, cx) && !self.focus_handle.is_focused(window) {
            window.focus(&self.focus_handle, cx);
        }
        let now = cx.background_executor().now();
        self.presence.close(now);
        if !self.presence.is_mounted() {
            self.finish_unmount(window, cx);
        }
        cx.notify();
    }

    fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.presence.is_mounted() {
            return;
        }
        self.presence.dismiss();
        self.finish_unmount(window, cx);
        cx.notify();
    }

    fn finish_unmount(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.deferred_context = None;
        ActiveDropdowns::unregister(&cx.weak_entity(), cx);
        let restore = self.return_focus.take();
        if self.focus_handle.contains_focused(window, cx) {
            if let Some(handle) = restore {
                window.focus(&handle, cx);
            } else {
                window.blur(cx);
            }
        }
        window.defer(cx, |window, _| window.refresh());
    }
}

struct WindowLayer {
    child: AnyElement,
}

impl WindowLayer {
    fn new(child: impl IntoElement) -> Self {
        Self {
            child: child.into_any_element(),
        }
    }
}

impl Element for WindowLayer {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let child = self.child.request_layout(window, cx);
        let style = Style {
            position: Position::Absolute,
            ..Style::default()
        };
        (window.request_layout(style, [child], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        window.with_element_offset(-bounds.origin, |window| {
            self.child.prepaint(window, cx);
        });
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
    }
}

#[derive(Default)]
struct DropdownMenuState {
    index:  usize,
    items:  InteractionMotionBank,
    scroll: ScrollHandle,
}

impl DropdownMenuState {
    fn new(index: usize, keyboard: bool, cx: &App) -> Self {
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

    fn advance(&mut self, now: Instant) -> bool {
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

    fn handle_key(&mut self, key: &str, count: usize, cx: &App) -> Option<MenuKey> {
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

enum MenuKey {
    Move,
    Select(usize),
}

type Change<T> = Box<dyn Fn(&T, &mut Window, &mut App)>;

enum Selection<T> {
    Single(T, Change<T>),
    Multiple(Vec<T>, Change<[T]>),
}

impl<T: Clone+PartialEq> Selection<T> {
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
    id:    SharedString,
    label: SharedString,
    icon:  Option<OptionIcon>,
    value: Option<T>,
}

pub struct DropdownMenu<T> {
    id:         SharedString,
    title:      Option<SharedString>,
    width:      Pixels,
    max_height: Option<Pixels>,
    clear:      bool,
    selection:  Selection<T>,
    options:    Vec<OptionRow<T>>,
}

impl<T: Clone+PartialEq+'static> DropdownMenu<T> {
    pub fn single(
        id: impl Into<SharedString>,
        selected: T,
        on_change: impl Fn(&T, &mut Window, &mut App)+'static,
    ) -> Self {
        Self::new(id.into(), Selection::Single(selected, Box::new(on_change)))
    }

    pub fn multiple(
        id: impl Into<SharedString>,
        selected: Vec<T>,
        on_change: impl Fn(&[T], &mut Window, &mut App)+'static,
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

    pub fn option(
        self,
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        value: T,
    ) -> Self {
        self.push_option(id.into(), label.into(), value, None)
    }

    pub fn option_with_icon(
        self,
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        value: T,
        icon: impl Into<SharedString>,
    ) -> Self {
        self.push_option(
            id.into(),
            label.into(),
            value,
            Some(OptionIcon::Svg(icon.into())),
        )
    }

    pub fn option_with_image(
        self,
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        value: T,
        image: Arc<RenderImage>,
    ) -> Self {
        self.push_option(
            id.into(),
            label.into(),
            value,
            Some(OptionIcon::Image(image)),
        )
    }

    fn push_option(
        mut self,
        id: SharedString,
        label: SharedString,
        value: T,
        icon: Option<OptionIcon>,
    ) -> Self {
        self.options.push(OptionRow {
            id,
            label,
            icon,
            value: Some(value),
        });
        self
    }

    fn initial_index(&self) -> usize {
        let multiple = matches!(self.selection, Selection::Multiple(..));
        let offset = usize::from(self.clear && multiple);
        self.options
            .iter()
            .position(|row| {
                row.value
                    .as_ref()
                    .is_some_and(|v| self.selection.checked(v))
            })
            .map_or(0, |index| offset + index)
    }

    fn surface(
        self,
        height: Pixels,
        frame: PresenceFrame<'_, DropdownMenuState>,
        now: Instant,
        state: gpui::Entity<DropdownState>,
        focus_handle: FocusHandle,
        theme: &ResolvedTheme,
    ) -> (AnyElement, impl Fn(&KeyDownEvent, &mut Window, &mut App)+'static) {
        let d = theme.dimensions;
        let ty = theme.typography;
        let c = theme.colors;
        let exiting = frame.exiting;
        let progress = frame.progress;
        let multiple = matches!(self.selection, Selection::Multiple(..));
        let selection = Rc::new(self.selection);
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
            .track_scroll(&frame.value.scroll);
        let clear = (self.clear && multiple).then(|| OptionRow {
            id:    format!("{}-clear", self.id).into(),
            label: "清除".into(),
            icon:  None,
            value: None,
        });
        let mut values = Vec::with_capacity(usize::from(clear.is_some()) + self.options.len());
        for (index, OptionRow { id, label, icon, value }) in
            clear.into_iter().chain(self.options).enumerate()
        {
            values.push(value.clone());
            let checked = value.as_ref().is_some_and(|v| selection.checked(v));
            let clear = value.is_none();
            let t = frame
                .value
                .items
                .sample(&index.to_string(), now)
                .hover_fast;
            let fg = mix_color(c.text, c.on_highlight, t);
            let selection = selection.clone();
            let hover_state = state.clone();
            let click_state = state.clone();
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
                        OptionIcon::Svg(path) => {
                            slot.child(svg().path(path).size_full().text_color(fg))
                        }
                        OptionIcon::Image(image) => {
                            slot.child(img(image).size_full().object_fit(ObjectFit::Contain))
                        }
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
                        .on_hover(move |over, _, cx| {
                            hover_state.update(cx, |s, cx| {
                                if let Some(menu) = s.presence.active_mut() {
                                    menu.highlight(index, *over, cx);
                                    cx.notify();
                                }
                            });
                        })
                        .on_click(move |_, window, cx| {
                            cx.stop_propagation();
                            if !multiple || clear {
                                click_state.update(cx, |s, cx| s.close(window, cx));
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
            .on_aux_click(|_, _, cx| cx.stop_propagation())
            .when_some(title, |el, title| {
                el.child(title).child(popup_menu_separator(&c))
            })
            .child(options);
        let values: Rc<[Option<T>]> = values.into();
        let key_handler = move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
            if event.keystroke.modifiers.modified() {
                return;
            }
            let key = event.keystroke.key.as_str();
            if key == "escape" {
                window.prevent_default();
                cx.stop_propagation();
                state.update(cx, |s, cx| s.close(window, cx));
                return;
            }
            if key == "tab" {
                return;
            }
            if matches!(key, "enter" | "space") && !focus_handle.is_focused(window) {
                return;
            }
            let action = state.update(cx, |s, cx| {
                s.presence
                    .active_mut()
                    .and_then(|menu| menu.handle_key(key, values.len(), cx))
            });
            match action {
                Some(MenuKey::Move) => {
                    window.prevent_default();
                    cx.stop_propagation();
                    if !focus_handle.is_focused(window) {
                        window.focus(&focus_handle, cx);
                    }
                    state.update(cx, |_, cx| cx.notify());
                }
                Some(MenuKey::Select(index)) => {
                    window.prevent_default();
                    cx.stop_propagation();
                    let value = values.get(index).and_then(Option::as_ref);
                    if !multiple || value.is_none() {
                        state.update(cx, |s, cx| s.close(window, cx));
                    }
                    selection.select(value, window, cx);
                }
                None if matches!(key, "down" | "up" | "home" | "end") => {
                    window.prevent_default();
                    cx.stop_propagation();
                }
                None => {}
            }
        };
        (
            popup_menu_surface(theme, self.width.into(), progress, exiting, content)
                .into_any_element(),
            key_handler,
        )
    }
}

#[derive(IntoElement)]
pub struct ContextMenu {
    id:        &'static str,
    position:  Point<Pixels>,
    min_width: f32,
    progress:  f32,
    exiting:   bool,
    shadow:    bool,
    content:   AnyElement,
}

impl ContextMenu {
    pub fn new(id: &'static str, position: Point<Pixels>, min_width: f32, content: impl IntoElement) -> Self {
        Self {
            id,
            position,
            min_width,
            progress: 1.,
            exiting: false,
            shadow: true,
            content: content.into_any_element(),
        }
    }

    pub fn shadow(mut self, enabled: bool) -> Self {
        self.shadow = enabled;
        self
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
            .child(menu_surface(
                theme,
                self.min_width,
                self.progress,
                self.exiting,
                self.shadow,
                content,
            ))
    }
}

pub fn popup_menu_surface<T: IntoElement>(
    theme: &ResolvedTheme,
    min_width_px: f32,
    progress: f32,
    exiting: bool,
    content: T,
) -> impl IntoElement+use<T> {
    menu_surface(theme, min_width_px, progress, exiting, true, content)
}

fn menu_surface<T: IntoElement>(
    theme: &ResolvedTheme,
    min_width_px: f32,
    progress: f32,
    exiting: bool,
    shadow: bool,
    content: T,
) -> impl IntoElement+use<T> {
    let colors = &theme.colors;
    let d = theme.dimensions;
    let alpha = fade(progress);
    let inset_scale = slide(if exiting { 2.5 } else { 4.5 }, alpha);
    let shift_y = slide(if exiting { -2.0 } else { -4.0 }, alpha);

    div()
        .occlude()
        .relative()
        .top(px(shift_y))
        .opacity(alpha)
        .min_w(px((min_width_px - inset_scale * 2.0).max(80.0)))
        .when(shadow, |menu| {
            menu.child(
                div()
                    .absolute()
                    .left(px(4.0))
                    .top(px(5.0))
                    .right(px(-4.0))
                    .bottom(px(-5.0))
                    .rounded(d.dialog_radius)
                    .bg(theme.elevation.menu_shadow.opacity(alpha)),
            )
        })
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

pub fn popup_menu_separator(colors: &Colors) -> impl IntoElement+use<> {
    div().my(px(4.0)).h(px(1.0)).w_full().bg(colors.border)
}
