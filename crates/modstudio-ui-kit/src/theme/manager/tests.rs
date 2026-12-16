use std::time::Duration;

use crate::motion::mix_color;
use crate::theme::{NTE, SP, nte};
use crate::tokens::{ButtonOverride, CategoryPaint};
use gpui::component::theme::Theme;
use gpui::{TestAppContext, px, rgb};

use super::*;

const FIXTURE: ThemeId = ThemeId("fixture");

fn registry() -> ThemeRegistry {
    let mut registry = ThemeRegistry::default();
    registry.register(nte()).unwrap();
    let mut fixture = nte();
    fixture.id = FIXTURE;
    fixture.colors.accent = rgb(0x2366cc).into();
    fixture.colors.background_mask = fixture.colors.inverse.opacity(0.2);
    fixture.primary_button.background = Some(fixture.colors.success);
    fixture.typography.base = px(18.0);
    fixture.dimensions.control_radius = px(2.0);
    fixture.elevation.disabled_opacity = 0.8;
    fixture.elevation.overlay_shadow[0].blur_radius = px(24.0);
    fixture.elevation.menu_shadow = fixture.colors.accent;
    fixture.categories.clear();
    registry.register(fixture).unwrap();
    registry
}

#[gpui::test]
fn switching_preserves_composition_text_and_focus(cx: &mut TestAppContext) {
    use crate::form::{InputState, TextInput};
    use gpui::EntityInputHandler as _;
    use gpui::{AppContext as _, Context, Entity, Focusable, IntoElement, Render};
    struct Field(Entity<InputState>);

    impl Render for Field {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            TextInput::new(&self.0)
        }
    }

    cx.update(|cx| {
        gpui::init(cx);
        ThemeManager::install(registry(), NTE, cx).unwrap();
    });
    let mut handles = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let input = cx.new(|cx| InputState::new(window, cx));
        let field = cx.new(|_| Field(input.clone()));
        handles = Some((input, field.clone()));
        gpui::base::Root::new(field, window, cx)
    });
    let (input, field) = handles.unwrap();
    cx.update(|window, cx| window.focus(&input.focus_handle(cx), cx));
    cx.simulate_input("099");
    cx.run_until_parked();
    cx.update(|window, cx| {
        input.update(cx, |state, cx| {
            state.replace_and_mark_text_in_range(None, "mo", Some(2..2), window, cx);
            state.replace_and_mark_text_in_range(None, "mozu", Some(4..4), window, cx);
        });
        ThemeManager::switch_to(FIXTURE, window, cx).unwrap();
        for _ in 0..5 {
            cx.background_executor()
                .advance_clock(Duration::from_millis(100));
            window.simulate_next_frame(cx);
            assert_eq!(
                Theme::global(cx).primary,
                ThemeManager::current(cx).colors.accent
            );
            assert_eq!(field.read(cx).0.entity_id(), input.entity_id());
            input.update(cx, |state, cx| {
                assert_eq!(state.value().as_ref(), "099mozu");
                assert_eq!(state.marked_text_range(window, cx), Some(3..7));
            });
            assert!(input.focus_handle(cx).is_focused(window));
        }
    });
    cx.update(|window, cx| {
        input.update(cx, |state, cx| {
            state.replace_text_in_range(None, "模组", window, cx);
            assert_eq!(state.marked_text_range(window, cx), None);
            assert_eq!(state.value().as_ref(), "099模组");
        });
    });
    cx.simulate_keystrokes("ctrl-z");
    cx.update(|window, cx| {
        input.update(cx, |state, cx| {
            assert_eq!(state.value().as_ref(), "099");
            state.replace_and_mark_text_in_range(None, "yi", Some(2..2), window, cx);
            state.replace_text_in_range(None, "", window, cx);
            assert_eq!(state.marked_text_range(window, cx), None);
            assert_eq!(state.value().as_ref(), "099");
        });
    });
    cx.simulate_keystrokes("backspace");
    cx.update(|_, cx| assert_eq!(input.read(cx).value().as_ref(), "09"));
}

