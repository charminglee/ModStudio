//! 内嵌应用矢量图标源与品牌位图资源（组合 `gpui_kit::assets::AllAssets` 全套 Lucide 图标与原版窗口控制 SVG）。

use std::borrow::Cow;
use std::sync::Arc;

use gpui_kit::{
    AssetSource, Hsla, IntoElement, RenderImage, Result, SharedString, Styled as _, px, svg,
};
use image::{Frame, RgbaImage};
use smallvec::smallvec;

const GAMEBANANA_ICON_PNG: &[u8] = include_bytes!("../../../assets/ui/gamebanana.png");
const AYAKAMODS_ICON_PNG: &[u8] = include_bytes!("../../../assets/ui/ayakamods.png");
const GAMEBANANA_WORDMARK_PNG: &[u8] = include_bytes!("../../../assets/ui/gamebanana-wordmark.png");

const SVG_LIKED: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor">
    <path d="M12 21.5C10 20 1 13.7 1 8.5A6 6 0 0 1 12 5.2A6 6 0 0 1 23 8.5C23 13.7 14 20 12 21.5Z"/>
</svg>"#;

const SVG_DICES_OFF: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
    <path d="M10 10H4a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h8a2 2 0 0 0 2-2v-6"/>
    <path d="m17.92 14 3.5-3.5a2.24 2.24 0 0 0 0-3l-5-4.92a2.24 2.24 0 0 0-3 0L10 6"/>
    <path d="M6 18h.01M10 14h.01M15 6h.01M18 9h.01M2 2l20 20"/>
</svg>"#;

/// 精确复刻原版 `window-controls.tsx` 的 16×16 矢量线框图标。
const SVG_WIN_EYE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round"><path d="M1.5 8s2.3-4 6.5-4 6.5 4 6.5 4-2.3 4-6.5 4-6.5-4-6.5-4Z"/><circle cx="8" cy="8" r="2"/></svg>"#;
const SVG_WIN_EYE_OFF: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round"><path d="m2.5 2.5 11 11M6.8 6.8a1.7 1.7 0 0 0 2.4 2.4"/><path d="M4.3 4.5A7.7 7.7 0 0 1 8 3.5c4 0 6.5 4.5 6.5 4.5a12 12 0 0 1-2 2.4"/><path d="M2 6a12 12 0 0 0-.5 2s2.5 4.5 6.5 4.5c.6 0 1.2-.1 1.8-.3"/></svg>"#;
const SVG_WIN_IMAGE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round"><path d="M2 2.5h12v11H2z"/><circle cx="5.5" cy="6" r="1.2"/><path d="m2.5 11 3.2-3 2.1 2 2.3-2.2 3.4 3.2"/></svg>"#;
const SVG_WIN_FULLSCREEN: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round"><path d="M6 2H2v4m8-4h4v4m0 4v4h-4m-4 0H2v-4"/></svg>"#;
const SVG_WIN_MINIMIZE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 8.5h10"/></svg>"#;
const SVG_WIN_MAXIMIZE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 3h10v10H3z"/></svg>"#;
const SVG_WIN_RESTORE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round"><path d="M5.5 5.5v-3h8v8h-3"/><path d="M2.5 5.5h8v8h-8z"/></svg>"#;
const SVG_WIN_CLOSE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round"><path d="m3.5 3.5 9 9m0-9-9 9"/></svg>"#;

/// 原版 `app-header.tsx` 1:1 城市天际线剪影（两份 720×100 无缝拼接为 1440×100，用于 GPUI Scene 级零重绘卷动）。
const SVG_LAUNCH_CITY: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 2160 100" fill="none"><g id="skyline"><g fill="currentColor"><path d="M0 95h720v5H0zM6 78h24v17H6zM36 64h23v31H36zM64 82h18v13H64zM88 46h27v49H88zM95 28h13v20H95zM99 12h5v20h-5zM123 73h24v22h-24zM154 57h24v38h-24zM161 39h10v19h-10zM183 80h16v15h-16zM206 28h8v67h-8zM203 44h14v4h-14zM207 14h6v18h-6zM209 2h2v14h-2zM227 62h29v33h-29zM264 74h18v21h-18z"/><path d="M288 75h70v4h-70zM300 35h4v60h-4zM340 35h4v60h-4z"/><path d="M365 81h25v14h-25zM397 60h22v35h-22zM403 46h10v14h-10zM427 72h18v23h-18zM453 35h30v60h-30zM459 26h18v9h-18zM467 12h3v14h-3zM491 77h23v18h-23zM522 55h26v40h-26zM529 43h12v12h-12zM556 69h20v26h-20zM584 47h29v48h-29zM590 37h17v10h-17zM620 78h20v17h-20zM650 57h24v38h-24zM657 41h10v16h-10zM683 73h25v22h-25z"/></g><path d="M288 75Q296 66 302 37Q322 83 342 37Q348 66 358 75M294 65v10M310 52v23M318 59v16M326 59v16M334 52v23M352 67v8" stroke="currentColor" stroke-width="2"/></g><use xlink:href="#skyline" x="720"/><use xlink:href="#skyline" x="1440"/></svg>"##;

