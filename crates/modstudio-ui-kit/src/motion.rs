use std::time::{Duration, Instant};

use gpui::{Hsla, Rgba};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Easing {
    Linear,
    EaseOut,
    EaseInOut,
}

impl Easing {
    pub fn sample(self, progress: f32) -> f32 {
        let t = progress.clamp(0.0, 1.0);
        match self {
            Self::Linear => t,
            Self::EaseOut => 1.0 - (1.0 - t).powi(3),
            Self::EaseInOut => t * t * (3.0 - 2.0 * t),
        }
    }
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
        let elapsed = now.saturating_duration_since(start);
        if elapsed >= self.duration {
            return 1.0;
        }
        self.easing
            .sample(elapsed.as_secs_f32() / self.duration.as_secs_f32())
    }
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

pub(crate) struct Interaction {
    start: Instant,
    from: f32,
    target: bool,
}

impl Interaction {
    pub fn new(target: bool) -> Self {
        Self {
            start: Instant::now(),
            from: f32::from(target),
            target,
        }
    }

    pub fn redirect(&mut self, target: bool, motion: Motion, now: Instant) {
        if self.target != target {
            self.from = self.sample(now, motion);
            self.start = now;
            self.target = target;
        }
    }

    pub fn sample(&self, now: Instant, motion: Motion) -> f32 {
        mix(
            self.from,
            f32::from(self.target),
            motion.progress(self.start, now),
        )
    }

    pub fn frame(&self, now: Instant, motion: Motion, window: &gpui::Window) -> f32 {
        let value = self.sample(now, motion);
        if value != f32::from(self.target) && window.visibility().is_visible() {
            window.request_animation_frame();
        }
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::rgba;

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
