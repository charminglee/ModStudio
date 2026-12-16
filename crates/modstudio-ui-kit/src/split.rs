use crate::theme::ThemeManager;
use gpui::component::resizable::{ResizableState, h_resizable, resizable_panel, v_resizable};
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Axis, InteractiveElement as _, IntoElement, ParentElement as _, Pixels,
    RenderOnce, SharedString, Styled as _, Window, div, px,
};
use std::cell::Cell;

#[cfg(test)]
mod tests;

type OnResize = Box<dyn Fn(&Pixels, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct SplitPane {
    id: SharedString,
    axis: Axis,
    first: AnyElement,
    second: AnyElement,
    preferred: Option<Pixels>,
    minimums: [Pixels; 2],
    on_resize: Option<OnResize>,
}

impl SplitPane {
    pub fn horizontal(
        id: impl Into<SharedString>,
        first: impl IntoElement,
        second: impl IntoElement,
    ) -> Self {
        Self {
            id: id.into(),
            axis: Axis::Horizontal,
            first: first.into_any_element(),
            second: second.into_any_element(),
            preferred: None,
            minimums: [px(48.0); 2],
            on_resize: None,
        }
    }

    pub fn vertical(
        id: impl Into<SharedString>,
        first: impl IntoElement,
        second: impl IntoElement,
    ) -> Self {
        Self {
            axis: Axis::Vertical,
            ..Self::horizontal(id, first, second)
        }
    }

    pub fn first_size(mut self, size: Pixels) -> Self {
        self.preferred = Some(size);
        self
    }

    pub fn minimums(mut self, first: Pixels, second: Pixels) -> Self {
        self.minimums = [first, second];
        self
    }

    pub fn on_resize(
        mut self,
        callback: impl Fn(&Pixels, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_resize = Some(Box::new(callback));
        self
    }
}

impl RenderOnce for SplitPane {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state(self.id.clone(), cx, |_, _| ResizableState::default());
        let applied = window.use_keyed_state((self.id.clone(), 0usize), cx, |_, _| Cell::new(None));
        let measured = state.read(cx).container_size();
        let horizontal = self.axis == Axis::Horizontal;
        let span = if measured > px(0.0) {
            measured
        } else if horizontal {
            window.viewport_size().width
        } else {
            window.viewport_size().height
        };
        let gap = ThemeManager::current(cx).dimensions.gap.min(span * 0.25);
        let available = span - gap * 2.0;
        let [a, b] = self.minimums.map(|v| {
            if f32::from(v).is_finite() {
                v.max(px(0.0))
            } else {
                px(0.0)
            }
        });
        // 容器连两个最小尺寸都放不下时等比例收缩，不覆盖用户偏好。
        let shrink = (f32::from(available) / f32::from(a + b).max(1.0)).min(1.0);
        let first_min = a * shrink + gap;
        let second_min = b * shrink + gap;
        let first_max = (span - second_min).max(first_min);
        let preferred = self
            .preferred
            .filter(|n| f32::from(*n).is_finite() && *n > px(0.0));
        let first_size = (preferred.unwrap_or(available * 0.5) + gap).clamp(first_min, first_max);
        if !state.read(cx).is_resizing()
            && applied.read(cx).replace(Some(first_size)) != Some(first_size)
            && !state.read(cx).sizes().is_empty()
        {
            state.update(cx, |state, _| state.clear());
        }
        let pane = |first: bool, content: AnyElement| {
            div()
                .size_full()
                .min_w_0()
                .min_h_0()
                .overflow_hidden()
                .flex()
                .when(horizontal && first, |el| el.pr(gap))
                .when(horizontal && !first, |el| el.pl(gap))
                .when(!horizontal && first, |el| el.pb(gap))
                .when(!horizontal && !first, |el| el.pt(gap))
                .child(content)
        };
        let group = if horizontal {
            h_resizable("panels")
        } else {
            v_resizable("panels")
        }
        .with_state(&state)
        .child(
            resizable_panel()
                .size(first_size)
                .fixed()
                .size_range(first_min..first_max)
                .child(pane(true, self.first)),
        )
        .child(
            resizable_panel()
                .size_range(second_min..Pixels::MAX)
                .child(pane(false, self.second)),
        )
        .on_resize(move |state, window, cx| {
            if let Some(callback) = self.on_resize.as_ref()
                && let Some(&size) = state.read(cx).sizes().first()
            {
                let next = (size - gap).max(px(0.0));
                applied.read(cx).set(None);
                callback(&next, window, cx);
            }
        });
        div()
            .debug_selector(|| self.id.to_string())
            .id(self.id)
            .size_full()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .child(group)
    }
}
