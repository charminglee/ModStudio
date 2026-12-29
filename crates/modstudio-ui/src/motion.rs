use std::time::{Duration, Instant};

pub use nyui::motion::mix_color;
use nyui::motion::{Easing as Curve, Interpolate, StaggerOrigin, Timing};
use nyui::tokens::{MotionSpec, PresenceSpec};

mod interaction;
pub use interaction::{InteractionHost, InteractionMotionBank, InteractionSample};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Easing {
    Linear,
    Ease,
    EaseIn,
    EaseOut,
    EaseInOut,
    CssEaseOut,
    Standard,
    Emphasized,
    SlideIn,
    SlideOut,
}

impl Easing {
    fn curve(self) -> Curve {
        let cubic = |x1, y1, x2, y2| Curve::CubicBezier { x1, y1, x2, y2 };
        match self {
            Self::Linear => Curve::Linear,
            Self::Ease => Curve::Ease,
            Self::EaseIn => Curve::EaseIn,
            Self::CssEaseOut => Curve::EaseOut,
            Self::EaseOut => cubic(1. / 3., 1., 2. / 3., 1.),
            Self::EaseInOut => cubic(1. / 3., 0., 2. / 3., 1.),
            Self::Standard => cubic(0.25, 0.7, 0.35, 1.),
            Self::Emphasized => cubic(0.32, 0.76, 0.41, 1.08),
            Self::SlideIn => cubic(0.22, 0.61, 0.36, 1.),
            Self::SlideOut => cubic(0.4, 0., 0.75, 0.65),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Motion {
    pub duration: Duration,
    pub easing:   Easing,
}

impl Motion {
    pub fn new(ms: u64, easing: Easing) -> Self {
        Self {
            duration: Duration::from_millis(ms),
            easing,
        }
    }

    pub fn spec(self) -> MotionSpec {
        MotionSpec {
            duration: self.duration,
            easing:   self.easing.curve(),
        }
    }

    pub fn at(self, elapsed: Duration) -> f32 {
        Timing::new(self.duration)
            .ease(self.easing.curve())
            .sample(elapsed)
            .directed_progress
    }

    pub fn progress(self, start: Instant, now: Instant) -> f32 {
        self.at(now.saturating_duration_since(start))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PresenceMotion {
    pub enter: Motion,
    pub exit:  Motion,
}

impl PresenceMotion {
    pub fn spec(self) -> PresenceSpec {
        PresenceSpec {
            enter: self.enter.spec(),
            exit:  self.exit.spec(),
        }
    }
}

pub fn fade(progress: f32) -> f32 {
    progress.clamp(0., 1.)
}

pub fn slide(distance: f32, progress: f32) -> f32 {
    distance.interpolate(&0., progress)
}

pub fn content_in_offset_y(progress: f32) -> f32 {
    slide(8., progress)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stagger {
    pub item:      Motion,
    pub step:      Duration,
    pub max_delay: Duration,
    pub limit:     usize,
}

impl Stagger {
    fn delay(self, index: usize) -> Duration {
        nyui::motion::Stagger::new(self.step, StaggerOrigin::First)
            .delay(index, self.limit)
            .min(self.max_delay)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct OneShotTransition {
    start:   Option<Instant>,
    motion:  Motion,
    stagger: Option<Stagger>,
}

impl OneShotTransition {
    pub fn start(now: Instant, motion: Motion) -> Self {
        Self {
            start: (!motion.duration.is_zero()).then_some(now),
            motion,
            stagger: None,
        }
    }

    pub fn staggered(now: Instant, stagger: Stagger) -> Self {
        Self {
            stagger: Some(stagger),
            ..Self::start(now, stagger.item)
        }
    }

    pub fn settled() -> Self {
        Self {
            start:   None,
            motion:  Motion::new(0, Easing::Linear),
            stagger: None,
        }
    }

    pub fn sample(&self, now: Instant) -> f32 {
        self.item(now, 0)
    }

    pub fn item(&self, now: Instant, index: usize) -> f32 {
        let Some(start) = self.start else { return 1. };
        let mut elapsed = now.saturating_duration_since(start);
        if let Some(list) = self.stagger {
            if index >= list.limit {
                return 1.;
            }
            elapsed = elapsed.saturating_sub(list.delay(index));
        }
        self.motion.at(elapsed)
    }

    pub fn is_active(&self, now: Instant) -> bool {
        let Some(start) = self.start else { return false };
        let delay = self.stagger.map_or(Duration::ZERO, |s| s.delay(usize::MAX));
        now.saturating_duration_since(start) < self.motion.duration + delay
    }

    pub fn advance(&mut self, now: Instant) -> bool {
        if !self.is_active(now) {
            self.start = None;
        }
        self.start.is_some()
    }
}

// 拖动、背景和浮层会在窗口绘制之外改向，按事件与页面共用的 GPUI 时钟采样。
#[derive(Clone, Copy, Debug, Default)]
pub struct ScalarTransition {
    target:  f32,
    pending: Option<(f32, Motion, Instant)>,
}

impl ScalarTransition {
    pub fn new(target: f32) -> Self {
        Self { target, pending: None }
    }

    pub fn snap(&mut self, value: f32) {
        *self = Self::new(value);
    }

    pub fn set_target(&mut self, next: f32, motion: Motion, now: Instant) {
        if motion.duration.is_zero() {
            self.snap(next);
        } else if self.target != next {
            self.pending = Some((self.value(now), motion, now));
            self.target = next;
        }
    }

    pub fn value(&self, now: Instant) -> f32 {
        match self.pending {
            Some((from, motion, start)) => from.interpolate(&self.target, motion.progress(start, now)),
            None => self.target,
        }
    }

    pub fn is_active(&self, now: Instant) -> bool {
        self.pending
            .is_some_and(|(_, motion, start)| now.saturating_duration_since(start) < motion.duration)
    }

    pub fn advance(&mut self, now: Instant) -> bool {
        if !self.is_active(now) {
            self.pending = None;
        }
        self.pending.is_some()
    }
}

pub struct PresenceTransition<T> {
    motion:   PresenceMotion,
    snapshot: Option<T>,
    opacity:  ScalarTransition,
}

pub struct PresenceFrame<'a, T> {
    pub value:    &'a T,
    pub progress: f32,
    pub exiting:  bool,
}

impl<T> PresenceTransition<T> {
    pub fn new(motion: PresenceMotion) -> Self {
        Self {
            motion,
            snapshot: None,
            opacity: ScalarTransition::default(),
        }
    }

    pub fn is_open(&self) -> bool {
        self.opacity.target == 1.
    }

    pub fn is_mounted(&self) -> bool {
        self.snapshot.is_some()
    }

    pub fn value(&self) -> Option<&T> {
        self.snapshot.as_ref()
    }

    pub fn active_mut(&mut self) -> Option<&mut T> {
        if self.is_open() { self.snapshot.as_mut() } else { None }
    }

    pub fn open(&mut self, value: T, now: Instant) {
        self.snapshot = Some(value);
        if !self.is_open() {
            self.redirect(1., self.motion.enter, now);
        }
    }

    pub fn reopen(&mut self, value: T, now: Instant) {
        self.opacity.snap(0.);
        self.open(value, now);
    }

    pub fn close(&mut self, now: Instant) {
        if self.is_open() {
            if self.motion.exit.duration.is_zero() {
                self.dismiss();
            } else {
                self.redirect(0., self.motion.exit, now);
            }
        }
    }

    fn redirect(&mut self, target: f32, mut motion: Motion, now: Instant) {
        let current = fade(self.opacity.value(now));
        // 同帧打开再关闭时也保留短暂的退场拦截，防止抬键落到底层。
        motion.duration = motion.duration.mul_f32((target - current).abs().max(0.15));
        self.opacity.set_target(target, motion, now);
    }

    pub fn snap_present(&mut self, value: T) {
        self.opacity.snap(1.);
        self.snapshot = Some(value);
    }

    pub fn dismiss(&mut self) {
        self.opacity.snap(0.);
        self.snapshot = None;
    }

    pub fn advance(&mut self, now: Instant) -> bool {
        let running = self.opacity.advance(now);
        if !running && !self.is_open() {
            self.snapshot = None;
        }
        running
    }

    pub fn is_animating(&self, now: Instant) -> bool {
        self.opacity.is_active(now)
    }

    pub fn sample(&self, now: Instant) -> Option<PresenceFrame<'_, T>> {
        let value = self.value()?;
        let exiting = !self.is_open();
        if exiting && !self.is_animating(now) {
            return None;
        }
        Some(PresenceFrame {
            value,
            progress: self.opacity.value(now),
            exiting,
        })
    }
}

#[cfg(test)]
#[path = "tests/motion.rs"]
mod tests;
