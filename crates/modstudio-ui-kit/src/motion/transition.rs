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
mod tests {
    use super::*;

    #[test]
    fn samples_share_the_same_deadline_at_different_refresh_rates() {
        let start = Instant::now();
        let motion = Motion::new(250, Easing::Standard);
        for hz in [60, 120, 144] {
            let mut scalar = ScalarTransition::new(0.);
            let mut enter = OneShotTransition::start(start, motion);
            for index in 0..hz / 4 {
                let now = start + Duration::from_secs_f64(f64::from(index) / f64::from(hz));
                scalar.set_target(1., motion, now);
                assert!(scalar.advance(now) && enter.advance(now));
                assert_eq!(scalar.value(now), enter.sample(now));
            }
            let end = start + motion.duration;
            assert!(!scalar.advance(end) && !enter.advance(end));
            assert_eq!(scalar.value(end), 1.);
            assert_eq!(enter.sample(end), 1.);
        }
    }

    #[test]
    fn changes_direction_without_a_jump_and_tracks_selection() {
        let start = Instant::now();
        let motion = Motion::new(240, Easing::Standard);
        let now = start + Duration::from_millis(50);
        let mut scalar = ScalarTransition::new(0.);
        scalar.set_target(1., motion, start);
        let mid = scalar.value(now);
        assert!((0.1..1.0).contains(&mid));
        scalar.set_target(0., motion, now);
        assert_eq!(scalar.value(now), mid);
        scalar.set_target(0., Motion::new(0, Easing::Linear), now);
        assert!(!scalar.advance(now));
        assert_eq!(scalar.value(now), 0.);

        let mut nav = NavHighlightState::default();
        nav.sync_target(Some("a"), Some((0., 0., 100., 40.)), motion, start);
        assert!(!nav.is_active(start));
        nav.sync_target(Some("b"), Some((200., 0., 90., 40.)), motion, start);
        assert!(nav.is_active(now));
        let (x, _, w, _) = nav.sample(now).unwrap();
        assert!((0.0..200.).contains(&x) && (90.0..100.).contains(&w));
        nav.sync_target(None, None, motion, now);
        assert!(nav.sample(now).is_none() && !nav.advance(now));
    }

    #[test]
    fn presence_transition_supports_exit_and_interrupted_reopen() {
        let t0 = Instant::now();
        let mut p = PresenceTransition::new(PresenceMotion {
            enter: Motion::new(200, Easing::Standard),
            exit: Motion::new(160, Easing::EaseIn),
        });

        p.open("panel", t0);
        assert!(p.is_open());
        let f_mid = p.sample(t0 + Duration::from_millis(100)).unwrap();
        assert!(f_mid.entering && f_mid.progress > 0.5 && f_mid.progress < 1.0);

        // 进场完成转为稳态
        assert!(!p.advance(t0 + Duration::from_millis(210)));
        let f_done = p.sample(t0 + Duration::from_millis(210)).unwrap();
        assert!(!f_done.entering && !f_done.exiting && (f_done.progress - 1.0).abs() < 1e-4);

        // 退场期间保留快照
        let t_close = t0 + Duration::from_millis(250);
        p.close(t_close);
        assert!(!p.is_open());
        assert!(p.is_mounted());
        let f_exit = p.sample(t_close + Duration::from_millis(80)).unwrap();
        assert!(f_exit.exiting && f_exit.progress > 0.0 && f_exit.progress < 1.0);
        let exit_progress = f_exit.progress;

        // 退场中途重新打开应从当前进度无缝反向弹回，避免归零闪烁
        let t_reopen = t_close + Duration::from_millis(80);
        p.open("panel", t_reopen);
        let f_reopen = p.sample(t_reopen).unwrap();
        assert!(f_reopen.entering);
        assert!((f_reopen.progress - exit_progress).abs() < 0.02);

        p.dismiss();
        assert!(!p.is_mounted());
    }

    #[test]
    fn release_snapshot_when_exit_finishes() {
        let now = Instant::now();
        let motion = Motion::new(200, Easing::Linear);
        let mut layer = PresenceTransition::new(PresenceMotion {
            enter: motion,
            exit: motion,
        });
        layer.open("一", now);
        layer.close(now);
        assert!(!layer.is_open() && layer.active_mut().is_none());
        assert!(layer.sample(now).unwrap().exiting);
        assert!(!layer.advance(now + motion.duration));
        assert!(layer.value().is_none());
        layer.snap_present("二");
        layer.close(now);
        layer.close(now + Duration::from_millis(100));
        assert!(!layer.advance(now + motion.duration));
        assert!(!layer.is_mounted());
    }

    #[test]
    fn stagger_caps_delays_and_stops_after_the_last_item() {
        let start = Instant::now();
        let stagger = crate::theme::fixture::definition().motion.stagger;
        let mut list = OneShotTransition::staggered(start, stagger);
        for (index, delay) in [0, 24, 48, 72, 72, 72].into_iter().enumerate() {
            let now = start + Duration::from_millis(delay);
            assert_eq!(list.item(now, index), 0.);
            assert!(list.item(now + Duration::from_millis(4), index) > 0.);
        }
        assert_eq!(list.item(start, 6), 1.);
        assert!(list.advance(start + stagger.item.duration));
        assert!(!list.advance(start + stagger.item.duration + stagger.max_delay));
    }
}
