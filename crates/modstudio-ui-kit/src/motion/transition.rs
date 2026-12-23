use super::{Easing, Motion, fade};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stagger {
    pub item: Motion,
    pub step: Duration,
    pub max_delay: Duration,
    pub limit: usize,
}

impl Stagger {
    fn delay(self, index: usize) -> Duration {
        self.step
            .saturating_mul(index.min(u32::MAX as usize) as u32)
            .min(self.max_delay)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct OneShotTransition {
    start: Option<Instant>,
    motion: Motion,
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
            start: None,
            motion: Motion::new(0, Easing::Linear),
            stagger: None,
        }
    }

    pub fn sample(&self, now: Instant) -> f32 {
        self.start
            .map_or(1., |start| self.motion.progress(start, now))
    }

    /// 长列表仅前几项错峰，后面的行直接显示。
    pub fn item(&self, now: Instant, index: usize) -> f32 {
        let (Some(start), Some(stagger)) = (self.start, self.stagger) else {
            return self.sample(now);
        };
        if index >= stagger.limit {
            return 1.;
        }
        self.motion.at(now
            .saturating_duration_since(start)
            .saturating_sub(stagger.delay(index)))
    }

    pub fn advance(&mut self, now: Instant) -> bool {
        if self.is_active(now) {
            return true;
        }
        self.start = None;
        false
    }

    pub fn is_active(&self, now: Instant) -> bool {
        let Some(start) = self.start else {
            return false;
        };
        let delay = self
            .stagger
            .map_or(Duration::ZERO, |s| s.delay(s.limit.saturating_sub(1)));
        now.saturating_duration_since(start) < self.motion.duration.saturating_add(delay)
    }
}

/// 重复设置目标不会延长动画。改向时从当时已到达的位置继续。
#[derive(Debug, Clone, Copy)]
pub struct ScalarTransition {
    from: f32,
    target: f32,
    start: Option<Instant>,
    motion: Motion,
}

impl ScalarTransition {
    pub fn new(initial: f32) -> Self {
        Self {
            from: initial,
            target: initial,
            start: None,
            motion: Motion::new(0, Easing::Linear),
        }
    }

    pub fn target(&self) -> f32 {
        self.target
    }

    pub fn snap(&mut self, value: f32) {
        self.from = value;
        self.target = value;
        self.start = None;
    }

    pub fn set_target(&mut self, next: f32, motion: Motion, now: Instant) {
        if motion.duration.is_zero() {
            self.snap(next);
            return;
        }
        if self.target == next {
            return;
        }
        let current = self.value(now);
        if (current - next).abs() < f32::EPSILON {
            self.snap(next);
            return;
        }
        self.from = current;
        self.target = next;
        self.start = Some(now);
        self.motion = motion;
    }

    pub fn value(&self, now: Instant) -> f32 {
        let Some(start) = self.start else {
            return self.target;
        };
        let t = self.motion.progress(start, now);
        if t == 1. {
            self.target
        } else {
            self.from + (self.target - self.from) * t
        }
    }

    pub fn advance(&mut self, now: Instant) -> bool {
        if self.is_active(now) {
            return true;
        }
        self.start = None;
        false
    }

    pub fn is_active(&self, now: Instant) -> bool {
        self.start
            .is_some_and(|start| now.saturating_duration_since(start) < self.motion.duration)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PresenceMotion {
    pub enter: Motion,
    pub exit: Motion,
}

#[derive(Debug, Clone)]
pub struct PresenceTransition<T> {
    motion: PresenceMotion,
    value: Option<T>,
    progress: ScalarTransition,
}

pub struct PresenceFrame<'a, T> {
    pub value: &'a T,
    pub progress: f32,
    pub entering: bool,
    pub exiting: bool,
}

impl<T> PresenceTransition<T> {
    pub fn new(motion: PresenceMotion) -> Self {
        Self {
            motion,
            value: None,
            progress: ScalarTransition::new(0.),
        }
    }
    pub fn set_motion(&mut self, motion: PresenceMotion) {
        self.motion = motion;
    }
    pub fn is_open(&self) -> bool {
        self.progress.target() == 1.
    }
    pub fn is_mounted(&self) -> bool {
        self.value.is_some()
    }
    pub fn value(&self) -> Option<&T> {
        self.value.as_ref()
    }
    pub fn value_mut(&mut self) -> Option<&mut T> {
        self.value.as_mut()
    }