#[test]
fn registration_rejects_invalid_and_duplicate_definitions_without_replacement() {
    let mut registry = registry();
    let mut invalid = nte();
    invalid.id = ThemeId("");
    assert_eq!(
        registry.register(invalid),
        Err(ThemeError::Invalid(ThemeId("")))
    );
    let mut invalid = nte();
    invalid.id = ThemeId("invalid");
    invalid.dimensions.control_height = px(f32::NAN);
    assert_eq!(
        registry.register(invalid),
        Err(ThemeError::Invalid(ThemeId("invalid")))
    );
    for i in 0..6 {
        let mut theme = nte();
        theme.id = ThemeId("invalid");
        match i {
            0 => theme.typography.bold = gpui::FontWeight(0.),
            1 => theme.dimensions.badge_radius = px(-1.),
            2 => theme.elevation.inverse_disabled_opacity = -0.1,
            3 => theme.elevation.busy_opacity = f32::NAN,
            4 => theme.typography.compact_metric_line = px(0.),
            _ => theme.elevation.overlay_shadow[0].blur_radius = px(f32::NAN),
        }
        assert_eq!(
            registry.register(theme),
            Err(ThemeError::Invalid(ThemeId("invalid")))
        );
    }
    let mut duplicate = nte();
    duplicate.colors.canvas = duplicate.colors.text;
    assert_eq!(
        registry.register(duplicate),
        Err(ThemeError::Duplicate(NTE))
    );
    let nte = registry.get(NTE).unwrap();
    assert_eq!(nte.colors.canvas, rgb(0xf3efe6).into());
    assert!(std::ptr::eq(nte, registry.get(NTE).unwrap()));
    assert_eq!(registry.ids().len(), 2);
}

#[test]
fn button_inherits_then_respects_component_and_instance_overrides() {
    let registry = registry();
    let nte = registry.get(NTE).unwrap();
    assert_eq!(nte.components.primary_button.background, nte.colors.accent);
    let fixture = registry.get(FIXTURE).unwrap();
    let button = fixture.components.primary_button;
    assert_eq!(button.background, fixture.colors.success);
    assert_eq!(button.foreground, fixture.colors.on_accent);
    let special = button.with_override(ButtonOverride {
        background: Some(fixture.colors.warning),
        ..Default::default()
    });
    assert_eq!(special.background, fixture.colors.warning);
    assert_eq!(special.foreground, button.foreground);
    assert_eq!(fixture.components.primary_button, button);
}

#[test]
fn category_paint_is_optional_and_does_not_override_the_accent() {
    let mut theme = nte();
    let a = theme.colors.success;
    let b = theme.colors.warning;
    let mut registry = ThemeRegistry::default();
    assert_eq!(theme.categories.len(), 20);
    theme.categories.insert("材质", CategoryPaint::Static(a));
    theme
        .categories
        .insert("界面", CategoryPaint::Gradient(a, b));
    registry.register(theme).unwrap();
    let theme = registry.get(NTE).unwrap();
    assert_eq!(theme.category("其他"), None);
    for (name, stops) in [("材质", [a, a]), ("界面", [a, b])] {
        let paint = theme.category(name).unwrap();
        assert_eq!(paint.stops(0.0), stops);
        assert_eq!(paint.stops(0.7), stops);
        assert!(!paint.is_animated());
    }
    let cycle = theme.category("娜娜莉").unwrap();
    assert!(cycle.is_animated());
    for (i, hex) in [0xf56b85, 0xbf254c, 0xfff1e4, 0xa298a7]
        .into_iter()
        .enumerate()
    {
        assert_eq!(cycle.stops(i as f32 / 4.0), [rgb(hex).into(); 2]);
    }
    assert_eq!(cycle.stops(-0.125), cycle.stops(0.875));
    assert_eq!(cycle.stops(0.0), cycle.stops(1.0));
    assert_eq!(theme.colors.accent, rgb(0xce3e35).into());
}

