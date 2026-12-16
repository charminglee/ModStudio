use super::*;
use gpui::rgba;

#[test]
fn motion_curves_respect_endpoints_and_settle_overshoot() {
    assert_eq!(Easing::Standard.sample(0.0), 0.0);
    assert_eq!(Easing::Standard.sample(1.0), 1.0);
    let mid_out = Easing::Standard.sample(0.35);
    assert!(mid_out > 0.75 && mid_out < 1.0, "mid_out={mid_out}");

    for curve in [Easing::Standard, Easing::Emphasized] {
        assert!((0.5..0.7).contains(&curve.sample(0.25)));
        assert!(curve.sample(0.5) < 0.95);
    }

    let peak_settle = (1..100)
        .map(|i| Easing::Emphasized.sample(i as f32 / 100.0))
        .fold(0.0_f32, f32::max);
    assert!(
        peak_settle > 1.005 && peak_settle < 1.02,
        "peak_settle={peak_settle}"
    );
}

#[test]
fn elapsed_time_is_independent_of_frame_count() {
    let start = Instant::now();
    for curve in [Easing::Linear, Easing::EaseOut, Easing::EaseInOut] {
        let motion = Motion::new(500, curve);
        assert_eq!(
            motion.progress(start, start - Duration::from_millis(1)),
            0.0
        );
        assert_eq!(
            motion.progress(start, start + Duration::from_millis(125)),
            curve.sample(0.25)
        );
        assert_eq!(motion.progress(start, start + motion.duration), 1.0);
        assert_eq!(Motion::new(0, curve).progress(start, start), 1.0);
    }
}

#[test]
fn interpolation_preserves_endpoints_and_alpha() {
    let a = rgba(0xff000000).into();
    let b = rgba(0x0000ffff).into();
    assert_eq!(mix_color(a, b, -1.0), a);
    assert_eq!(mix_color(a, b, 2.0), b);
    let mid = Rgba::from(mix_color(a, b, 0.5));
    for channel in [mid.r, mid.b, mid.a] {
        assert!((channel - 0.5).abs() < 0.001);
    }
    assert!(mid.g < 0.001);
}
