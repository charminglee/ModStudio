use modstudio_ui_kit::motion::{Motion, fade, slide};
use modstudio_ui_kit::tokens::MotionTokens;
use std::collections::HashMap;
use std::time::Instant;

const MAX_TRAVEL: f32 = 32.;

/// 一次筛选的所有位移共享起点，仅在绘制可见行时采样。
#[derive(Debug)]
pub(super) struct ModListFlipTracker {
    motion: Motion,
    last_category: String,
    last_positions: HashMap<String, f32>,
    offsets: HashMap<String, f32>,
    start: Option<Instant>,
}

impl ModListFlipTracker {
    pub(super) fn new(motion: Motion) -> Self {
        Self {
            motion,
            last_category: String::new(),
            last_positions: HashMap::new(),
            offsets: HashMap::new(),
            start: None,
        }
    }
    pub(super) fn sync_positions(
        &mut self,
        category: &str,
        positions: Vec<(String, f32)>,
        now: Instant,
    ) {
        let same_category = self.last_category == category;
        let mut next_positions = HashMap::with_capacity(positions.len());
        let mut offsets = HashMap::new();
        let remaining = self
            .start
            .map_or(0., |start| 1. - self.motion.progress(start, now));
        for (name, top) in positions {
            if same_category
                && !self.motion.duration.is_zero()
                && let Some(previous) = self.last_positions.get(&name)
            {
                let current = previous + self.offsets.get(&name).copied().unwrap_or(0.) * remaining;
                let delta = current - top;
                if delta.abs() >= 1. {
                    offsets.insert(name.clone(), delta.clamp(-MAX_TRAVEL, MAX_TRAVEL));
                }
            }
            next_positions.insert(name, top);
        }
        self.last_category = category.to_owned();
        self.last_positions = next_positions;
        self.start = (!offsets.is_empty()).then_some(now);
        self.offsets = offsets;
    }

    pub(super) fn sample(&self, name: &str, now: Instant) -> Option<(f32, f32)> {
        let start = self.start?;
        let travel = *self.offsets.get(name)?;
        if !self.is_active(now) {
            return None;
        }
        let t = self.motion.progress(start, now);
        Some((slide(travel, t), fade(0.72 + 0.28 * t)))
    }
    pub(super) fn is_active(&self, now: Instant) -> bool {
        self.start
            .is_some_and(|start| now.saturating_duration_since(start) < self.motion.duration)
    }
    pub(super) fn advance(&mut self, now: Instant) -> bool {
        if self.is_active(now) {
            return true;
        }
        self.start = None;
        self.offsets.clear();
        false
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ModStatusKind {
    Uninstalled,
    Installed,
    Invalid,
}

impl ModStatusKind {
    pub(super) const fn from_flags(installed: bool, invalid: bool) -> Self {
        if invalid {
            Self::Invalid
        } else if installed {
            Self::Installed
        } else {
            Self::Uninstalled
        }
    }
}

/// 分别追踪安装状态与失效状态，仅为发生变化的模组保留前一状态。
#[derive(Debug)]
pub(super) struct ModStatusTransitionTracker {
    color: Motion,
    tint: Motion,
    last_states: HashMap<String, ModStatusKind>,
    active_fades: HashMap<String, (ModStatusKind, Instant)>,
}

impl ModStatusTransitionTracker {
    pub(super) fn new(motion: &MotionTokens) -> Self {
        Self {
            color: motion.hover,
            tint: motion.tint,
            last_states: HashMap::new(),
            active_fades: HashMap::new(),
        }
    }

    pub(super) fn sync_mods(
        &mut self,
        mods: impl IntoIterator<Item = (String, ModStatusKind)>,
        now: Instant,
    ) {
        let mut next_states = HashMap::new();
        for (name, kind) in mods {
            if let Some(&prev) = self.last_states.get(&name)
                && prev != kind
            {
                self.active_fades.insert(name.clone(), (prev, now));
            }
            next_states.insert(name, kind);
        }
        self.active_fades
            .retain(|name, _| next_states.contains_key(name));
        self.last_states = next_states;
    }

    pub(super) fn sample(&self, mod_name: &str, now: Instant) -> Option<(ModStatusKind, f32, f32)> {
        let &(prev_kind, started) = self.active_fades.get(mod_name)?;
        let elapsed = now.saturating_duration_since(started);
        if elapsed >= self.tint.duration {
            return None;
        }
        let alpha = fade(0.25 + 0.75 * self.tint.at(elapsed));
        Some((prev_kind, fade(self.color.at(elapsed)), alpha))
    }

    pub(super) fn advance(&mut self, now: Instant) -> bool {
        self.active_fades
            .retain(|_, (_, started)| now.saturating_duration_since(*started) < self.tint.duration);
        !self.active_fades.is_empty()
    }

    pub(super) fn is_active(&self, now: Instant) -> bool {
        self.active_fades
            .values()
            .any(|(_, started)| now.saturating_duration_since(*started) < self.tint.duration)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::themes;
    use std::time::Duration;
    #[test]
    fn mod_list_flip_clamps_travel_and_resets_across_categories() {
        let t0 = Instant::now();
        let reorder = themes::registry()
            .get(themes::DEFAULT_THEME)
            .unwrap()
            .motion
            .reorder;
        let mut flip = ModListFlipTracker::new(reorder);

        flip.sync_positions("娜娜莉", vec![("a".into(), 0.0), ("b".into(), 120.0)], t0);
        // 同分类内 b 从 120 上移至 20，位移差 +100 应被限幅到 +32px
        let t1 = t0 + Duration::from_millis(20);
        flip.sync_positions("娜娜莉", vec![("b".into(), 20.0)], t1);
        let (dy, op) = flip.sample("b", t1).expect("b should animate");
        assert!((dy - 32.0).abs() < 0.01);
        assert!((op - 0.72).abs() < 0.01);

        // 动画结束后自动清理
        assert!(!flip.advance(t1 + reorder.duration + Duration::from_millis(1)));
        assert!(flip.sample("b", t1 + reorder.duration).is_none());

        // 跨分类切换不应触发 FLIP
        let t2 = t1 + Duration::from_millis(400);
        flip.sync_positions("薄荷", vec![("b".into(), 200.0)], t2);
        assert!(flip.sample("b", t2).is_none());
    }

    #[test]
    fn mod_status_tracker_triggers_only_on_status_change() {
        let t0 = Instant::now();
        let motion = themes::registry()
            .get(themes::DEFAULT_THEME)
            .unwrap()
            .motion;
        let mut tracker = ModStatusTransitionTracker::new(&motion);
        tracker.sync_mods(vec![("m1".into(), ModStatusKind::Uninstalled)], t0);
        assert!(tracker.sample("m1", t0).is_none());

        let t1 = t0 + Duration::from_millis(50);
        tracker.sync_mods(vec![("m1".into(), ModStatusKind::Installed)], t1);
        let (prev, color_t, alpha) = tracker
            .sample("m1", t1 + Duration::from_millis(70))
            .expect("status change should animate");
        assert_eq!(prev, ModStatusKind::Uninstalled);
        assert!(color_t > 0.3 && color_t < 1.0);
        assert!(alpha > 0.4 && alpha < 1.0);

        assert!(!tracker.advance(t1 + motion.tint.duration + Duration::from_millis(1)));
        assert!(tracker.sample("m1", t1 + motion.tint.duration).is_none());
    }
}
