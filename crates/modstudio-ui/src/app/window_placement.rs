use std::time::Duration;

use modstudio_core::window_state::{
    DEFAULT_WINDOW_HEIGHT,
    DEFAULT_WINDOW_WIDTH,
    MIN_WINDOW_HEIGHT,
    MIN_WINDOW_WIDTH,
    SavedWindowState,
    WindowPosition,
    save_window_state,
};
use nyui::gpui::{App, Context, Pixels, Size, Window, px, size};
use nyui::windows_shell::placement::{RestoredWindow, SavedPlacement, capture, plan_restore};
use uuid::Uuid;

use super::ModStudioApp;

pub(crate) fn restore(state: SavedWindowState, cx: &App) -> RestoredWindow {
    let saved = SavedPlacement {
        display_uuid: state.position.map(|pos| Uuid::from_bytes(pos.display).to_string()),
        x:            state.position.map_or(0., |pos| pos.x),
        y:            state.position.map_or(0., |pos| pos.y),
        width:        state.width,
        height:       state.height,
        maximized:    state.maximized,
    };
    plan_restore(
        Some(&saved),
        size(px(DEFAULT_WINDOW_WIDTH), px(DEFAULT_WINDOW_HEIGHT)),
        size(px(MIN_WINDOW_WIDTH), px(MIN_WINDOW_HEIGHT)),
        cx,
    )
    .with_client_size()
}

fn update_state(state: &mut SavedWindowState, saved: SavedPlacement, client: Size<Pixels>) {
    state.position = saved
        .display_uuid
        .as_deref()
        .and_then(|id| Uuid::parse_str(id).ok())
        .map(|id| WindowPosition {
            display: id.into_bytes(),
            x:       saved.x,
            y:       saved.y,
        });
    state.maximized = saved.maximized;
    if !saved.maximized {
        state.width = client.width.as_f32();
        state.height = client.height.as_f32();
    }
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
        if let Some(saved) = capture(window, cx) {
            update_state(&mut self.last_window_state, saved, window.bounds().size);
        }
        save_window_state(self.last_window_state);
    }
}

#[cfg(test)]
#[path = "../tests/app/window_placement.rs"]
mod tests;