/// 合并原版标题栏自定义 SVG 与 `gpui_kit::assets::AllAssets` 全量 Lucide 图标集。
#[derive(Clone, Copy, Debug, Default)]
pub struct ModStudioAssets;

impl AssetSource for ModStudioAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        let custom: Option<&'static [u8]> = match path {
            "custom/liked.svg" => Some(SVG_LIKED),
            "custom/dices-off.svg" => Some(SVG_DICES_OFF),
            "custom/win-eye.svg" => Some(SVG_WIN_EYE),
            "custom/win-eye-off.svg" => Some(SVG_WIN_EYE_OFF),
            "custom/win-image.svg" => Some(SVG_WIN_IMAGE),
            "custom/win-fullscreen.svg" => Some(SVG_WIN_FULLSCREEN),
            "custom/win-minimize.svg" => Some(SVG_WIN_MINIMIZE),
            "custom/win-maximize.svg" => Some(SVG_WIN_MAXIMIZE),
            "custom/win-restore.svg" => Some(SVG_WIN_RESTORE),
            "custom/win-close.svg" => Some(SVG_WIN_CLOSE),
            "custom/launch-city.svg" => Some(SVG_LAUNCH_CITY),
            _ => None,
        };
        if let Some(bytes) = custom {
            return Ok(Some(Cow::Borrowed(bytes)));
        }
        gpui_kit::assets::AllAssets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        gpui_kit::assets::AllAssets.list(path)
    }
}

/// 预解码并常驻内存的原版社区品牌图标与字标。
#[derive(Clone)]
pub struct BrandImages {
    pub gamebanana_icon: Option<Arc<RenderImage>>,
    pub ayakamods_icon: Option<Arc<RenderImage>>,
    pub gamebanana_wordmark: Option<Arc<RenderImage>>,
}

impl BrandImages {
    pub fn load() -> Self {
        Self {
            gamebanana_icon: decode_render_image(GAMEBANANA_ICON_PNG),
            ayakamods_icon: decode_render_image(AYAKAMODS_ICON_PNG),
            gamebanana_wordmark: decode_render_image(GAMEBANANA_WORDMARK_PNG),
        }
    }
}

pub(crate) fn game_logo(game: &modstudio_core::config::GameRules) -> Option<Arc<RenderImage>> {
    let decode_logo = |bytes: &[u8]| decode_game_png(bytes, 208, 96);
    let path = game.data_dir().join("logo.png");
    if !cfg!(test) && path.is_file() {
        if let Some(image) = std::fs::read(&path).ok().as_deref().and_then(decode_logo) {
            return Some(image);
        }
        modstudio_core::logger::AppLogger::global()
            .warning(format!("游戏标志读取失败：{}", path.display()));
    }
    game.builtin_logo().and_then(decode_logo)
}

pub(crate) fn decode_game_png(bytes: &[u8], max_width: u32, max_height: u32) -> Option<Arc<RenderImage>> {
    let image = image::load_from_memory_with_format(bytes, image::ImageFormat::Png).ok()?;
    let width = image.width().min(max_width);
    let height = image.height().min(max_height);
    render_image(image.thumbnail(width, height).to_rgba8())
}

pub(crate) fn decode_render_image(bytes: &[u8]) -> Option<Arc<RenderImage>> {
    render_image(image::load_from_memory(bytes).ok()?.to_rgba8())
}

fn render_image(decoded: RgbaImage) -> Option<Arc<RenderImage>> {
    let (w, h) = (decoded.width(), decoded.height());
    let mut bgra = decoded.into_raw();
    for px_bytes in bgra.as_chunks_mut::<4>().0 {
        px_bytes.swap(0, 2);
    }
    let buf = RgbaImage::from_raw(w, h, bgra)?;
    Some(Arc::new(RenderImage::new(smallvec![Frame::new(buf)])))
}

/// 渲染指定路径、尺寸与颜色的 SVG 矢量图标。
pub fn svg_icon(path: &'static str, size_px: f32, color: Hsla) -> impl IntoElement + use<> {
    svg()
        .path(path)
        .w(px(size_px))
        .h(px(size_px))
        .flex_shrink_0()
        .text_color(color)
}

/// 渲染带变换（旋转／缩放）的 SVG 矢量图标。
pub fn svg_icon_transformed(
    path: &'static str,
    size_px: f32,
    color: Hsla,
    transformation: gpui_kit::Transformation,
) -> impl IntoElement + use<> {
    svg()
        .path(path)
        .w(px(size_px))
        .h(px(size_px))
        .flex_shrink_0()
        .text_color(color)
        .with_transformation(transformation)
}

/// GPUI 在场景中旋转加载图标，无需每帧重新布局。
pub fn spinning_loader_icon(size_px: f32, color: Hsla, cx: &gpui::App) -> impl IntoElement + use<> {
    let spin = modstudio_ui_kit::theme::ThemeManager::current(cx)
        .motion
        .spin;
    svg()
        .path("icons/loader-circle.svg")
        .size(px(size_px))
        .flex_shrink_0()
        .text_color(color)
        .with_timed_transformation(gpui::TimedTransformation::rotation(
            spin,
            gpui::Transformation::default(),
        ))
}
