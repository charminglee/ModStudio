use std::collections::HashSet;
use std::rc::Rc;
use std::time::Instant;

use gpui::{App, Global, Subscription, Window, WindowId};

use super::{ResolvedTheme, ThemeError, ThemeId, ThemeRegistry};
use crate::adapter;

#[cfg(test)]
#[path = "../tests/theme/manager.rs"]
mod tests;

struct ThemeTransition {
    from: ResolvedTheme,
    to: ResolvedTheme,
    start: Instant,
    window: WindowId,
}

impl ThemeTransition {
    fn sample(&self, now: Instant) -> Option<ResolvedTheme> {
        let progress = self.to.motion.theme.progress(self.start, now);
        if progress >= 1.0 {
            return None;
        }
        let mut frame = self.from.clone();
        frame.colors = self.from.colors.blend(self.to.colors, progress);
        frame.elevation = self.from.elevation.blend(&self.to.elevation, progress);
        frame.components.primary_button = self
            .from
            .components
            .primary_button
            .blend(self.to.components.primary_button, progress);
        Some(frame)
    }
}

pub struct ThemeManager {
    registry: ThemeRegistry,
    epoch: Instant,
    visible: Rc<ResolvedTheme>,
    transition: Option<ThemeTransition>,
    pending: HashSet<WindowId>,
    _closed: Subscription,
}

impl Global for ThemeManager {}

impl ThemeManager {
    pub fn install(
        registry: ThemeRegistry,
        initial: ThemeId,
        cx: &mut App,
    ) -> Result<(), ThemeError> {
        let visible = registry.get(initial)?.clone();
        let closed = cx.on_window_closed(|cx, id| {
            let manager = cx.global_mut::<Self>();
            manager.pending.remove(&id);
            if manager.transition.as_ref().is_some_and(|t| t.window == id) {
                manager.finish();
                Self::sync(true, cx);
            }
        });
        cx.set_global(Self {
            registry,
            epoch: cx.background_executor().now(),
            visible: Rc::new(visible),
            transition: None,
            pending: HashSet::new(),
            _closed: closed,
        });
        Self::sync(true, cx);
        Ok(())
    }

    pub fn current(cx: &App) -> &ResolvedTheme {
        &cx.global::<Self>().visible
    }

    /// 与可变上下文交替使用时持有这一帧的只读主题，后续换色不会修改已取出的快照。
    pub fn snapshot(cx: &App) -> Rc<ResolvedTheme> {
        Rc::clone(&cx.global::<Self>().visible)
    }

    pub(crate) fn cycle_phase(now: Instant, period: std::time::Duration, cx: &App) -> f32 {
        let manager = cx.global::<Self>();
        let elapsed = now.saturating_duration_since(manager.epoch);
        (elapsed.as_secs_f64() / period.as_secs_f64()).fract() as f32
    }

    pub fn registry(cx: &App) -> &ThemeRegistry {
        &cx.global::<Self>().registry
    }

    pub fn target(cx: &App) -> ThemeId {
        let manager = cx.global::<Self>();
        manager
            .transition
            .as_ref()
            .map_or(manager.visible.id, |t| t.to.id)
    }

    pub fn switch_to(id: ThemeId, window: &Window, cx: &mut App) -> Result<(), ThemeError> {
        if Self::target(cx) == id {
            return Ok(());
        }
        let now = cx.background_executor().now();
        let manager = cx.global_mut::<Self>();
        let to = manager.registry.get(id)?.clone();
        if to.motion.theme.duration.is_zero() || to == *manager.visible {
            manager.transition = None;
            manager.visible = Rc::new(to);
            Self::sync(true, cx);
            return Ok(());
        }

        // 同一窗口改向沿用已排队的回调，起点取上一次实际绘制的快照。
        let owner = window.window_handle().window_id();
        manager.transition = Some(ThemeTransition {
            from: (*manager.visible).clone(),
            to,
            start: now,
            window: owner,
        });
        if manager.pending.insert(owner) {
            window.on_next_frame(Self::next_frame);
        }
        Ok(())
    }

    fn next_frame(window: &mut Window, cx: &mut App) {
        let now = cx.background_executor().now();
        let manager = cx.global_mut::<Self>();
        let owner = window.window_handle().window_id();
        let Some(t) = &manager.transition else {
            manager.pending.remove(&owner);
            return;
        };
        if t.window != owner {
            manager.pending.remove(&owner);
            return;
        }
        if window.visibility().is_visible()
            && let Some(frame) = t.sample(now)
        {
            manager.visible = Rc::new(frame);
            Self::sync(false, cx);
            window.on_next_frame(Self::next_frame);
        } else {
            manager.pending.remove(&owner);
            manager.finish();
            Self::sync(true, cx);
        }
    }

    fn finish(&mut self) {
        if let Some(t) = self.transition.take() {
            self.visible = Rc::new(t.to);
        }
    }

    fn sync(update_layout: bool, cx: &mut App) {
        let theme = Self::snapshot(cx);
        adapter::sync(&theme, update_layout, cx);
    }
}
