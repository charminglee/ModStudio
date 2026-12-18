//! 双槽背景按识别焦点等比铺满视口，换代时交叉淡化。

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{IntoElement, ParentElement as _, RenderImage, Styled as _, div, img, px};
use image::{Frame, RgbaImage};
use modstudio_core::background_client::DecodedBackgroundFrame;
use modstudio_core::logger::AppLogger;
use modstudio_ui_kit::motion::{Motion, ScalarTransition};
use smallvec::smallvec;
use smart_background_protocol::BackgroundRect;

const POINTER_EXIT_DELAY: Duration = Duration::from_millis(100);

struct BackgroundSlot {
    generation: u64,
    path: PathBuf,
    width: u32,
    height: u32,
    crop: BackgroundRect,
    image: Arc<RenderImage>,
    debug_overlay: Option<Arc<RenderImage>>,
}

#[derive(Default)]
pub(crate) struct BackgroundLayerState {
    previous: Option<BackgroundSlot>,
    current: Option<BackgroundSlot>,
    fade: Option<(Instant, Motion)>,
    pan: Option<[ScalarTransition; 2]>,
    pointer_left_at: Option<Instant>,
}

impl BackgroundLayerState {
    pub(crate) fn apply_frame(
        &mut self,
        frame: DecodedBackgroundFrame,
        debug_overlay: Option<Arc<RenderImage>>,
        now: Instant,
        motion: Motion,
    ) -> bool {
        let Some(pixels) = frame.bgra_pixels else {
            let Some(current) = &mut self.current else {
                return false;
            };
            if current.generation != frame.generation || current.path != frame.path {
                return false;
            }
            let changed = current.crop != frame.crop
                || current.debug_overlay.is_some()
                || debug_overlay.is_some();
            current.crop = frame.crop;
            current.debug_overlay = debug_overlay;
            return changed;
        };
        if frame.width == 0 || frame.height == 0 {
            return false;
        }
        let Some(buffer) = RgbaImage::from_raw(frame.width, frame.height, pixels) else {
            AppLogger::global().warning("背景像素与尺寸不匹配，保留上一帧。");
            return false;
        };
        let next = BackgroundSlot {
            generation: frame.generation,
            path: frame.path,
            width: frame.width,
            height: frame.height,
            crop: frame.crop,
            image: Arc::new(RenderImage::new(smallvec![Frame::new(buffer)])),
            debug_overlay,
        };
        if self.current.is_none() {
            self.fade = Some((now, Motion::new(3_000, motion.easing)));
        } else if self
            .current
            .as_ref()
            .is_some_and(|slot| slot.generation != next.generation || slot.path != next.path)
        {
            self.previous = self.current.take();
            self.fade = Some((now, motion));
        }
        self.current = Some(next);
        true
    }

    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }

    pub(crate) fn tick_fade(&mut self, now: Instant) -> bool {
        let Some((start, motion)) = self.fade else {
            return false;
        };
        if now.saturating_duration_since(start) < motion.duration {
            return true;
        }
        self.previous = None;
        self.fade = None;
        false
    }

    fn incoming_opacity(&self, now: Instant) -> f32 {
        self.fade
            .map_or(1., |(start, motion)| motion.progress(start, now))
    }
    pub(crate) fn current_path(&self) -> Option<&PathBuf> {
        self.current.as_ref().map(|slot| &slot.path)
    }

    pub(crate) fn track_pointer(
        &mut self,
        viewport: [f32; 2],
        pointer: Option<[f32; 2]>,
        motion: Motion,
        now: Instant,
    ) -> bool {
        let Some(current) = &self.current else {
            return false;
        };
        let [vw, vh] = viewport;
        let mut movable = [false; 2];
        for slot in std::iter::once(current).chain(&self.previous) {
            let width = slot.width as f32 * vh;
            let height = slot.height as f32 * vw;
            movable[0] |= width > height;
            movable[1] |= height > width;
        }

        let pan = self.pan.get_or_insert_with(|| [ScalarTransition::new(0.); 2]);
        // 贴边时短暂丢失悬停，继续原来的移动，避免先回中再折返。
        let pending_exit = if pointer.is_some() {
            self.pointer_left_at = None;
            false
        } else {
            now.saturating_duration_since(*self.pointer_left_at.get_or_insert(now)) < POINTER_EXIT_DELAY
        };
        let mut active = false;
        for (axis, transition) in pan.iter_mut().enumerate() {
            if !movable[axis] {
                transition.snap(0.);
                continue;
            }
            if pending_exit && transition.target() != 0. {
                active = true;
                continue;
            }
            let target = pointer.map_or(0., |pos| {
                let half = viewport[axis] * 0.5;
                ((pos[axis] - half) / (half - 1.).max(1.)).clamp(-1., 1.)
            });
            transition.set_target(target, motion, now);
            active |= transition.advance(now);
        }
        active
    }

    /// 按当前窗口逻辑尺寸渲染双槽背景层与调试线框（仅克隆 `Arc<RenderImage>`，避免克隆路径与字符串）。
    pub(crate) fn render(
        &self,
        viewport_w: f32,
        viewport_h: f32,
        now: Instant,
    ) -> impl IntoElement + use<> {
        let vw = viewport_w.max(1.0);
        let vh = viewport_h.max(1.0);
        let pan = self.pan.map_or([0.; 2], |axes| axes.map(|axis| axis.value(now)));
        let incoming_alpha = self.incoming_opacity(now);

        let mut container = div().absolute().inset_0().overflow_hidden();
        if let Some(slot) = &self.previous {
            container = container.child(render_slot(slot, vw, vh, pan, 1.0));
        }
        if let Some(slot) = &self.current {
            container = container.child(render_slot(slot, vw, vh, pan, incoming_alpha));
        }
        container
    }
}

