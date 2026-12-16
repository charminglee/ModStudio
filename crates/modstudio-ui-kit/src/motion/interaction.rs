use super::{Motion, ScalarTransition, fade, scale};
use crate::theme::ThemeManager;
use gpui::{App, Context, Window};
use std::collections::HashMap;
use std::time::Instant;

pub trait InteractionHost: Sized + 'static {
    fn interactions(&mut self) -> &mut InteractionMotionBank;

    fn bind_hover(
        cx: &mut Context<Self>,
        key: impl Into<String>,
    ) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
        let key = key.into();
        cx.listener(move |this, &hovered: &bool, _, cx| {
            let motion = &ThemeManager::current(cx).motion;
            this.interactions().set_hover(
                &key,
                hovered,
                motion.hover,
                motion.slide,
                cx.background_executor().now(),
            );
            cx.notify();
        })
    }

    fn bind_press_down(
        cx: &mut Context<Self>,
        key: impl Into<String>,
    ) -> impl Fn(&gpui::MouseDownEvent, &mut Window, &mut App) + 'static {
        let key = key.into();
        cx.listener(move |this, _: &gpui::MouseDownEvent, _, cx| {
            this.interactions().set_press(
                &key,
                true,
                ThemeManager::current(cx).motion.press,
                cx.background_executor().now(),
            );
            cx.notify();
        })
    }

    fn bind_press_up(
        cx: &mut Context<Self>,
        key: impl Into<String>,
    ) -> impl Fn(&gpui::MouseUpEvent, &mut Window, &mut App) + 'static {
        let key = key.into();
        cx.listener(move |this, _: &gpui::MouseUpEvent, _, cx| {
            this.interactions().set_press(
                &key,
                false,
                ThemeManager::current(cx).motion.hover,
                cx.background_executor().now(),
            );
            cx.notify();
        })
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct InteractionSample {
    pub hover_fast: f32,
    pub hover_normal: f32,
    pub press: f32,
}

impl InteractionSample {
    pub fn press_scale(self) -> f32 {
        scale(0.975, 1. - fade(self.press))
    }
    pub fn press_inset(self) -> f32 {
        1.1 * fade(self.press)
    }
}

#[derive(Debug, Clone)]
struct InteractionSlot {
    fast: ScalarTransition,
    normal: ScalarTransition,
    press: ScalarTransition,
}

impl Default for InteractionSlot {
    fn default() -> Self {
        Self {
            fast: ScalarTransition::new(0.),
            normal: ScalarTransition::new(0.),
            press: ScalarTransition::new(0.),
        }
    }
}

/// 为发生过交互的项保留过渡，释放且动画结束后移除槽位。
#[derive(Debug, Default)]
pub struct InteractionMotionBank {
    slots: HashMap<String, InteractionSlot>,
}

impl InteractionMotionBank {
    fn slot(&mut self, key: &str, active: bool) -> Option<&mut InteractionSlot> {
        if !active || self.slots.contains_key(key) {
            return self.slots.get_mut(key);
        }
        Some(self.slots.entry(key.to_owned()).or_default())
    }

    pub fn set_hover(
        &mut self,
        key: &str,
        hovered: bool,
        fast: Motion,
        normal: Motion,
        now: Instant,
    ) {
        let Some(slot) = self.slot(key, hovered) else {
            return;
        };
        slot.fast.set_target(f32::from(hovered), fast, now);
        slot.normal.set_target(f32::from(hovered), normal, now);
    }

    pub fn set_press(&mut self, key: &str, pressed: bool, motion: Motion, now: Instant) {
        if let Some(slot) = self.slot(key, pressed) {
            slot.press.set_target(f32::from(pressed), motion, now);
        }
    }

    /// 鼠标在元素外抬起时，解除仍保留的按压状态。
    pub fn release_all_press(&mut self, motion: Motion, now: Instant) -> bool {
        let mut changed = false;
        for slot in self.slots.values_mut() {
            if slot.press.target() > 0. {
                slot.press.set_target(0., motion, now);
                changed = true;
            }
        }
        changed
    }

    pub fn sample(&self, key: &str, now: Instant) -> InteractionSample {
        let Some(slot) = self.slots.get(key) else {
            return InteractionSample::default();
        };
        InteractionSample {
            hover_fast: slot.fast.value(now),
            hover_normal: slot.normal.value(now),
            press: slot.press.value(now),
        }
    }

    pub fn advance(&mut self, now: Instant) -> bool {
        let mut active = false;
        self.slots.retain(|_, slot| {
            let running =
                slot.fast.advance(now) | slot.normal.advance(now) | slot.press.advance(now);
            active |= running;
            running || slot.fast.target() > 0. || slot.press.target() > 0.
        });
        active
    }

    pub fn is_active(&self, now: Instant) -> bool {
        self.slots.values().any(|slot| {
            slot.fast.is_active(now) || slot.normal.is_active(now) || slot.press.is_active(now)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    #[test]
    fn interaction_bank_transitions_and_prunes_idle_slots() {
        let t0 = Instant::now();
        let motion = crate::theme::fixture::definition().motion;
        let mut bank = InteractionMotionBank::default();

        bank.set_hover("btn-a", true, motion.hover, motion.slide, t0);
        bank.set_press("btn-a", true, motion.press, t0);
        assert!(bank.is_active(t0 + Duration::from_millis(35)));
        let mid = bank.sample("btn-a", t0 + Duration::from_millis(35));
        assert!(mid.hover_fast > 0.1 && mid.hover_fast < 1.0);
        assert!(mid.press > 0.3 && mid.press <= 1.0);
        assert!(mid.press_scale() < 1.0 && mid.press_scale() >= 0.975);
        assert_eq!(bank.sample("other", t0).press_scale(), 1.0);

        let t1 = t0 + Duration::from_millis(300);
        assert!(!bank.advance(t1));
        // 离开并释放按压后，等待过渡完成应自动清理槽位
        bank.set_hover("btn-a", false, motion.hover, motion.slide, t1);
        bank.release_all_press(motion.hover, t1);
        assert!(bank.is_active(t1 + Duration::from_millis(50)));
        let t2 = t1 + Duration::from_millis(300);
        assert!(!bank.advance(t2));
        assert!(bank.slots.is_empty());
    }
}
