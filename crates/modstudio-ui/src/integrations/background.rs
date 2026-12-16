//! 双槽背景按识别焦点等比铺满视口，换代时交叉淡化。

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use gpui::{IntoElement, ParentElement as _, RenderImage, Styled as _, div, img, px};
use image::{Frame, RgbaImage};
use modstudio_core::background_client::DecodedBackgroundFrame;
use modstudio_core::logger::AppLogger;
use modstudio_ui_kit::motion::Motion;
use smallvec::smallvec;
use smart_background_protocol::BackgroundRect;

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
        if self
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

    /// 按当前窗口逻辑尺寸渲染双槽背景层与调试线框（仅克隆 `Arc<RenderImage>`，避免克隆路径与字符串）。
    pub(crate) fn render(
        &self,
        viewport_w: f32,
        viewport_h: f32,
        now: Instant,
    ) -> impl IntoElement + use<> {
        let vw = viewport_w.max(1.0);
        let vh = viewport_h.max(1.0);
        let incoming_alpha = self.incoming_opacity(now);

        let mut container = div().absolute().inset_0().overflow_hidden();
        if let Some(slot) = &self.previous {
            container = container.child(render_slot(slot, vw, vh, 1.0));
        }
        if let Some(slot) = &self.current {
            container = container.child(render_slot(slot, vw, vh, incoming_alpha));
        }
        container
    }
}

/// 原图与调试线框使用同一裁切和等比缩放。
fn render_slot(slot: &BackgroundSlot, vw: f32, vh: f32, opacity: f32) -> impl IntoElement + use<> {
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

    let left = (vw * 0.5 - focus_x * draw_w).clamp(vw - draw_w, 0.0);
    let top = (vh * 0.5 - focus_y * draw_h).clamp(vh - draw_h, 0.0);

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
mod tests {
    use super::*;
    use modstudio_ui_kit::motion::Easing;
    use std::io::Cursor;
    use std::time::Duration;

    #[test]
    fn crops_reuse_pixels_and_fades_release_only_the_outgoing_image() {
        let mut layer = BackgroundLayerState::default();
        let frame = |generation, x, pixels| DecodedBackgroundFrame {
            path: PathBuf::from("背景.png"),
            generation,
            width: 2,
            height: 2,
            crop: BackgroundRect {
                x,
                y: 0,
                width: 1,
                height: 1,
            },
            bgra_pixels: pixels,
            debug_overlay_png: None,
            debug_status: String::new(),
        };
        let now = Instant::now();
        let at = |ms| now + Duration::from_millis(ms);
        let motion = Motion::new(900, Easing::EaseInOut);
        assert!(!layer.apply_frame(frame(1, 0, None), None, now, motion));
        assert!(layer.apply_frame(frame(1, 0, Some(vec![0; 16])), None, now, motion));
        let original = layer.current.as_ref().unwrap().image.clone();
        assert!(!layer.tick_fade(now));
        assert!(!layer.apply_frame(frame(1, 0, None), None, now, motion));
        assert!(layer.apply_frame(frame(1, 1, None), None, now, motion));
        assert!(Arc::ptr_eq(
            &original,
            &layer.current.as_ref().unwrap().image
        ));
        assert!(layer.apply_frame(frame(2, 0, Some(vec![1; 16])), None, now, motion));
        assert!(layer.apply_frame(frame(2, 1, None), None, at(200), motion));
        assert!(!layer.apply_frame(frame(1, 0, None), None, at(300), motion));
        assert_eq!(layer.incoming_opacity(at(450)), 0.5);
        assert!(layer.tick_fade(at(899)));
        assert!(Arc::ptr_eq(
            &layer.previous.as_ref().unwrap().image,
            &original
        ));
        assert!(!layer.tick_fade(at(900)));
        assert!(layer.previous.is_none());
        assert_eq!(layer.current.as_ref().unwrap().crop.x, 1);
        assert_eq!(layer.incoming_opacity(at(900)), 1.);
        layer.clear();
        assert!(layer.current_path().is_none());
        assert!(!layer.apply_frame(frame(2, 1, None), None, at(901), motion));
    }

    #[test]
    fn debug_overlay_keeps_alpha_and_swaps_red_and_blue() {
        let mut bytes = Cursor::new(Vec::new());
        let rgba = RgbaImage::from_pixel(2, 1, image::Rgba([215, 93, 22, 147]));
        rgba.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        let decoded = decode_debug_overlay(bytes.into_inner()).unwrap();
        assert_eq!(decoded.as_bytes(0).unwrap(), [22, 93, 215, 147].repeat(2));
        assert!(decode_debug_overlay(vec![1, 2]).is_none());
    }
}