/// 鼠标居中时保留智能构图，两侧分别使用各自剩余的裁切空间。
fn pan_offset(viewport: f32, drawn: f32, focus: f32, pan: f32) -> f32 {
    let limit = (viewport - drawn).min(0.);
    let origin = (viewport * 0.5 - focus * drawn).clamp(limit, 0.);
    let edge = if pan < 0. { 0. } else { limit };
    (origin + (edge - origin) * pan.abs()).clamp(limit, 0.)
}

/// 原图与调试线框使用同一裁切和等比缩放。
fn render_slot(slot: &BackgroundSlot, vw: f32, vh: f32, pan: [f32; 2], opacity: f32) -> impl IntoElement + use<> {
    let iw = slot.width.max(1) as f32;
    let ih = slot.height.max(1) as f32;
    let ratio = iw / ih;
    let draw_w = vw.max(ratio * vh);
    let draw_h = vh.max(vw / ratio);

    let (focus_x, focus_y) = if slot.crop.width > 0 && slot.crop.height > 0 {
        (
            ((slot.crop.x as f32 + slot.crop.width as f32 * 0.5) / iw).clamp(0.0, 1.0),
            ((slot.crop.y as f32 + slot.crop.height as f32 * 0.5) / ih).clamp(0.0, 1.0),
        )
    } else {
        (0.5, 0.5)
    };

    let left = pan_offset(vw, draw_w, focus_x, pan[0]);
    let top = pan_offset(vh, draw_h, focus_y, pan[1]);

    let mut wrapper = div()
        .absolute()
        .inset_0()
        .overflow_hidden()
        .opacity(opacity)
        .child(
            img(Arc::clone(&slot.image))
                .absolute()
                .left(px(left))
                .top(px(top))
                .w(px(draw_w))
                .h(px(draw_h)),
        );
    if let Some(overlay) = &slot.debug_overlay {
        wrapper = wrapper.child(
            img(Arc::clone(overlay))
                .absolute()
                .left(px(left))
                .top(px(top))
                .w(px(draw_w))
                .h(px(draw_h)),
        );
    }
    wrapper
}

pub(crate) fn decode_debug_overlay(bytes: Vec<u8>) -> Option<Arc<RenderImage>> {
    let decoded = match image::load_from_memory(&bytes) {
        Ok(image) => image.into_rgba8(),
        Err(error) => {
            AppLogger::global().warning(format!("背景调试图解码失败：{error}"));
            return None;
        }
    };
    let (w, h) = decoded.dimensions();
    let mut bgra = decoded.into_raw();
    for pixel in bgra.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let buf = RgbaImage::from_raw(w, h, bgra)?;
    Some(Arc::new(RenderImage::new(smallvec![Frame::new(buf)])))
}

#[cfg(test)]
#[path = "../tests/integrations/background.rs"]
mod tests;