    /// 退场只保留供绘制的快照，业务事件仅操作打开的内容。
    pub fn active_mut(&mut self) -> Option<&mut T> {
        if self.is_open() {
            self.value.as_mut()
        } else {
            None
        }
    }

    pub fn open(&mut self, value: T, now: Instant) {
        self.value = Some(value);
        if !self.is_open() {
            self.redirect(1., self.motion.enter, now);
        }
    }

    pub fn reopen(&mut self, value: T, now: Instant) {
        self.progress.snap(0.);
        self.open(value, now);
    }

    pub fn close(&mut self, now: Instant) {
        if !self.is_open() {
            return;
        }
        if self.motion.exit.duration.is_zero() {
            self.dismiss();
            return;
        }
        self.redirect(0., self.motion.exit, now);
    }

    fn redirect(&mut self, target: f32, mut motion: Motion, now: Instant) {
        let current = fade(self.progress.value(now));
        let distance = (current - target).abs();
        motion.duration = motion.duration.mul_f32(distance.max(0.15));
        // 即使同一帧内开关，也要让退场快照拦截这次输入的后续事件。
        self.progress = ScalarTransition {
            from: current,
            target,
            start: (!motion.duration.is_zero()).then_some(now),
            motion,
        };
    }

    pub fn snap_present(&mut self, value: T) {
        self.progress.snap(1.);
        self.value = Some(value);
    }
    pub fn dismiss(&mut self) {
        self.progress.snap(0.);
        self.value = None;
    }
    pub fn advance(&mut self, now: Instant) -> bool {
        if self.progress.advance(now) {
            return true;
        }
        if !self.is_open() {
            self.value = None;
        }
        false
    }
    pub fn is_animating(&self, now: Instant) -> bool {
        self.progress.is_active(now)
    }

    pub fn sample(&self, now: Instant) -> Option<PresenceFrame<'_, T>> {
        let value = self.value.as_ref()?;
        let running = self.is_animating(now);
        let exiting = !self.is_open();
        if exiting && !running {
            return None;
        }
        Some(PresenceFrame {
            value,
            progress: self.progress.value(now),
            entering: !exiting && running,
            exiting,
        })
    }
}

/// 初次定位与同项滚动直接对齐，仅在切换选项时滑动。
#[derive(Debug, Clone)]
pub struct NavHighlightState {
    active_key: Option<String>,
    axes: [ScalarTransition; 4],
}

impl Default for NavHighlightState {
    fn default() -> Self {
        Self {
            active_key: None,
            axes: [ScalarTransition::new(0.); 4],
        }
    }
}

impl NavHighlightState {
    pub fn sync_target(
        &mut self,
        key: Option<&str>,
        rect: Option<(f32, f32, f32, f32)>,
        motion: Motion,
        now: Instant,
    ) {
        let (Some(key), Some((x, y, w, h))) = (key, rect) else {
            self.active_key = None;
            return;
        };
        let switched = self.active_key.as_deref() != Some(key);
        if !switched && self.is_active(now) {
            return;
        }
        for (axis, target) in self.axes.iter_mut().zip([x, y, w, h]) {
            if switched && self.active_key.is_some() {
                axis.set_target(target, motion, now);
            } else {
                axis.snap(target);
            }
        }
        if switched {
            self.active_key = Some(key.to_owned());
        }
    }

    pub fn sample(&self, now: Instant) -> Option<(f32, f32, f32, f32)> {
        self.active_key.as_ref()?;
        let [x, y, w, h] = self.axes.map(|axis| axis.value(now));
        Some((x, y, w, h))
    }

    pub fn advance(&mut self, now: Instant) -> bool {
        let mut active = false;
        for axis in &mut self.axes {
            active |= axis.advance(now);
        }
        self.active_key.is_some() && active
    }

    pub fn is_active(&self, now: Instant) -> bool {
        self.active_key.is_some() && self.axes.iter().any(|axis| axis.is_active(now))
    }
}

#[cfg(test)]
#[path = "../tests/motion/transition.rs"]
mod tests;
