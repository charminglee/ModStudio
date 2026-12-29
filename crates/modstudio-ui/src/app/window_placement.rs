use std::time::Duration;

use modstudio_core::window_state::{
    MIN_WINDOW_HEIGHT, MIN_WINDOW_WIDTH, SavedWindowState, WindowPosition, save_window_state,
};
use nyui::gpui::{App, Bounds, Context, DisplayId, Pixels, Size, Window, WindowBounds, point, px, size};

use super::ModStudioApp;

pub(crate) fn restore(state: SavedWindowState, cx: &App) -> (Option<DisplayId>, WindowBounds) {
    let target = state.position.and_then(|position| {
        cx.displays()
            .into_iter()
            .find(|display| display.uuid().is_ok_and(|id| id.into_bytes() == position.display))
    });
    let display = target.or_else(|| cx.primary_display());
    let bounds = match &display {
        Some(display) => {
            // Windows 的普通窗口位置使用工作区坐标，任务栏偏移由系统应用。
            let area = Bounds::new(display.bounds().origin, display.visible_bounds().size);
            fit_window(state, display.uuid().ok().map(|id| id.into_bytes()), area)
        },
        None => Bounds::centered(None, size(px(state.width), px(state.height)), cx),
    };
    let bounds = if state.maximized {
        WindowBounds::Maximized(bounds)
    } else {
        WindowBounds::Windowed(bounds)
    };
    (display.map(|display| display.id()), bounds)
}

fn fit_window(state: SavedWindowState, display: Option<[u8; 16]>, area: Bounds<Pixels>) -> Bounds<Pixels> {
    let width = state.width.min(f32::from(area.size.width).max(MIN_WINDOW_WIDTH));
    let height = state.height.min(f32::from(area.size.height).max(MIN_WINDOW_HEIGHT));
    let dx = (f32::from(area.size.width) - width).max(0.0);
    let dy = (f32::from(area.size.height) - height).max(0.0);
    let (x, y) = match state.position {
        Some(pos) if Some(pos.display) == display && pos.x.is_finite() && pos.y.is_finite() => {
            (pos.x.clamp(0.0, dx), pos.y.clamp(0.0, dy))
        },
        _ => (dx / 2.0, dy / 2.0),
    };
    Bounds::new(area.origin + point(px(x), px(y)), size(px(width), px(height)))
}

pub(crate) fn apply_size(window: &mut Window, bounds: WindowBounds) {
    let target = bounds.get_bounds().size;
    let actual = window.bounds().size;
    let scale = window.scale_factor();
    if actual.to_device_pixels(scale) != target.to_device_pixels(scale) {
        // 跨屏创建时，Windows 可能再次缩放窗口。GPUI 的 resize 和还原尺寸共用创建时的边框偏移。
        let reported = window.window_bounds().get_bounds().size;
        window.resize(resize_request(target, actual, reported));
    }
    if matches!(bounds, WindowBounds::Maximized(_)) {
        // 等普通窗口的异步调整生效，再让 Windows 记录最大化前的还原尺寸。
        window.on_next_frame(|window, _| window.zoom_window());
    }
}

fn resize_request(target: Size<Pixels>, actual: Size<Pixels>, reported: Size<Pixels>) -> Size<Pixels> {
    size(
        target.width + (reported.width - actual.width),
        target.height + (reported.height - actual.height),
    )
}

impl ModStudioApp {
    pub(super) fn sync_window_metrics(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.resize_debounce_task = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(120)).await;
            let _ = this.update_in(cx, |view, window, cx| {
                if !window.is_visible() {
                    return;
                }
                let vp = window.viewport_size();
                let w = f32::from(vp.width).round().max(1.0) as u32;
                let h = f32::from(vp.height).round().max(1.0) as u32;
                if (w, h) != view.last_viewport {
                    view.last_viewport = (w, h);
                    if let Some(handle) = &view.bg_handle {
                        handle.update_viewport(w, h);
                    }
                }
                view.persist_window_state(window, cx);
            });
        }));
    }

    pub(super) fn persist_window_state(&mut self, window: &Window, cx: &App) {
        if window.is_visible()
            && let Some(display) = window.display(cx)
        {
            let (bounds, maximized) = match window.window_bounds() {
                WindowBounds::Windowed(bounds) => (bounds, false),
                WindowBounds::Maximized(bounds) => (bounds, true),
                WindowBounds::Fullscreen(_) => return,
            };
            if !maximized {
                let client = window.bounds().size;
                self.last_window_state.width = f32::from(client.width);
                self.last_window_state.height = f32::from(client.height);
            }
            let offset = bounds.origin - display.bounds().origin;
            self.last_window_state.position = display.uuid().ok().map(|id| WindowPosition {
                display: id.into_bytes(),
                x: f32::from(offset.x),
                y: f32::from(offset.y),
            });
            self.last_window_state.maximized = maximized;
        }
        save_window_state(self.last_window_state);
    }
}

#[cfg(test)]
#[path = "../tests/app/window_placement.rs"]
mod tests;
