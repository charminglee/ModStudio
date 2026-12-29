use std::collections::HashMap;
use std::time::Instant;

use nyui::gpui::{App, Context, MouseDownEvent, MouseUpEvent, Window};

use super::{Motion, ScalarTransition, fade};
use crate::themes;

pub trait InteractionHost: Sized+'static {
    fn interactions(&mut self) -> &mut InteractionMotionBank;

    fn bind_hover(cx: &mut Context<Self>, key: impl Into<String>) -> impl Fn(&bool, &mut Window, &mut App)+'static {
        let key = key.into();
        cx.listener(move |this, &hovered: &bool, _, cx| {
            let motion = &themes::current(cx).motion;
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
    ) -> impl Fn(&MouseDownEvent, &mut Window, &mut App)+'static {
        let key = key.into();
        cx.listener(move |this, _: &MouseDownEvent, _, cx| {
            this.interactions()
                .slots
                .entry(key.clone())
                .or_default()
                .press
                .set_target(1., themes::current(cx).motion.press, cx.background_executor().now());
            cx.notify();
        })
    }

    fn bind_press_up(
        cx: &mut Context<Self>,
        key: impl Into<String>,
    ) -> impl Fn(&MouseUpEvent, &mut Window, &mut App)+'static {
        let key = key.into();
        cx.listener(move |this, _: &MouseUpEvent, _, cx| {
            if let Some(slot) = this.interactions().slots.get_mut(&key) {
                slot.press
                    .set_target(0., themes::current(cx).motion.hover, cx.background_executor().now());
                cx.notify();
            }
        })
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct InteractionSample {
    pub hover_fast:   f32,
    pub hover_normal: f32,
    pub press:        f32,
}

impl InteractionSample {
    pub fn press_scale(self) -> f32 {
        1. - 0.025 * fade(self.press)
    }

    pub fn press_inset(self) -> f32 {
        1.1 * fade(self.press)
    }
}

#[derive(Default)]
struct Slot {
    fast:   ScalarTransition,
    normal: ScalarTransition,
    press:  ScalarTransition,
}

#[derive(Default)]
pub struct InteractionMotionBank {
    slots: HashMap<String, Slot>,
}

impl InteractionMotionBank {
    pub fn set_hover(&mut self, key: &str, hovered: bool, fast: Motion, normal: Motion, now: Instant) {
        let slot = if hovered {
            self.slots.entry(key.to_owned()).or_default()
        } else if let Some(slot) = self.slots.get_mut(key) {
            slot
        } else {
            return;
        };
        slot.fast.set_target(f32::from(hovered), fast, now);
        slot.normal.set_target(f32::from(hovered), normal, now);
    }

    pub fn release_all_press(&mut self, motion: Motion, now: Instant) -> bool {
        let mut changed = false;
        for slot in self.slots.values_mut().filter(|slot| slot.press.target > 0.) {
            slot.press.set_target(0., motion, now);
            changed = true;
        }
        changed
    }

    pub fn sample(&self, key: &str, now: Instant) -> InteractionSample {
        let Some(slot) = self.slots.get(key) else {
            return InteractionSample::default();
        };
        InteractionSample {
            hover_fast:   slot.fast.value(now),
            hover_normal: slot.normal.value(now),
            press:        slot.press.value(now),
        }
    }

    pub fn is_active(&self, now: Instant) -> bool {
        self.slots
            .values()
            .any(|slot| slot.fast.is_active(now) || slot.normal.is_active(now) || slot.press.is_active(now))
    }

    pub fn advance(&mut self, now: Instant) -> bool {
        let mut active = false;
        self.slots.retain(|_, slot| {
            let running = slot.fast.advance(now) | slot.normal.advance(now) | slot.press.advance(now);
            active |= running;
            running || slot.fast.target > 0. || slot.press.target > 0.
        });
        active
    }
}
