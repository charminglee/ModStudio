use super::*;
use crate::theme::fixture;
use gpui::{Context, KeyUpEvent, Keystroke, ParentElement as _, Render, TestAppContext};

#[derive(Default)]
struct Fixture {
    clicks: usize,
    disabled: bool,
    loading: bool,
}

impl Render for Fixture {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().flex().child(
            Button::new("submit")
                .label("提交")
                .disabled(self.disabled)
                .loading(self.loading)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.clicks += 1;
                    cx.notify();
                })),
        )
    }
}

#[gpui::test]
fn pointer_keyboard_and_blocked_states(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui::init(cx);
        ThemeManager::install(fixture::registry(), fixture::BASE, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|_, _| Fixture::default());
    cx.run_until_parked();
    let center = cx.debug_bounds("submit").unwrap().center();
    cx.simulate_click(center, Default::default());
    cx.update(|w, cx| {
        assert_eq!(view.read(cx).clicks, 1);
        w.focus_next(cx);
    });
    cx.run_until_parked();
    for key in ["enter", "space"] {
        cx.simulate_keystrokes(key);
        cx.simulate_event(KeyUpEvent {
            keystroke: Keystroke::parse(key).unwrap(),
        });
    }
    cx.update(|_, cx| assert_eq!(view.read(cx).clicks, 3));
    for (disabled, loading) in [(true, false), (false, true), (true, true)] {
        cx.update(|_, cx| {
            view.update(cx, |view, cx| {
                view.disabled = disabled;
                view.loading = loading;
                cx.notify();
            })
        });
        cx.run_until_parked();
        let center = cx.debug_bounds("submit").unwrap().center();
        cx.simulate_click(center, Default::default());
        cx.simulate_keystrokes("enter");
        cx.simulate_event(KeyUpEvent {
            keystroke: Keystroke::parse("enter").unwrap(),
        });
        cx.update(|_, cx| assert_eq!(view.read(cx).clicks, 3));
    }
}

#[test]
fn toggled_palette_uses_theme_highlight_and_distinguishes_from_primary() {
    let mut def = fixture::definition();
    def.colors.surface = gpui::rgb(0xf6f7fb).into();
    def.colors.surface_hover = gpui::rgb(0xdfe3ee).into();
    def.colors.surface_pressed = gpui::rgb(0xced5e6).into();
    def.colors.text = gpui::rgb(0x131724).into();
    def.colors.text_muted = gpui::rgb(0x4e566b).into();
    def.colors.border = gpui::rgb(0x9ba4ba).into();
    def.colors.focus = gpui::rgb(0xb08a3e).into();
    def.colors.accent = gpui::rgb(0x1c3899).into();
    def.colors.on_accent = gpui::rgb(0xf6f7fb).into();
    def.colors.highlight = gpui::rgb(0xdce4f7).into();
    def.colors.on_highlight = gpui::rgb(0x112283).into();
    let mut registry = crate::theme::ThemeRegistry::default();
    registry.register(def).unwrap();
    let theme = registry.get(fixture::BASE).unwrap();
    let primary = resolve_palette(theme, ButtonVariant::Primary, None, ButtonOverride::default());
    let off = resolve_palette(theme, ButtonVariant::Secondary, Some(false), ButtonOverride::default());
    let on = resolve_palette(theme, ButtonVariant::Secondary, Some(true), ButtonOverride::default());

    assert_eq!(off.background, theme.colors.surface);
    assert_eq!(off.hover_background, theme.colors.surface_hover);
    assert_eq!(off.pressed_background, theme.colors.surface_pressed);
    assert_eq!(off.foreground, theme.colors.text_muted);
    assert_eq!(off.hover_foreground, theme.colors.text);
    assert_eq!(off.border, theme.colors.border);

    assert_eq!(on.background, theme.colors.highlight);
    assert_eq!(on.foreground, theme.colors.on_highlight);
    assert_eq!(on.hover_foreground, theme.colors.on_highlight);
    assert_eq!(on.border, theme.colors.accent);
    assert_eq!(on.focus, theme.colors.focus);
    assert_ne!(on.background, primary.background);
    assert_ne!(on.foreground, primary.foreground);
}

#[gpui::test]
fn toggled_thicker_border_keeps_button_size_stable(cx: &mut TestAppContext) {
    struct TogglePair;

    impl Render for TogglePair {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .flex()
                .child(Button::new("toggle-off").label("跟随滚动").toggled(false))
                .child(Button::new("toggle-on").label("跟随滚动").toggled(true))
                .child(
                    Button::new("toggle-icon-off")
                        .size(ButtonSize::Small)
                        .icon_only("icons/funnel.svg", "筛选")
                        .toggled(false),
                )
                .child(
                    Button::new("toggle-icon-on")
                        .size(ButtonSize::Small)
                        .icon_only("icons/funnel.svg", "筛选")
                        .toggled(true),
                )
        }
    }

    cx.update(|cx| {
        gpui::init(cx);
        ThemeManager::install(fixture::registry(), fixture::BASE, cx).unwrap();
    });
    let (_, cx) = cx.add_window_view(|_, _| TogglePair);
    cx.run_until_parked();
    assert_eq!(
        cx.debug_bounds("toggle-off").unwrap().size,
        cx.debug_bounds("toggle-on").unwrap().size
    );
    assert_eq!(
        cx.debug_bounds("toggle-icon-off").unwrap().size,
        cx.debug_bounds("toggle-icon-on").unwrap().size
    );
}
