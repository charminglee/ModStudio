//! 角色分类头像加载与内存缓存（自动定位本地 assets 或旧仓库 img/bg 目录）。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::RenderImage;
use image::{Frame, RgbaImage, imageops::FilterType};
use smallvec::smallvec;

/// 角色头像内存缓存。
#[derive(Default)]
pub struct AvatarCache {
    base_dir: Option<PathBuf>,
    entries: HashMap<String, Option<Arc<RenderImage>>>,
}

impl AvatarCache {
    pub fn new() -> Self {
        Self {
            base_dir: locate_category_bg_dir(),
            entries: HashMap::new(),
        }
    }

    pub fn get_or_load(&mut self, category: &str) -> Option<Arc<RenderImage>> {
        if let Some(cached) = self.entries.get(category) {
            return cached.clone();
        }
        let loaded = self
            .base_dir
            .as_ref()
            .and_then(|dir| load_avatar_render_image(&dir.join(format!("{category}.png"))));
        self.entries.insert(category.to_string(), loaded.clone());
        loaded
    }
}

fn locate_category_bg_dir() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(exe_dir) = exe.parent()
    {
        candidates.push(exe_dir.join("assets").join("category-bg"));
        candidates.push(exe_dir.join("resources").join("category-bg"));
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("assets").join("category-bg"));
        candidates.push(cwd.join("..").join("ModManager").join("img").join("bg"));
    }
    candidates.push(PathBuf::from(r"E:\Projects\ModManager\img\bg"));

    candidates.into_iter().find(|path| path.is_dir())
}

fn load_avatar_render_image(path: &Path) -> Option<Arc<RenderImage>> {
    if !path.is_file() {
        return None;
    }
    let decoded = image::open(path).ok()?.to_rgba8();
    let resized = image::imageops::resize(&decoded, 56, 56, FilterType::Triangle);
    let (w, h) = (resized.width(), resized.height());
    let mut bgra = resized.into_raw();
    for px_bytes in bgra.as_chunks_mut::<4>().0 {
        px_bytes.swap(0, 2);
    }
    let buf = RgbaImage::from_raw(w, h, bgra)?;
    Some(Arc::new(RenderImage::new(smallvec![Frame::new(buf)])))
}