#[gpui::test]
fn shared_progress_reversal_discrete_boundary_and_idle(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui::init(cx);
        ThemeManager::install(registry(), NTE, cx).unwrap();
    });
    let cx = cx.add_empty_window();
    cx.update(|window, cx| {
        let retained = ThemeManager::snapshot(cx);
        assert!(std::ptr::eq(retained.as_ref(), ThemeManager::current(cx)));
        let old = ThemeManager::current(cx).clone();
        let target = ThemeManager::registry(cx).get(FIXTURE).unwrap().clone();
        assert_eq!(Theme::global(cx).colors.primary, old.colors.accent);
        assert_eq!(Theme::global(cx).radius, old.dimensions.control_radius);
        let unknown = ThemeId("missing");
        assert_eq!(
            ThemeManager::switch_to(unknown, window, cx),
            Err(ThemeError::Unknown(unknown))
        );
        assert_eq!(ThemeManager::target(cx), NTE);
        ThemeManager::switch_to(FIXTURE, window, cx).unwrap();
        let t = cx.global::<ThemeManager>().transition.as_ref().unwrap();
        let mid = t.sample(t.start + Duration::from_millis(250)).unwrap();
        assert_eq!(
            mid.colors.accent,
            mix_color(old.colors.accent, target.colors.accent, 0.5)
        );
        assert_eq!(
            mid.components.primary_button.background,
            mix_color(old.colors.accent, target.colors.success, 0.5)
        );
        assert_eq!(old.colors.background_mask.a, 0.5);
        assert!((mid.colors.background_mask.a - 0.35).abs() < 0.0001);
        assert_eq!(mid.elevation.overlay_shadow[0].blur_radius, px(24.5));
        assert!((mid.elevation.disabled_opacity - 0.65).abs() < 0.0001);
        assert_eq!(
            mid.elevation.menu_shadow,
            mix_color(old.elevation.menu_shadow, target.elevation.menu_shadow, 0.5)
        );
        assert_eq!(mid.dimensions, old.dimensions);
        assert_eq!(mid.typography, old.typography);
        assert_eq!(t.sample(t.start + target.motion.theme.duration), None);

        cx.background_executor()
            .advance_clock(Duration::from_millis(200));
        window.simulate_next_frame(cx);
        let frame = ThemeManager::current(cx).clone();
        assert_eq!(Theme::global(cx).colors.primary, frame.colors.accent);
        assert_eq!(
            Theme::global(cx).colors.button_primary,
            frame.components.primary_button.background
        );
        assert_eq!(Theme::global(cx).font_size, old.typography.base);
        ThemeManager::switch_to(NTE, window, cx).unwrap();
        let reversed = cx.global::<ThemeManager>().transition.as_ref().unwrap();
        assert_eq!(reversed.from, frame);
        assert_eq!(reversed.sample(reversed.start), Some(frame));
        ThemeManager::switch_to(FIXTURE, window, cx).unwrap();
        ThemeManager::switch_to(FIXTURE, window, cx).unwrap();
        cx.background_executor()
            .advance_clock(Duration::from_secs(1));
        assert_eq!(window.simulate_next_frame(cx), 1);
        assert_eq!(ThemeManager::current(cx), &target);
        assert_eq!(retained.as_ref(), &old);
        assert_eq!(Theme::global(cx).radius, target.dimensions.control_radius);
        assert_eq!(Theme::global(cx).font_size, target.typography.base);
        assert_eq!(window.simulate_next_frame(cx), 0);
        ThemeManager::switch_to(FIXTURE, window, cx).unwrap();
        assert_eq!(window.simulate_next_frame(cx), 0);
    });
}

#[gpui::test]
fn builtins_include_silver_palace_and_switch_smoothly(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui::init(cx);
        let registry = ThemeRegistry::builtins();
        let ids: Vec<_> = registry.ids().collect();
        assert_eq!(ids, vec![NTE, SP]);
        let sp = registry.get(SP).unwrap();
        assert_eq!(sp.dimensions, registry.get(NTE).unwrap().dimensions);
        assert_eq!(sp.categories().len(), 4);
        assert!(sp.category("侦探").unwrap().is_animated());
        assert_ne!(sp.colors.accent, sp.colors.focus);
        ThemeManager::install(registry, NTE, cx).unwrap();
    });
    let cx = cx.add_empty_window();
    cx.update(|window, cx| {
        ThemeManager::switch_to(SP, window, cx).unwrap();
        assert_eq!(ThemeManager::target(cx), SP);
        cx.background_executor()
            .advance_clock(Duration::from_secs(1));
        window.simulate_next_frame(cx);
        let current = ThemeManager::current(cx);
        assert_eq!(current.id, SP);
        assert_eq!(Theme::global(cx).colors.primary, current.colors.accent);
        assert_eq!(Theme::global(cx).radius, current.dimensions.control_radius);
    });
}
