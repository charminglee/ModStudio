use super::*;
use crate::theme::{NTE, ThemeRegistry};
use gpui::{Context, Render, TestAppContext};
use std::time::Duration;

struct Preview {
    ratio: Option<f32>,
    offset: f32,
}

impl Render for Preview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let bar = ProgressBar::new("progress", "加载");
        let bar = if let Some(value) = self.ratio {
            bar.value(value)
        } else {
            bar.on_accent()
        };
        div()
            .size(px(100.))
            .overflow_hidden()
            .child(div().relative().top(px(self.offset)).w_full().child(bar))
    }
}

#[gpui::test]
fn sweep_and_interpolation_stop_when_clipped_or_finished(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui::init(cx);
        ThemeManager::install(ThemeRegistry::builtins(), NTE, cx).unwrap();
    });
    let (view, cx) = cx.add_window_view(|_, _| Preview {
        ratio: Some(0.),
        offset: 0.,
    });
    cx.update(|w, _| w.activate_window());
    cx.run_until_parked();
    let clock = cx.update(|_, cx| cx.background_executor().clone());
    let mut frames = |ratio, offset| {
        cx.update(|w, cx| {
            w.simulate_next_frame(cx);
            view.update(cx, |item, cx| {
                *item = Preview { ratio, offset };
                cx.notify();
            });
        });
        cx.run_until_parked();
        cx.update(|w, cx| w.simulate_next_frame(cx))
    };
    assert_eq!(frames(Some(-1.), 0.), 0);
    assert!(frames(Some(0.5), 0.) > 0);
    clock.advance_clock(Duration::from_millis(140));
    assert_eq!(frames(Some(0.5), 0.), 0);
    assert_eq!(frames(Some(1.), 120.), 0);
    assert_eq!(frames(None, 120.), 0);
    assert!(frames(None, 0.) > 0);
    assert_eq!(frames(Some(1.), 0.), 0);
    assert_eq!(frames(Some(2.), 0.), 0);
}
