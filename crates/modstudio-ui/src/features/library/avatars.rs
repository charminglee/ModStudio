//! 按游戏加载并缓存角色分类头像。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use image::imageops::FilterType;
use image::{Frame, RgbaImage};
use modstudio_core::logger::AppLogger;
use nyui::gpui::{Context, RenderImage, Task};
use smallvec::smallvec;

use super::LibraryPage;
use crate::app::Session;

#[cfg(test)]
#[path = "../../tests/features/library/avatars.rs"]
mod tests;

fn avatar_dirs(game_id: &str, roots: impl Iterator<Item = PathBuf>) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let mut legacy = Vec::new();
    for root in roots {
        let categories = root.join("category-bg");
        dirs.push(categories.join(game_id));
        if game_id == "nte" {
            legacy.extend([categories, root.join("img/bg")]);
        }
    }
    dirs.extend(legacy);
    dirs
}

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
        let game_id = Session::config(cx).game.id.clone();
        self.pending = Some(cx.spawn(async move |page, cx| {
            let dirs: Arc<[PathBuf]> = cx
                .background_executor()
                .spawn(async move {
                    avatar_dirs(&game_id, modstudio_core::paths::asset_dirs())
                        .into_iter()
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
