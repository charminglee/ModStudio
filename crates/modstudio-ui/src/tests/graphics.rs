use super::*;
use crate::themes;

#[test]
fn skyline_freezes_once_across_blur_and_hide_then_resumes_at_the_same_phase() {
    let start = Instant::now();
    let at = |secs| start + Duration::from_secs(secs);
    let period = Duration::from_secs(40);
    let mut city = CityScroll::new(start, true);
    city.set_running(false, at(10));
    city.set_running(false, at(20));
    assert_eq!(city.offset(period), -0.25);
    city.set_running(true, at(60));
    city.set_running(true, at(65));
    assert_eq!((city.offset(period) - 1.5).rem_euclid(1.), 0.75);
    city.set_running(false, at(70));
    assert_eq!(city.offset(period), -0.5);
    assert_eq!(city.offset(Duration::ZERO), 0.);

    let mut inactive = CityScroll::new(start, false);
    inactive.set_running(false, at(5));
    assert_eq!(inactive.offset(period), 0.);
    inactive.set_running(true, at(90));
    inactive.set_running(true, at(95));
    assert_eq!(inactive.paused, Duration::from_secs(90));
    inactive.set_running(false, at(100));
    assert_eq!(inactive.offset(period), -0.25);
}

#[test]
fn group_heading_action_colors_stay_opaque_and_honor_disabled_across_themes() {
    let registry = themes::registry();
    let idle = InteractionSample::default();
    let hovered = InteractionSample {
        hover_fast: 1.0,
        hover_normal: 1.0,
        press: 0.0,
    };
    let pressed = InteractionSample {
        hover_fast: 1.0,
        hover_normal: 1.0,
        press: 1.0,
    };

    for id in registry.ids() {
        let theme = themes::resolve(&registry.get(id).unwrap());

        let (off_bg, off_fg) = group_heading_action_colors(&theme, false, false, idle);
        let (off_hover_bg, off_hover_fg) = group_heading_action_colors(&theme, false, false, hovered);
        let (off_press_bg, _) = group_heading_action_colors(&theme, false, false, pressed);
        let (off_dis_bg, off_dis_fg) = group_heading_action_colors(&theme, false, true, pressed);
        assert_eq!(off_bg, theme.colors.text);
        assert_eq!(off_fg, theme.colors.inverse_text_subtle);
        assert_eq!(off_hover_bg, theme.colors.inverse_navigation_hover);
        assert_eq!(off_hover_fg, theme.colors.canvas);
        assert_ne!(off_press_bg, off_hover_bg);
        assert_eq!(off_dis_bg, theme.colors.text);
        assert!((off_dis_fg.a - theme.elevation.inverse_disabled_opacity).abs() < 1e-4);

        let (on_bg, on_fg) = group_heading_action_colors(&theme, true, false, idle);
        let (on_hover_bg, _) = group_heading_action_colors(&theme, true, false, hovered);
        let (on_press_bg, _) = group_heading_action_colors(&theme, true, false, pressed);
        let (on_dis_bg, on_dis_fg) = group_heading_action_colors(&theme, true, true, pressed);
        assert_eq!(on_bg, theme.colors.accent);
        assert_eq!(on_fg, theme.colors.on_accent);
        assert_eq!(on_hover_bg.a, 1.0);
        assert_ne!(on_hover_bg, on_bg);
        assert_eq!(on_press_bg, theme.colors.accent_pressed);
        assert_eq!(on_dis_bg, theme.colors.accent);
        assert!((on_dis_fg.a - theme.elevation.disabled_opacity).abs() < 1e-4);
    }
}
