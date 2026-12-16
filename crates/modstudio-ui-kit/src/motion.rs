use std::time::{Duration, Instant};

use gpui::{Hsla, Rgba};

mod interaction;
mod transition;

pub use interaction::{InteractionHost, InteractionMotionBank, InteractionSample};
pub use transition::{
    NavHighlightState, OneShotTransition, PresenceFrame, PresenceMotion, PresenceTransition,
    ScalarTransition, Stagger,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Easing {
    Linear,
    EaseOut,
    EaseInOut,
    SineInOut,
    Ease,
    EaseIn,
    CssEaseOut,
    Standard,
    Emphasized,
    SlideIn,
    SlideOut,
}

impl Easing {
    pub fn sample(self, progress: f32) -> f32 {
        let t = progress.clamp(0.0, 1.0);
        if t == 0.0 || t == 1.0 {
            return t;
        }
        match self {
            Self::Linear => t,
            Self::EaseOut => 1.0 - (1.0 - t).powi(3),
            Self::SineInOut => 0.5 - 0.5 * (std::f32::consts::PI * t).cos(),
            Self::EaseInOut => t * t * (3.0 - 2.0 * t),
            Self::Ease => solve_cubic_bezier(0.25, 0.1, 0.25, 1.0, t),
            Self::EaseIn => solve_cubic_bezier(0.42, 0.0, 1.0, 1.0, t),
            Self::CssEaseOut => solve_cubic_bezier(0.0, 0.0, 0.58, 1.0, t),
            Self::Standard => solve_cubic_bezier(0.25, 0.7, 0.35, 1.0, t),
            Self::Emphasized => solve_cubic_bezier(0.32, 0.76, 0.41, 1.08, t),
            Self::SlideIn => solve_cubic_bezier(0.22, 0.61, 0.36, 1.0, t),
            Self::SlideOut => solve_cubic_bezier(0.4, 0.0, 0.75, 0.65, t),
        }
    }
}

/// 精确求解 CSS `cubic-bezier(x1, y1, x2, y2)`，保留 `y` 超出 `0..=1` 的轻微过冲。
fn solve_cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    let cx = 3.0 * x1;
    let bx = 3.0 * (x2 - x1) - cx;
    let ax = 1.0 - cx - bx;

    let cy = 3.0 * y1;
    let by = 3.0 * (y2 - y1) - cy;
    let ay = 1.0 - cy - by;

    let sample_x = |s: f32| ((ax * s + bx) * s + cx) * s;
    let sample_y = |s: f32| ((ay * s + by) * s + cy) * s;
    let slope_x = |s: f32| (3.0 * ax * s + 2.0 * bx) * s + cx;

    let mut s = x;
    for _ in 0..8 {
        let err = sample_x(s) - x;
        if err.abs() < 1e-5 {
            return sample_y(s);
        }
        let slope = slope_x(s);
        if slope.abs() < 1e-6 {
            break;
        }
        s = (s - err / slope).clamp(0.0, 1.0);
    }

    let (mut lo, mut hi) = (0.0_f32, 1.0_f32);
    s = x;
    for _ in 0..24 {
        let cur = sample_x(s);
        if (cur - x).abs() < 1e-5 {
            break;
        }
        if cur < x {
            lo = s;
        } else {
            hi = s;
        }
        s = 0.5 * (lo + hi);
    }
    sample_y(s)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Motion {
    pub duration: Duration,
    pub easing: Easing,
}

impl Motion {
    pub const fn new(ms: u64, easing: Easing) -> Self {
        Self {
            duration: Duration::from_millis(ms),
            easing,
        }
    }

    pub fn progress(self, start: Instant, now: Instant) -> f32 {
        self.at(now.saturating_duration_since(start))
    }

    pub fn at(self, elapsed: Duration) -> f32 {
        if elapsed >= self.duration {
            return 1.0;
        }
        self.easing
            .sample(elapsed.as_secs_f32() / self.duration.as_secs_f32())
    }
}

/// 进度允许轻微过冲，透明度始终限于有效范围。
pub fn fade(progress: f32) -> f32 {
    progress.clamp(0., 1.)
}

pub fn slide(distance: f32, progress: f32) -> f32 {
    (1.0 - progress) * distance
}

pub fn content_in_offset_y(progress: f32) -> f32 {
    slide(8., progress)
}

pub fn scale(from: f32, progress: f32) -> f32 {
    from + (1.0 - from) * progress
}

pub fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t.clamp(0.0, 1.0)
}

/// 在 RGBA 空间插值，避免色相跨越零点时绕行色环。
pub fn mix_color(a: Hsla, b: Hsla, t: f32) -> Hsla {
    if t <= 0.0 || a == b {
        return a;
    }
    if t >= 1.0 {
        return b;
    }
    let a = Rgba::from(a);
    let b = Rgba::from(b);
    Rgba {
        r: mix(a.r, b.r, t),
        g: mix(a.g, b.g, t),
        b: mix(a.b, b.b, t),
        a: mix(a.a, b.a, t),
    }
    .into()
}

pub(crate) struct Interaction(ScalarTransition);

impl Interaction {
    pub fn new(target: bool) -> Self {
        Self(ScalarTransition::new(f32::from(target)))
    }

    pub fn redirect(&mut self, target: bool, motion: Motion, now: Instant) {
        self.0.set_target(f32::from(target), motion, now);
    }

    pub fn frame(&self, now: Instant, window: &gpui::Window) -> f32 {
        if self.0.is_active(now) && window.visibility().is_visible() {
            window.request_animation_frame();
        }
        self.0.value(now)
    }
}

#[cfg(test)]
mod tests {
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
}
