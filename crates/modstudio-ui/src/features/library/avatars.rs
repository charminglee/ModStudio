//! 角色分类头像加载与内存缓存（自动定位本地 assets 或旧仓库 img/bg 目录）。

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use super::LibraryPage;
use gpui::{Context, RenderImage, Task};
use image::{Frame, RgbaImage, imageops::FilterType};
use modstudio_core::logger::AppLogger;
use smallvec::smallvec;

#[derive(Default)]
pub(super) struct AvatarCache {
    entries: HashMap<String, Option<Arc<RenderImage>>>,
    pub(super) pending: Option<Task<()>>,
}

impl AvatarCache {
    pub(super) fn preload<'a>(
        &mut self,
        categories: impl Iterator<Item = &'a str>,
        cx: &mut Context<LibraryPage>,
    ) {
        if self.pending.is_some() {
            return;
        }
        let missing: Vec<_> = categories
            .filter(|name| !self.entries.contains_key(*name))
            .map(str::to_owned)
            .collect();
        if missing.is_empty() {
            return;
        }
        self.pending = Some(cx.spawn(async move |page, cx| {
            let dirs: Arc<[std::path::PathBuf]> = cx
                .background_executor()
                .spawn(async {
                    modstudio_core::paths::asset_dirs()
                        .flat_map(|dir| [dir.join("category-bg"), dir.join("img/bg")])
                        .filter(|dir| dir.is_dir())
                        .collect()
                })
                .await;
            let mut results = Vec::with_capacity(missing.len());
            for name in missing {
                let file = format!("{name}.png");
                let image = if !dirs.is_empty()
                    && Path::new(&file)
                        .file_name()
                        .is_some_and(|v| v == file.as_str())
                {
                    let dirs = dirs.clone();
                    cx.background_executor()
                        .spawn(async move {
                            dirs.iter()
                                .find_map(|dir| load_avatar_render_image(&dir.join(&file)))
                        })
                        .await
                } else {
                    None
                };
                results.push((name, image));
            }
            let _ = page.update(cx, |page, cx| {
                page.avatars.entries.extend(results);
                page.avatars.pending = None;
                cx.notify();
            });
        }));
    }

    pub(super) fn get(&self, category: &str) -> Option<Arc<RenderImage>> {
        self.entries.get(category)?.clone()
    }
}

fn load_avatar_render_image(path: &Path) -> Option<Arc<RenderImage>> {
    if !path.is_file() {
        return None;
    }
    let decoded = image::open(path)
        .map_err(|error| {
            AppLogger::global().warning(format!("无法读取分类头像「{}」：{error}", path.display()));
        })
        .ok()?
        .to_rgba8();
    let resized = image::imageops::resize(&decoded, 56, 56, FilterType::Triangle);
    let (w, h) = (resized.width(), resized.height());
    let mut bgra = resized.into_raw();
    for px_bytes in bgra.as_chunks_mut::<4>().0 {
        px_bytes.swap(0, 2);
    }
    let buf = RgbaImage::from_raw(w, h, bgra)?;
    Some(Arc::new(RenderImage::new(smallvec![Frame::new(buf)])))
}
