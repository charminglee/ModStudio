//! 策略 A 双槽背景渲染层：900ms 交叉淡化、按识别焦点等比铺满视口与系统减少动态效果检测。

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::{IntoElement, ParentElement as _, RenderImage, Styled as _, div, img, px};
use image::{Frame, RgbaImage};
use modstudio_core::background_client::DecodedBackgroundFrame;
use smallvec::smallvec;
use smart_background_protocol::BackgroundRect;

use crate::motion::MotionCurve;

/// 交叉淡化总时长（对齐原应用 900ms 节奏）。
pub const CROSSFADE_DURATION: Duration = Duration::from_millis(900);

/// 单个背景槽位。
#[derive(Clone)]
pub struct BackgroundSlot {
    pub generation: u64,
    pub path: PathBuf,
    pub width: u32,
    pub height: u32,
    pub crop: BackgroundRect,
    pub image: Arc<RenderImage>,
    pub debug_overlay: Option<Arc<RenderImage>>,
    pub debug_status: String,
}

/// 双槽交叉淡化背景状态机。
#[derive(Default)]
pub struct BackgroundLayerState {
    pub previous: Option<BackgroundSlot>,
    pub current: Option<BackgroundSlot>,
    fade_started: Option<Instant>,
}

impl BackgroundLayerState {
    /// 写入新一帧；换代时触发 900ms 交叉淡化，同代更新仅替换裁剪框或线框。
    pub fn apply_frame(
        &mut self,
        frame: DecodedBackgroundFrame,
        now: Instant,
        reduced_motion: bool,
    ) -> bool {
        let Some(slot) = decode_slot(frame) else {
            return false;
        };
        let generation_changed = self
            .current
            .as_ref()
            .is_some_and(|cur| cur.generation != slot.generation);

        if generation_changed {
            self.previous = self.current.take();
            if reduced_motion {
                self.previous = None;
                self.fade_started = None;
            } else {
                self.fade_started = Some(now);
            }
        }
        self.current = Some(slot);
        generation_changed && self.fade_started.is_some()
    }

    pub fn clear(&mut self) {
        self.previous = None;
        self.current = None;
        self.fade_started = None;
    }

    /// 推进淡化进度；返回是否仍在过渡动画中。
    pub fn tick_fade(&mut self, now: Instant, reduced_motion: bool) -> bool {
        let Some(started) = self.fade_started else {
            return false;
        };
        if reduced_motion || now.saturating_duration_since(started) >= CROSSFADE_DURATION {
            self.previous = None;
            self.fade_started = None;
            false
        } else {
            true
        }
    }

    /// 计算当前入场槽位的不透明度（对齐原版 `0.9s ease-in-out`，范围 0.0～1.0）。
    pub fn incoming_opacity(&self, now: Instant, reduced_motion: bool) -> f32 {
        let Some(started) = self.fade_started else {
            return 1.0;
        };
        if reduced_motion {
            return 1.0;
        }
        let t = (now.saturating_duration_since(started).as_secs_f32()
            / CROSSFADE_DURATION.as_secs_f32())
        .clamp(0.0, 1.0);
        MotionCurve::EaseInOut.sample(t)
    }

    pub fn current_path(&self) -> Option<&PathBuf> {
        self.current.as_ref().map(|slot| &slot.path)
    }

    /// 按当前窗口逻辑尺寸渲染双槽背景层与调试线框（仅克隆 `Arc<RenderImage>`，避免克隆路径与字符串）。
    pub fn render(
        &self,
        viewport_w: f32,
        viewport_h: f32,
        now: Instant,
        reduced_motion: bool,
    ) -> impl IntoElement + use<> {
        let vw = viewport_w.max(1.0);
        let vh = viewport_h.max(1.0);
        let incoming_alpha = self.incoming_opacity(now, reduced_motion);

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

/// 与原版 `BackgroundLayer` 完全等价的等比铺满＋焦点对齐几何计算。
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

fn decode_slot(frame: DecodedBackgroundFrame) -> Option<BackgroundSlot> {
    let buffer = RgbaImage::from_raw(frame.width, frame.height, frame.bgra_pixels)?;
    let image = Arc::new(RenderImage::new(smallvec![Frame::new(buffer)]));
    let debug_overlay = frame.debug_overlay_png.and_then(|png_bytes| {
        let decoded = image::load_from_memory(&png_bytes).ok()?.to_rgba8();
        let (w, h) = (decoded.width(), decoded.height());
        let mut bgra = decoded.into_raw();
        for px_bytes in bgra.as_chunks_mut::<4>().0 {
            px_bytes.swap(0, 2);
        }
        let buf = RgbaImage::from_raw(w, h, bgra)?;
        Some(Arc::new(RenderImage::new(smallvec![Frame::new(buf)])))
    });

    Some(BackgroundSlot {
        generation: frame.generation,
        path: frame.path,
        width: frame.width,
        height: frame.height,
        crop: frame.crop,
        image,
        debug_overlay,
        debug_status: frame.debug_status,
    })
}

/// 查询 Windows 系统「减少动态效果」设置（SPI_GETCLIENTAREAANIMATION 为 false 时关闭过渡动画）。
pub fn prefers_reduced_motion() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
    };

    let mut animations_enabled: i32 = 1;
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&mut animations_enabled as *mut i32).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    ok.is_ok() && animations_enabled == 0
}
