use crate::motion::ScalarTransition;
use crate::theme::ThemeManager;
use gpui::{
    App, Bounds, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce,
    Role, SharedString, StatefulInteractiveElement as _, Styled as _, Window, canvas, div, fill,
    point, px, size,
};

#[cfg(test)]
#[path = "tests/progress.rs"]
mod tests;

/// 有确定的完成比例时传入 `value`，否则仅在可见区域播放扫光。
#[derive(IntoElement)]
pub struct ProgressBar {
    id: ElementId,
    label: SharedString,
    ratio: Option<f32>,
    on_accent: bool,
}

impl ProgressBar {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            ratio: None,
            on_accent: false,
        }
    }

    pub fn value(mut self, ratio: f32) -> Self {
        self.ratio = Some(if ratio.is_finite() {
            ratio.clamp(0., 1.)
        } else {
            0.
        });
        self
    }

    pub fn on_accent(mut self) -> Self {
        self.on_accent = true;
        self
    }
}

impl RenderOnce for ProgressBar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = ThemeManager::current(cx);
        let d = theme.dimensions;
        let c = theme.colors;
        let motion = theme.motion.progress;
        let (height, radius, track, bar) = if self.on_accent {
            (
                d.progress_compact,
                px(0.),
                c.on_accent.opacity(0.26),
                c.on_accent,
            )
        } else {
            (d.progress_height, d.progress_height * 0.5, c.rule, c.accent)
        };
        let label = self.ratio.map_or_else(
            || self.label.clone(),
            |ratio| format!("{}，{:.0}％", self.label, ratio * 100.).into(),
        );
        let state = window.use_keyed_state(self.id.clone(), cx, |_, _| None::<ScalarTransition>);
        let segment = state.update(cx, |state, cx| {
            let Some(target) = self.ratio else {
                *state = None;
                return None;
            };
            let now = cx.background_executor().now();
            let value = state.get_or_insert_with(|| ScalarTransition::new(target));
            value.set_target(target, motion, now);
            Some((value.value(now), value.advance(now)))
        });

        div()
            .debug_selector(|| self.id.to_string())
            .id(self.id)
            .role(Role::ProgressIndicator)
            .aria_label(label)
            .w_full()
            .h(height)
            .flex_shrink_0()
            .rounded(radius)
            .bg(track)
            .overflow_hidden()
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, cx| {
                        if !window.visibility().is_visible()
                            || !bounds.intersects(&window.content_mask().bounds)
                            || bounds.size.width <= px(0.)
                            || bounds.size.height <= px(0.)
                        {
                            return;
                        }
                        let (left, right, running) = if let Some((value, running)) = segment {
                            (0., value.clamp(0., 1.), running)
                        } else {
                            let sweep = ThemeManager::current(cx).motion.sweep;
                            let phase = ThemeManager::cycle_phase(
                                cx.background_executor().now(),
                                sweep.duration,
                                cx,
                            );
                            let end = 1.28 * sweep.easing.sample(phase);
                            ((end - 0.28).max(0.), end.min(1.), true)
                        };
                        if running {
                            window.request_animation_frame();
                        }
                        if right > left {
                            let origin =
                                point(bounds.left() + bounds.size.width * left, bounds.top());
                            let extent =
                                size(bounds.size.width * (right - left), bounds.size.height);
                            window.paint_quad(
                                fill(Bounds::new(origin, extent), bar)
                                    .corner_radii(radius.min(extent.width * 0.5)),
                            );
                        }
                    },
                )
                .size_full(),
            )
    }
}
