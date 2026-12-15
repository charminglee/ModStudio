//! 双社区统一视图：GameBanana 原生分页浏览／富文本详情／有道翻译 ＋ AyakaMods WebView2 ＋ 统一下载队列抽屉。

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use gpui_kit::component::Sizable as _;
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    RenderImage, StatefulInteractiveElement as _, Styled as _, Window, div, img, px, rgb,
};
use image::{Frame, RgbaImage};
use modstudio_community::gamebanana::{
    download_file_streaming, get_mod, get_mod_comments, get_mod_updates, list_mods,
};
use modstudio_community::image_cache::fetch_cached_image;
use modstudio_community::rich_html::{RichBlock, parse_safe_html};
use modstudio_community::translation_cache::translate_section;
use modstudio_community::{
    CommunityDownloadTask, DownloadSource, DownloadTaskStatus, GameBananaComment, GameBananaMod,
    GameBananaUpdate,
};
use modstudio_core::cache::format_bytes;
use modstudio_core::logger::AppLogger;
use modstudio_core::paths::community_download_dir;
use modstudio_mods::repository::{import_download, sanitize_directory_name};
use smallvec::smallvec;
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::assets::{spinning_loader_icon, svg_icon};
use crate::hosted_webview::InterceptedDownload;
use crate::motion::{
    MOTION_DRAWER_IN, MOTION_DRAWER_OUT, MOTION_EXIT, MOTION_SLOW, MotionCurve, PresenceTransition,
    clamp_opacity, content_in_offset_y,
};
use crate::views::modals::ActiveModal;
use crate::views::rich_text::{open_external_url, render_rich_blocks};
use crate::{ModStudioApp, theme};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameBananaDetailTab {
    Overview,
    Updates,
    Comments,
}

pub struct CommunityState {
    pub search_input: Entity<InputState>,
    pub page: u32,
    pub mods: Vec<GameBananaMod>,
    pub loaded_once: bool,
    pub loading_list: bool,
    pub list_error: Option<String>,
    pub selected_detail: Option<GameBananaMod>,
    pub loading_detail: bool,
    pub detail_error: Option<String>,
    pub detail_tab: GameBananaDetailTab,
    pub screenshot_idx: usize,
    pub updates: Vec<GameBananaUpdate>,
    pub comments: Vec<GameBananaComment>,
    pub comments_next_page: Option<u32>,
    detail_generation: u64,
    loading_updates: bool,
    loading_comments: Option<u32>,
    pub translated_html: Option<String>,
    pub show_translated: bool,
    pub translating: bool,
    pub translate_error: Option<String>,
    pub revealed_spoilers: HashSet<String>,
    images: HashMap<String, Option<Arc<RenderImage>>>,
    loading_images: HashSet<String>,
    pub(crate) ayaka_download_tx: mpsc::UnboundedSender<InterceptedDownload>,
    pending_ayaka_downloads: VecDeque<InterceptedDownload>,
    pub download_tasks: Vec<CommunityDownloadTask>,
    drawer_presence: PresenceTransition<()>,
    detail_presence: PresenceTransition<GameBananaMod>,
    cached_desc_key: Option<(u64, bool, usize)>,
    cached_desc_blocks: Vec<RichBlock>,
}

impl CommunityState {
    pub fn new(window: &mut Window, cx: &mut Context<ModStudioApp>) -> Self {
        let (ayaka_download_tx, mut ayaka_download_rx) =
            mpsc::unbounded_channel::<InterceptedDownload>();
        cx.spawn(async move |this, cx| {
            while let Some(download) = ayaka_download_rx.recv().await {
                let updated = this.update(cx, |view, cx| {
                    view.community.pending_ayaka_downloads.push_back(download);
                    cx.notify();
                });
                if updated.is_err() {
                    break;
                }
            }
        })
        .detach();
        let search_input = cx.new(|cx| InputState::new(window, cx).placeholder("搜索模组或作者"));
        Self {
            search_input,
            page: 1,
            mods: Vec::new(),
            loaded_once: false,
            loading_list: false,
            list_error: None,
            selected_detail: None,
            loading_detail: false,
            detail_error: None,
            detail_tab: GameBananaDetailTab::Overview,
            screenshot_idx: 0,
            updates: Vec::new(),
            comments: Vec::new(),
            comments_next_page: None,
            detail_generation: 0,
            loading_updates: false,
            loading_comments: None,
            translated_html: None,
            show_translated: false,
            translating: false,
            translate_error: None,
            revealed_spoilers: HashSet::new(),
            images: HashMap::new(),
            loading_images: HashSet::new(),
            ayaka_download_tx,
            pending_ayaka_downloads: VecDeque::new(),
            download_tasks: Vec::new(),
            drawer_presence: PresenceTransition::new(
                MOTION_DRAWER_IN,
                MotionCurve::DrawerIn,
                MOTION_DRAWER_OUT,
                MotionCurve::DrawerOut,
            ),
            detail_presence: PresenceTransition::new(
                MOTION_SLOW,
                MotionCurve::MotionOut,
                MOTION_EXIT,
                MotionCurve::EaseIn,
            ),
            cached_desc_key: None,
            cached_desc_blocks: Vec::new(),
        }
    }

    pub fn is_drawer_open(&self) -> bool {
        self.drawer_presence.is_open()
    }

    pub fn is_drawer_mounted(&self) -> bool {
        self.drawer_presence.is_mounted()
    }

    pub fn open_drawer(&mut self, now: Instant, reduced_motion: bool) {
        self.drawer_presence.open((), now, reduced_motion);
    }

    pub fn close_drawer(&mut self, now: Instant, reduced_motion: bool) {
        self.drawer_presence.close(now, reduced_motion);
    }

    pub fn toggle_drawer(&mut self, now: Instant, reduced_motion: bool) {
        if self.drawer_presence.is_open() {
            self.drawer_presence.close(now, reduced_motion);
        } else {
            self.drawer_presence.open((), now, reduced_motion);
        }
    }

    pub fn advance_motion(&mut self, now: Instant, reduced_motion: bool) -> bool {
        let a = self.drawer_presence.advance(now, reduced_motion);
        let b = self.detail_presence.advance(now, reduced_motion);
        a || b
    }

    pub fn clear_image_cache(&mut self) {
        self.images.clear();
    }

    pub fn clear_translation_cache(&mut self) {
        self.translated_html = None;
        self.show_translated = false;
        self.cached_desc_key = None;
    }

    fn description_blocks(&mut self, detail: &GameBananaMod) -> Vec<RichBlock> {
        let html = if self.show_translated {
            self.translated_html
                .as_deref()
                .unwrap_or(&detail.description)
        } else {
            &detail.description
        };
        let key = (detail.id, self.show_translated, html.len());
        if self.cached_desc_key != Some(key) {
            self.cached_desc_blocks = parse_safe_html(html);
            self.cached_desc_key = Some(key);
        }
        self.cached_desc_blocks.clone()
    }
    /// 按 URL 从内存缓存读取已解码图片；未命中时触发后台磁盘缓存与解码，就绪后自动重绘。
    pub fn request_image(
        &mut self,
        url: &str,
        cx: &mut Context<ModStudioApp>,
    ) -> Option<Arc<RenderImage>> {
        if let Some(cached) = self.images.get(url) {
            return cached.clone();
        }
        if self.loading_images.contains(url) {
            return None;
        }
        let target_url = url.to_string();
        self.loading_images.insert(target_url.clone());

        cx.spawn(async move |this, cx| {
            let runtime = this.read_with(cx, |app, _| app.runtime.clone()).ok();
            let decoded = if let Some(rt) = runtime {
                let u = target_url.clone();
                rt.spawn(async move {
                    let path = fetch_cached_image(&u).await.ok()?;
                    tokio::task::spawn_blocking(move || decode_render_image(&path))
                        .await
                        .ok()
                        .flatten()
                })
                .await
                .ok()
                .flatten()
            } else {
                None
            };

            let _ = this.update(cx, |view, cx| {
                view.community.loading_images.remove(&target_url);
                view.community.images.insert(target_url, decoded);
                cx.notify();
            });
        })
        .detach();
        None
    }
}

fn decode_render_image(path: &Path) -> Option<Arc<RenderImage>> {
    let decoded = image::open(path).ok()?.to_rgba8();
    let (w, h) = (decoded.width(), decoded.height());
    let mut bgra = decoded.into_raw();
    for pixel in bgra.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let buf = RgbaImage::from_raw(w, h, bgra)?;
    Some(Arc::new(RenderImage::new(smallvec![Frame::new(buf)])))
}

impl ModStudioApp {
    /// 加载指定页的 GameBanana 模组列表。
    pub(crate) fn load_gamebanana_page(&mut self, page: u32, cx: &mut Context<Self>) {
        if self.community.loading_list {
            return;
        }
        let target_page = page.max(1);
        self.community.page = target_page;
        self.community.loading_list = true;
        self.community.loaded_once = true;
        self.community.list_error = None;
        cx.notify();

        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(async move { list_mods(target_page).await })
                .await;
            let _ = this.update(cx, |view, cx| {
                view.community.loading_list = false;
                match result {
                    Ok(Ok(mods)) => {
                        view.community.mods = mods;
                        view.community.list_error = None;
                    }
                    Ok(Err(error)) => {
                        let msg = format!("{error:#}");
                        AppLogger::global().warning(format!("加载 GameBanana 列表失败：{msg}"));
                        view.community.list_error = Some(msg);
                    }
                    Err(error) => {
                        view.community.list_error = Some(format!("加载任务异常：{error}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// 打开单个 GameBanana 模组详情页（并发拉取 ProfilePage）。
    pub(crate) fn open_gamebanana_detail(&mut self, mod_id: u64, cx: &mut Context<Self>) {
        self.community.detail_generation = self.community.detail_generation.wrapping_add(1);
        let generation = self.community.detail_generation;
        self.community.selected_detail = None;
        self.community.loading_updates = false;
        self.community.loading_comments = None;
        self.community.translating = false;
        self.community.loading_detail = true;
        self.community.detail_error = None;
        self.community.detail_tab = GameBananaDetailTab::Overview;
        self.community.screenshot_idx = 0;
        self.community.updates.clear();
        self.community.comments.clear();
        self.community.comments_next_page = None;
        self.community.translated_html = None;
        self.community.show_translated = false;
        self.community.translate_error = None;
        self.community.revealed_spoilers.clear();
        cx.notify();

        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let result = runtime.spawn(async move { get_mod(mod_id).await }).await;
            let _ = this.update(cx, |view, cx| {
                if view.community.detail_generation != generation {
                    return;
                }
                view.community.loading_detail = false;
                match result {
                    Ok(Ok(detail)) => {
                        view.community.detail_presence.reopen(
                            detail.clone(),
                            Instant::now(),
                            view.reduced_motion,
                        );
                        view.community.selected_detail = Some(detail);
                        view.community.cached_desc_key = None;
                        view.community.detail_error = None;
                    }
                    Ok(Err(error)) => {
                        let msg = format!("{error:#}");
                        AppLogger::global().warning(format!("加载模组详情失败：{msg}"));
                        view.community.detail_error = Some(msg);
                    }
                    Err(error) => {
                        view.community.detail_error = Some(format!("详情任务异常：{error}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// 按需拉取当前模组的更新日志。
    pub(crate) fn load_gamebanana_updates(&mut self, mod_id: u64, cx: &mut Context<Self>) {
        let generation = self.community.detail_generation;
        if self.community.loading_updates {
            return;
        }
        self.community.loading_updates = true;
        cx.notify();

        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(async move { get_mod_updates(mod_id).await })
                .await;
            let _ = this.update(cx, |view, cx| {
                if view.community.detail_generation != generation
                    || view.community.selected_detail.as_ref().map(|d| d.id) != Some(mod_id)
                {
                    return;
                }
                view.community.loading_updates = false;
                if let Ok(Ok(updates)) = result {
                    view.community.updates = updates;
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// 按页拉取当前模组评论区。
    pub(crate) fn load_gamebanana_comments(
        &mut self,
        mod_id: u64,
        page: u32,
        append: bool,
        cx: &mut Context<Self>,
    ) {
        let generation = self.community.detail_generation;
        if self.community.loading_comments.is_some() {
            return;
        }
        self.community.loading_comments = Some(page);
        cx.notify();

        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(async move { get_mod_comments(mod_id, page).await })
                .await;
            let _ = this.update(cx, |view, cx| {
                if view.community.detail_generation != generation
                    || view.community.loading_comments != Some(page)
                    || view.community.selected_detail.as_ref().map(|d| d.id) != Some(mod_id)
                {
                    return;
                }
                view.community.loading_comments = None;
                if let Ok(Ok(page_res)) = result {
                    if append {
                        view.community.comments.extend(page_res.comments);
                    } else {
                        view.community.comments = page_res.comments;
                    }
                    view.community.comments_next_page = page_res.next_page;
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// 调用有道大模型翻译当前模组简介（优先命中缓存，支持强制重译）。
    pub(crate) fn translate_current_detail(&mut self, bypass_cache: bool, cx: &mut Context<Self>) {
        if self.community.translating {
            return;
        }
        let Some(detail) = &self.community.selected_detail else {
            return;
        };
        let mod_id = detail.id;
        let html = detail.description.clone();
        let updated_at = detail.updated_at.max(detail.modified_at);
        if html.trim().is_empty() {
            self.community.translate_error = Some("当前模组没有可翻译的简介正文。".to_string());
            cx.notify();
            return;
        }

        let generation = self.community.detail_generation;
        self.community.translating = true;
        self.community.translate_error = None;
        cx.notify();

        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let res = runtime
                .spawn(async move {
                    translate_section(mod_id, "description", &html, updated_at, bypass_cache).await
                })
                .await;
            let _ = this.update(cx, |view, cx| {
                if view.community.detail_generation != generation
                    || view.community.selected_detail.as_ref().map(|d| d.id) != Some(mod_id)
                {
                    return;
                }
                view.community.translating = false;
                match res {
                    Ok(Ok(translated)) => {
                        view.community.translated_html = Some(translated);
                        view.community.show_translated = true;
                        view.community.translate_error = None;
                    }
                    Ok(Err(error)) => {
                        let msg = format!("{error:#}");
                        AppLogger::global().warning(format!("翻译模组简介失败：{msg}"));
                        view.community.translate_error = Some(msg);
                    }
                    Err(error) => {
                        view.community.translate_error = Some(format!("翻译任务异常：{error}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn prompt_next_download(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.modal.is_mounted()
            && !self.drag_overlay.is_mounted()
            && let Some(dl) = self.community.pending_ayaka_downloads.pop_front()
        {
            let stem = Path::new(&dl.suggested_file_name)
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| dl.suggested_file_name.clone());
            let clean_name = sanitize_directory_name(&stem);
            let auto_install = self.config.gamebanana_install_after_download;
            self.open_modal_with_text(
                ActiveModal::CommunityDownload {
                    source: DownloadSource::AyakaMods,
                    file_name: dl.suggested_file_name,
                    download_url: dl.url,
                    size_bytes: None,
                    auto_install,
                },
                clean_name,
                window,
                cx,
            );
        }
    }

    /// 启动统一社区下载 → 导入 → 可选独占安装流水线（GameBanana 与 AyakaMods 共用）。
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn start_community_download(
        &mut self,
        source: DownloadSource,
        mod_name: String,
        file_name: String,
        download_url: String,
        size_bytes: Option<u64>,
        auto_install: bool,
        cx: &mut Context<Self>,
    ) {
        let task_id = Uuid::new_v4().to_string();
        let clean_name = sanitize_directory_name(&mod_name);
        let task = CommunityDownloadTask {
            id: task_id.clone(),
            source,
            mod_name: clean_name.clone(),
            file_name: file_name.clone(),
            downloaded_bytes: 0,
            total_bytes: size_bytes.filter(|&n| n > 0),
            status: DownloadTaskStatus::Queued,
            message: "正在准备下载……".to_string(),
        };
        self.community.download_tasks.insert(0, task);
        self.community
            .open_drawer(Instant::now(), self.reduced_motion);
        self.sync_webview_airspace(cx);
        cx.notify();

        let ext = Path::new(&file_name)
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .filter(|e| matches!(e.as_str(), "zip" | "rar" | "7z"))
            .unwrap_or_else(|| "zip".to_string());
        let staging_dir = match community_download_dir() {
            Ok(dir) => dir,
            Err(error) => {
                if let Some(task) = self.community.download_tasks.first_mut() {
                    task.status = DownloadTaskStatus::Failed;
                    task.message = error.to_string();
                }
                return;
            }
        };
        let download_path = staging_dir.join(format!("{task_id}.{ext}"));

        let runtime = self.runtime.clone();
        let (tx, mut rx) =
            mpsc::unbounded_channel::<(DownloadTaskStatus, u64, Option<u64>, String)>();

        let id_for_ui = task_id.clone();
        let name_for_log = clean_name.clone();
        runtime.spawn(async move {
            let _ = tx.send((
                DownloadTaskStatus::Downloading,
                0,
                size_bytes,
                "正在下载压缩包……".to_string(),
            ));

            let dl_res = download_file_streaming(&download_url, &download_path, |got, total| {
                let _ = tx.send((
                    DownloadTaskStatus::Downloading,
                    got,
                    total.or(size_bytes),
                    "正在下载压缩包……".to_string(),
                ));
            })
            .await;

            if let Err(error) = dl_res {
                let msg = format!("下载失败：{error:#}");
                AppLogger::global().error(format!("[{}] {name_for_log} {msg}", source.label()));
                let _ = tx.send((DownloadTaskStatus::Failed, 0, size_bytes, msg));
                return;
            }

            let _ = tx.send((
                DownloadTaskStatus::Importing,
                size_bytes.unwrap_or(0),
                size_bytes,
                "下载完成，正在解压并导入模组库……".to_string(),
            ));

            let path = download_path.clone();
            let progress = tx.clone();
            let imported = tokio::task::spawn_blocking(move || {
                import_download(&path, &clean_name, auto_install, || {
                    let _ = progress.send((
                        DownloadTaskStatus::Installing,
                        size_bytes.unwrap_or(0),
                        size_bytes,
                        "正在自动安装……".into(),
                    ));
                })
            })
            .await
            .map_err(anyhow::Error::from)
            .and_then(|r| r);
            let (item, install) = match imported {
                Ok(r) => r,
                Err(error) => {
                    let msg = format!(
                        "导入失败：{error:#}，下载文件保留在 {}",
                        download_path.display()
                    );
                    AppLogger::global().error(&msg);
                    let _ = tx.send((
                        DownloadTaskStatus::Failed,
                        size_bytes.unwrap_or(0),
                        size_bytes,
                        msg,
                    ));
                    return;
                }
            };
            let mut message = format!("已导入 {}", item.name);
            let mut status = DownloadTaskStatus::Completed;
            if let Some(warning) = item.warning {
                message.push_str(&format!("，{warning}"));
                status = DownloadTaskStatus::Partial;
            }
            if let Some(result) = install {
                if result.success {
                    message.push_str("，已自动安装");
                } else {
                    status = DownloadTaskStatus::Partial;
                    message.push_str(&format!(
                        "，自动安装失败：{}。可在模组库重试安装。",
                        result.message
                    ));
                }
            }
            if matches!(status, DownloadTaskStatus::Partial) {
                AppLogger::global().warning(&message);
            } else {
                AppLogger::global().info(&message);
            }
            let _ = tx.send((status, size_bytes.unwrap_or(0), size_bytes, message));
        });

        cx.spawn(async move |this, cx| {
            while let Some((status, downloaded, total, message)) = rx.recv().await {
                let finished = matches!(
                    status,
                    DownloadTaskStatus::Completed
                        | DownloadTaskStatus::Partial
                        | DownloadTaskStatus::Failed
                );
                let _ = this.update(cx, |view, cx| {
                    if let Some(item) = view
                        .community
                        .download_tasks
                        .iter_mut()
                        .find(|t| t.id == id_for_ui)
                    {
                        item.status = status;
                        item.downloaded_bytes = downloaded;
                        if total.is_some() {
                            item.total_bytes = total;
                        }
                        item.message = message;
                    }
                    if finished {
                        view.refresh_mod_library(None, cx);
                    }
                    cx.notify();
                });
                if finished {
                    break;
                }
            }
        })
        .detach();
    }
}

/// 渲染独立 GameBanana 社区页（严格对齐原版 `step_23_shot_1.png`：像素字标 ＋ 4 列纵卡网格 ＋ 暗墨抽屉）。
pub fn render_gamebanana_page(
    app: &mut ModStudioApp,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<> {
    let cur_page = app.community.page;
    let wordmark = app.brand_images.gamebanana_wordmark.clone();

    let search_box = div()
        .w(px(340.0))
        .h(px(36.0))
        .px(px(10.0))
        .rounded(px(6.0))
        .bg(theme::cream())
        .border_1()
        .border_color(theme::border_control())
        .flex()
        .items_center()
        .gap(px(6.0))
        .child(svg_icon("icons/search.svg", 15.0, theme::muted_ink()))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(Input::new(&app.community.search_input).appearance(false)),
        );

    let drawer_btn = community_icon_btn(
        "gb-open-drawer",
        "icons/download.svg",
        cx.listener(|this, _, _, cx| {
            this.community
                .toggle_drawer(Instant::now(), this.reduced_motion);
            this.sync_webview_airspace(cx);
            cx.notify();
        }),
    );

    let reload_btn = community_icon_btn(
        "btn-reload-gb",
        "icons/refresh-cw.svg",
        cx.listener(move |this, _, _, cx| {
            this.load_gamebanana_page(cur_page, cx);
        }),
    );

    let heading_left = div()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(match wordmark {
            Some(wm) => img(wm).w(px(318.0)).h(px(32.0)).into_any_element(),
            None => div()
                .text_size(px(30.0))
                .font_black()
                .text_color(theme::ink())
                .child("GameBanana")
                .into_any_element(),
        })
        .child(
            div()
                .text_size(px(12.0))
                .text_color(theme::help_ink())
                .child("浏览 Neverness To Everness 社区模组。"),
        );

    let workspace = render_gamebanana_workspace(app, cx);
    let page_p = app.page_enter_progress();
    let page_alpha = clamp_opacity(page_p);
    let page_offset_y = if app.reduced_motion {
        0.0
    } else {
        content_in_offset_y(page_p)
    };

    div()
        .relative()
        .flex()
        .flex_col()
        .size_full()
        .min_h_0()
        .px(px(22.0))
        .pb(px(18.0))
        .bg(theme::surface_paper())
        .child(
            div()
                .relative()
                .top(px(page_offset_y))
                .opacity(page_alpha)
                .flex_shrink_0()
                .pt(px(25.0))
                .pb(px(20.0))
                .border_b_1()
                .border_color(theme::rule())
                .flex()
                .items_end()
                .justify_between()
                .gap(px(18.0))
                .child(heading_left)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.0))
                        .child(search_box)
                        .child(drawer_btn)
                        .child(reload_btn),
                ),
        )
        .child(
            div()
                .relative()
                .top(px(page_offset_y))
                .opacity(page_alpha)
                .flex_1()
                .min_h_0()
                .pt(px(14.0))
                .child(workspace),
        )
}

/// 渲染独立 AyakaMods 社区页（严格对齐原版 `step_29.png`）。
pub fn render_ayakamods_page(
    app: &ModStudioApp,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<> {
    let drawer_btn = community_icon_btn(
        "ayaka-open-drawer",
        "icons/download.svg",
        cx.listener(|this, _, _, cx| {
            this.community
                .toggle_drawer(Instant::now(), this.reduced_motion);
            this.sync_webview_airspace(cx);
            cx.notify();
        }),
    );
    let reload_btn = community_icon_btn(
        "btn-reload-ayaka",
        "icons/refresh-cw.svg",
        cx.listener(|this, _, window, cx| {
            if let Some(wv) = &this.ayakamods_webview {
                wv.reload(cx);
            } else {
                this.webview_error = None;
                this.ensure_active_webview(window, cx);
                cx.notify();
            }
        }),
    );

    let page_p = app.page_enter_progress();
    let page_alpha = clamp_opacity(page_p);
    let page_offset_y = if app.reduced_motion {
        0.0
    } else {
        content_in_offset_y(page_p)
    };

    let body = if let Some(hosted) = &app.ayakamods_webview {
        div()
            .size_full()
            .child(hosted.entity().clone())
            .into_any_element()
    } else {
        let ayaka_icon = app.brand_images.ayakamods_icon.clone();
        div()
            .size_full()
            .bg(theme::rgb_with_alpha(0xfffcf6, 0.85))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .p(px(32.0))
            .child(
                div()
                    .w(px(72.0))
                    .h(px(72.0))
                    .mb(px(18.0))
                    .rounded(px(8.0))
                    .bg(theme::ink())
                    .border_1()
                    .border_color(rgb(0x857d70))
                    .flex()
                    .items_center()
                    .justify_center()
                    .when_some(ayaka_icon, |box_el, ico| {
                        box_el.child(img(ico).w(px(32.0)).h(px(32.0)))
                    }),
            )
            .child(
                div()
                    .mb(px(8.0))
                    .text_size(px(24.0))
                    .font_bold()
                    .text_color(theme::ink())
                    .child("AyakaMods 社区浏览"),
            )
            .child(
                div()
                    .mb(px(18.0))
                    .max_w(px(520.0))
                    .text_size(px(13.0))
                    .text_color(theme::help_ink())
                    .child(app.webview_error.clone().unwrap_or_else(|| {
                        "正在初始化 AyakaMods WebView2 社区浏览器……".to_string()
                    })),
            )
            .child(
                div()
                    .px(px(12.0))
                    .py(px(8.0))
                    .rounded(px(6.0))
                    .bg(theme::rgb_with_alpha(0xffffff, 0.66))
                    .border_1()
                    .border_color(rgb(0xc7bdad))
                    .font_family("Consolas")
                    .text_size(px(12.0))
                    .text_color(rgb(0x665e54))
                    .child("https://ayakamods.com/games/neverness-to-everness.417/"),
            )
            .into_any_element()
    };

    div()
        .relative()
        .flex()
        .flex_col()
        .size_full()
        .min_h_0()
        .px(px(22.0))
        .pb(px(18.0))
        .bg(theme::surface_paper())
        .child(
            div()
                .relative()
                .top(px(page_offset_y))
                .opacity(page_alpha)
                .flex_shrink_0()
                .pt(px(25.0))
                .pb(px(20.0))
                .border_b_1()
                .border_color(theme::rule())
                .flex()
                .items_end()
                .justify_between()
                .gap(px(18.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_size(px(28.0))
                                .font_black()
                                .text_color(theme::ink())
                                .child("AyakaMods"),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(theme::help_ink())
                                .child("浏览社区模组，点击站内下载即可导入模组库。"),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.0))
                        .child(drawer_btn)
                        .child(reload_btn),
                ),
        )
        .child(
            div()
                .relative()
                .top(px(page_offset_y))
                .opacity(page_alpha)
                .flex_1()
                .min_h_0()
                .pt(px(14.0))
                .child(
                    div()
                        .size_full()
                        .rounded(px(12.0))
                        .overflow_hidden()
                        .border_1()
                        .border_color(rgb(0x857d70))
                        .bg(rgb(0xf7f4ee))
                        .child(body),
                ),
        )
}

fn community_icon_btn<F>(
    id: &'static str,
    icon_path: &'static str,
    on_click: F,
) -> impl IntoElement + use<F>
where
    F: Fn(&gpui_kit::ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
{
    div()
        .id(id)
        .w(px(36.0))
        .h(px(36.0))
        .rounded(px(6.0))
        .bg(theme::cream())
        .border_1()
        .border_color(theme::border_control())
        .cursor_pointer()
        .hover(|s| s.bg(theme::sand_pill()))
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .on_click(on_click)
        .child(svg_icon(icon_path, 16.0, theme::ink()))
}

fn render_gamebanana_workspace(
    app: &mut ModStudioApp,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<> {
    let list_col = render_gamebanana_list(app, cx);
    let detail_col = render_gamebanana_detail(app, cx);

    let mut split = div()
        .flex()
        .size_full()
        .min_h_0()
        .gap(px(14.0))
        .child(list_col);
    if let Some(detail) = detail_col {
        split = split.child(detail);
    }
    split
}

fn render_gamebanana_list(
    app: &mut ModStudioApp,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<> {
    let page = app.community.page;
    let loading = app.community.loading_list;
    let error = app.community.list_error.clone();
    let selected_id = app.community.selected_detail.as_ref().map(|m| m.id);
    let query = app
        .community
        .search_input
        .read(cx)
        .value()
        .trim()
        .to_lowercase();
    let mods: Vec<GameBananaMod> = app
        .community
        .mods
        .iter()
        .filter(|m| {
            query.is_empty()
                || m.name.to_lowercase().contains(&query)
                || m.authors.to_lowercase().contains(&query)
        })
        .cloned()
        .collect();

    let prev_btn = Button::new("gb-prev-page")
        .secondary()
        .xsmall()
        .label("上一页")
        .on_click(cx.listener(move |this, _, _, cx| {
            if page > 1 {
                this.load_gamebanana_page(page - 1, cx);
            }
        }));
    let next_btn = Button::new("gb-next-page")
        .secondary()
        .xsmall()
        .label("下一页")
        .on_click(cx.listener(move |this, _, _, cx| {
            this.load_gamebanana_page(page + 1, cx);
        }));

    let mut scroll = div()
        .id("gb-mod-list-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .pb(px(18.0))
        .flex()
        .flex_col()
        .gap(px(14.0));

    if loading && mods.is_empty() {
        scroll = scroll.child(
            div()
                .min_h(px(260.0))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(10.0))
                .text_size(px(12.0))
                .text_color(theme::muted_ink())
                .child(spinning_loader_icon(
                    34.0,
                    theme::muted_ink(),
                    !app.reduced_motion,
                ))
                .child("正在读取 GameBanana 模组……"),
        );
    } else if let Some(err) = error {
        scroll = scroll.child(
            div()
                .min_h(px(260.0))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(10.0))
                .text_size(px(12.0))
                .text_color(theme::warning())
                .child(svg_icon("icons/triangle-alert.svg", 36.0, theme::warning()))
                .child(
                    div()
                        .text_size(px(16.0))
                        .font_bold()
                        .text_color(theme::ink())
                        .child("GameBanana 加载失败"),
                )
                .child(err),
        );
    } else if mods.is_empty() {
        scroll = scroll.child(
            div()
                .min_h(px(260.0))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(10.0))
                .text_size(px(12.0))
                .text_color(theme::muted_ink())
                .child(svg_icon("icons/search.svg", 36.0, theme::muted_ink()))
                .child(
                    div()
                        .text_size(px(16.0))
                        .font_bold()
                        .text_color(theme::ink())
                        .child("没有匹配的模组"),
                )
                .child("换一个关键词试试。"),
        );
    } else {
        // 原版 4 列纵卡网格（有详情打开或退场期间保持 2 列，避免列数突变抖动）
        let cols = if selected_id.is_some()
            || app.community.loading_detail
            || app.community.detail_presence.is_mounted()
        {
            2
        } else {
            4
        };
        for (row_idx, chunk) in mods.chunks(cols).enumerate() {
            let mut row_el = div().w_full().flex().gap(px(14.0));
            for (col_idx, item) in chunk.iter().enumerate() {
                let idx = row_idx * cols + col_idx;
                let is_selected = selected_id == Some(item.id);
                let thumb = item
                    .preview_url
                    .as_deref()
                    .and_then(|u| app.community.request_image(u, cx));
                let mod_id = item.id;

                let cover = match thumb {
                    Some(image) => div()
                        .w_full()
                        .h(px(154.0))
                        .flex_shrink_0()
                        .bg(rgb(0x2f2e2a))
                        .overflow_hidden()
                        .child(img(image).size_full()),
                    None => div()
                        .w_full()
                        .h(px(154.0))
                        .flex_shrink_0()
                        .bg(rgb(0x2f2e2a))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(svg_icon("icons/download.svg", 22.0, theme::paper())),
                };

                row_el = row_el.child(
                    div()
                        .id(("gb-card", idx))
                        .flex_1()
                        .min_w_0()
                        .min_h(px(258.0))
                        .rounded(px(8.0))
                        .overflow_hidden()
                        .cursor_pointer()
                        .bg(if is_selected {
                            theme::mod_row_active()
                        } else {
                            theme::mod_row_bg()
                        })
                        .border_2()
                        .border_color(if is_selected {
                            theme::vermilion()
                        } else {
                            theme::card_border()
                        })
                        .hover(|s| {
                            s.border_color(theme::vermilion())
                                .bg(theme::mod_row_hover())
                        })
                        .flex()
                        .flex_col()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.open_gamebanana_detail(mod_id, cx);
                        }))
                        .child(cover)
                        .child(
                            div()
                                .px(px(13.0))
                                .py(px(12.0))
                                .flex()
                                .flex_col()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .text_size(px(15.0))
                                        .font_bold()
                                        .text_color(theme::ink())
                                        .truncate()
                                        .child(item.name.clone()),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(theme::muted_ink())
                                        .truncate()
                                        .child(item.authors.clone()),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(theme::muted_ink())
                                        .truncate()
                                        .child(format!(
                                            "{} 下载 · {} 喜欢 · {} 浏览 · {} 评论",
                                            item.downloads, item.likes, item.views, item.comments
                                        )),
                                ),
                        ),
                );
            }
            for _ in chunk.len()..cols {
                row_el = row_el.child(div().flex_1().min_w_0());
            }
            scroll = scroll.child(row_el);
        }

        scroll = scroll.child(
            div()
                .w_full()
                .py(px(8.0))
                .flex()
                .items_center()
                .justify_center()
                .gap(px(12.0))
                .child(prev_btn)
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(theme::muted_ink())
                        .child(format!("第 {page} 页")),
                )
                .child(next_btn),
        );
    }

    div()
        .flex_1()
        .min_w_0()
        .h_full()
        .flex()
        .flex_col()
        .child(scroll)
}

fn render_gamebanana_detail(
    app: &mut ModStudioApp,
    cx: &mut Context<ModStudioApp>,
) -> Option<impl IntoElement + use<>> {
    if app.community.loading_detail {
        return Some(
            div()
                .w(px(520.0))
                .h_full()
                .flex_shrink_0()
                .bg(theme::surface_panel())
                .border_l_1()
                .border_color(theme::rule())
                .p_5()
                .text_xs()
                .text_color(theme::muted_ink())
                .child("正在加载模组详情……"),
        );
    }

    let detail_frame = app
        .community
        .detail_presence
        .sample(app.frame_now, app.reduced_motion);
    let (detail, detail_alpha, detail_offset_y) = match detail_frame {
        Some(frame) => {
            let alpha = clamp_opacity(frame.progress);
            let dy = if app.reduced_motion || frame.exiting {
                0.0
            } else {
                content_in_offset_y(frame.progress)
            };
            (frame.value.clone(), alpha, dy)
        }
        None => (app.community.selected_detail.clone()?, 1.0, 0.0),
    };
    let mod_id = detail.id;
    let detail_tab = app.community.detail_tab;
    let screenshot_idx = app
        .community
        .screenshot_idx
        .min(detail.screenshots.len().saturating_sub(1));
    let active_shot = detail
        .screenshots
        .get(screenshot_idx)
        .and_then(|s| app.community.request_image(&s.url, cx));

    let open_page_url = detail.profile_url.clone();
    let open_web_btn = Button::new("gb-open-web")
        .secondary()
        .xsmall()
        .label("浏览器打开")
        .on_click(move |_, _, _| {
            open_external_url(&open_page_url);
        });
    let close_detail = Button::new("gb-close-detail")
        .secondary()
        .xsmall()
        .label("关闭")
        .on_click(cx.listener(|this, _, _, cx| {
            this.community.detail_generation = this.community.detail_generation.wrapping_add(1);
            this.community.selected_detail = None;
            this.community
                .detail_presence
                .close(Instant::now(), this.reduced_motion);
            cx.notify();
        }));

    let tab_btn = |id: &'static str,
                   label: &'static str,
                   target: GameBananaDetailTab,
                   cx: &mut Context<ModStudioApp>| {
        let b = Button::new(id).xsmall().label(label);
        let b = if detail_tab == target {
            b.primary()
        } else {
            b.secondary()
        };
        b.on_click(cx.listener(move |this, _, _, cx| {
            this.community.detail_tab = target;
            if target == GameBananaDetailTab::Updates && this.community.updates.is_empty() {
                this.load_gamebanana_updates(mod_id, cx);
            } else if target == GameBananaDetailTab::Comments && this.community.comments.is_empty()
            {
                this.load_gamebanana_comments(mod_id, 1, false, cx);
            }
            cx.notify();
        }))
    };

    let t_over = tab_btn(
        "gb-dtab-overview",
        "简介与文件",
        GameBananaDetailTab::Overview,
        cx,
    );
    let t_upd = tab_btn(
        "gb-dtab-updates",
        "更新日志",
        GameBananaDetailTab::Updates,
        cx,
    );
    let t_cmt = tab_btn(
        "gb-dtab-comments",
        "评论区",
        GameBananaDetailTab::Comments,
        cx,
    );

    let mut body = div()
        .id("gb-detail-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .p_4()
        .flex()
        .flex_col()
        .gap_3();

    // 截图画廊
    if !detail.screenshots.is_empty() {
        let mut shot_box = div()
            .p_2()
            .rounded(px(8.0))
            .bg(theme::surface_ink())
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .h(px(220.0))
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .overflow_hidden()
                    .child(match active_shot {
                        Some(image) => img(image)
                            .max_w(px(480.0))
                            .max_h(px(220.0))
                            .into_any_element(),
                        None => div()
                            .text_xs()
                            .text_color(theme::ink_muted())
                            .child("正在加载高清截图……")
                            .into_any_element(),
                    }),
            );
        if detail.screenshots.len() > 1 {
            let shot_count = detail.screenshots.len();
            let prev_shot = Button::new("gb-shot-prev")
                .secondary()
                .xsmall()
                .label("上一张")
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.community.screenshot_idx = if this.community.screenshot_idx == 0 {
                        shot_count - 1
                    } else {
                        this.community.screenshot_idx - 1
                    };
                    cx.notify();
                }));
            let next_shot = Button::new("gb-shot-next")
                .secondary()
                .xsmall()
                .label("下一张")
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.community.screenshot_idx =
                        (this.community.screenshot_idx + 1) % shot_count;
                    cx.notify();
                }));
            shot_box = shot_box.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(prev_shot)
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme::ink_muted())
                            .child(format!("{} ／ {shot_count}", screenshot_idx + 1)),
                    )
                    .child(next_shot),
            );
        }
        body = body.child(shot_box);
    }

    match detail_tab {
        GameBananaDetailTab::Overview => {
            // 翻译工具条
            let translating = app.community.translating;
            let show_trans = app.community.show_translated;
            let has_trans = app.community.translated_html.is_some();

            let trans_btn = Button::new("gb-translate-btn")
                .primary()
                .xsmall()
                .label(if translating {
                    "正在翻译……"
                } else if has_trans && show_trans {
                    "查看原文"
                } else if has_trans {
                    "查看译文"
                } else {
                    "翻译为简体中文"
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    if this.community.translating {
                        return;
                    }
                    if this.community.translated_html.is_some() {
                        this.community.show_translated = !this.community.show_translated;
                        cx.notify();
                    } else {
                        this.translate_current_detail(false, cx);
                    }
                }));

            let mut trans_bar = div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(div().text_xs().font_semibold().child("模组简介"))
                .child(
                    div().flex().items_center().gap_1().child(trans_btn).child(
                        Button::new("gb-retranslate-btn")
                            .secondary()
                            .xsmall()
                            .label("重译")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.translate_current_detail(true, cx);
                            })),
                    ),
                );
            if let Some(err) = app.community.translate_error.clone() {
                trans_bar = div().flex().flex_col().gap_1().child(trans_bar).child(
                    div()
                        .text_xs()
                        .text_color(theme::vermilion())
                        .child(format!("翻译提示：{err}")),
                );
            }

            let blocks = app.community.description_blocks(&detail);

            let desc_box = div()
                .p_3()
                .rounded(px(6.0))
                .bg(theme::paper())
                .border_1()
                .border_color(theme::rule())
                .flex()
                .flex_col()
                .gap_2()
                .child(trans_bar)
                .child(if blocks.is_empty() {
                    div()
                        .text_xs()
                        .text_color(theme::muted_ink())
                        .child("该模组未填写文字简介。")
                        .into_any_element()
                } else {
                    render_rich_blocks(app, &blocks, "gb-desc", cx).into_any_element()
                });
            body = body.child(desc_box);

            // 可下载文件列表
            let mut files_box = div()
                .p_3()
                .rounded(px(6.0))
                .bg(theme::paper())
                .border_1()
                .border_color(theme::rule())
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .text_xs()
                        .font_semibold()
                        .child(format!("可下载文件（{} 个）", detail.files.len())),
                );

            for (f_idx, file) in detail.files.iter().enumerate() {
                let default_mod_name = sanitize_directory_name(&detail.name);
                let f_name = file.name.clone();
                let f_url = file.download_url.clone();
                let f_size = file.size_bytes;
                let dl_btn = Button::new(("gb-dl-file", f_idx))
                    .primary()
                    .xsmall()
                    .label("下载并导入")
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let auto_install = this.config.gamebanana_install_after_download;
                        this.open_modal_with_text(
                            ActiveModal::CommunityDownload {
                                source: DownloadSource::GameBanana,
                                file_name: f_name.clone(),
                                download_url: f_url.clone(),
                                size_bytes: Some(f_size),
                                auto_install,
                            },
                            default_mod_name.clone(),
                            window,
                            cx,
                        );
                    }));

                files_box = files_box.child(
                    div()
                        .p_2()
                        .rounded(px(5.0))
                        .bg(theme::surface_cream())
                        .border_1()
                        .border_color(theme::rule())
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .min_w_0()
                                .flex_1()
                                .child(
                                    div()
                                        .text_xs()
                                        .font_semibold()
                                        .truncate()
                                        .child(file.name.clone()),
                                )
                                .child(div().text_xs().text_color(theme::muted_ink()).child(
                                    format!(
                                        "{} ｜ 下载 {} 次{}",
                                        format_bytes(file.size_bytes),
                                        file.download_count,
                                        if file.version.is_empty() {
                                            String::new()
                                        } else {
                                            format!(" ｜ v{}", file.version)
                                        }
                                    ),
                                )),
                        )
                        .child(dl_btn),
                );
            }
            body = body.child(files_box);
        }
        GameBananaDetailTab::Updates => {
            if app.community.loading_updates {
                body = body.child(
                    div()
                        .text_xs()
                        .text_color(theme::muted_ink())
                        .child("正在加载更新日志……"),
                );
            } else if app.community.updates.is_empty() {
                body = body.child(
                    div()
                        .text_xs()
                        .text_color(theme::muted_ink())
                        .child("该模组暂无更新日志。"),
                );
            } else {
                let updates = app.community.updates.clone();
                for (u_idx, upd) in updates.into_iter().enumerate() {
                    let blocks = parse_safe_html(&upd.description);
                    let mut card = div()
                        .p_3()
                        .rounded(px(6.0))
                        .bg(theme::paper())
                        .border_1()
                        .border_color(theme::rule())
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(div().text_xs().font_semibold().child(format!(
                            "{}{}",
                            upd.name,
                            if upd.version.is_empty() {
                                String::new()
                            } else {
                                format!("（{}）", upd.version)
                            }
                        )));
                    for change in upd.changes {
                        card = card.child(
                            div()
                                .text_xs()
                                .text_color(theme::muted_ink())
                                .child(format!("• [{}] {}", change.category, change.text)),
                        );
                    }
                    if !blocks.is_empty() {
                        card = card.child(render_rich_blocks(
                            app,
                            &blocks,
                            &format!("gb-upd-{u_idx}"),
                            cx,
                        ));
                    }
                    body = body.child(card);
                }
            }
        }
        GameBananaDetailTab::Comments => {
            if app.community.loading_comments.is_some() && app.community.comments.is_empty() {
                body = body.child(
                    div()
                        .text_xs()
                        .text_color(theme::muted_ink())
                        .child("正在加载评论……"),
                );
            } else if app.community.comments.is_empty() {
                body = body.child(
                    div()
                        .text_xs()
                        .text_color(theme::muted_ink())
                        .child("暂无评论。"),
                );
            } else {
                let comments = app.community.comments.clone();
                for (c_idx, cmt) in comments.into_iter().enumerate() {
                    body = body.child(render_comment_card(
                        app,
                        &cmt,
                        &format!("gb-c-{c_idx}"),
                        0,
                        cx,
                    ));
                }
                if let Some(next_p) = app.community.comments_next_page {
                    body = body.child(
                        Button::new("gb-more-comments")
                            .secondary()
                            .xsmall()
                            .label("加载更多评论")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.load_gamebanana_comments(mod_id, next_p, true, cx);
                            })),
                    );
                }
            }
        }
    }

    Some(
        div()
            .relative()
            .top(px(detail_offset_y))
            .opacity(detail_alpha)
            .w(px(520.0))
            .h_full()
            .flex_shrink_0()
            .bg(theme::surface_panel())
            .border_l_1()
            .border_color(theme::rule())
            .flex()
            .flex_col()
            .child(
                div()
                    .px_4()
                    .py_2()
                    .border_b_1()
                    .border_color(theme::rule())
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .text_sm()
                                    .font_semibold()
                                    .truncate()
                                    .flex_1()
                                    .child(detail.name),
                            )
                            .child(div().flex().gap_1().child(open_web_btn).child(close_detail)),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme::muted_ink())
                                    .child(format!("作者：{}", detail.authors)),
                            )
                            .child(div().flex().gap_1().child(t_over).child(t_upd).child(t_cmt)),
                    ),
            )
            .child(body),
    )
}

fn render_comment_card(
    app: &mut ModStudioApp,
    comment: &GameBananaComment,
    prefix: &str,
    depth: usize,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<> {
    let blocks = parse_safe_html(&comment.content);
    let mut card = div()
        .ml(px((depth.min(3) * 14) as f32))
        .p_2()
        .rounded(px(6.0))
        .bg(theme::paper())
        .border_1()
        .border_color(theme::rule())
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .text_xs()
                .font_semibold()
                .text_color(theme::ink())
                .child(comment.author.name.clone()),
        )
        .child(render_rich_blocks(app, &blocks, prefix, cx));

    for (r_idx, reply) in comment.replies.iter().enumerate() {
        card = card.child(render_comment_card(
            app,
            reply,
            &format!("{prefix}-r{r_idx}"),
            depth + 1,
            cx,
        ));
    }
    card
}

pub fn render_download_drawer(
    app: &ModStudioApp,
    cx: &mut Context<ModStudioApp>,
) -> Option<impl IntoElement + use<>> {
    let now = app.frame_now;
    let reduced = app.reduced_motion;
    let frame = app.community.drawer_presence.sample(now, reduced)?;
    let interactive = !frame.exiting;
    let progress = clamp_opacity(frame.progress);
    let slide_offset = if reduced {
        0.0
    } else {
        (1.0 - progress) * 440.0
    };
    let overlay_bg = theme::rgb_with_alpha(0x000000, 0.28 * progress);

    let tasks = app.community.download_tasks.clone();
    let clear_done = Button::new("drawer-clear-done")
        .secondary()
        .xsmall()
        .label("清理已完成")
        .on_click(cx.listener(|this, _, _, cx| {
            this.community.download_tasks.retain(|t| {
                !matches!(
                    t.status,
                    DownloadTaskStatus::Completed
                        | DownloadTaskStatus::Partial
                        | DownloadTaskStatus::Failed
                )
            });
            cx.notify();
        }));
    let close_drawer = Button::new("drawer-close")
        .secondary()
        .xsmall()
        .label("收起")
        .on_click(cx.listener(|this, _, _, cx| {
            this.community
                .close_drawer(Instant::now(), this.reduced_motion);
            this.sync_webview_airspace(cx);
            cx.notify();
        }));

    let mut list = div()
        .id("download-drawer-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .p_3()
        .flex()
        .flex_col()
        .gap_2();

    if tasks.is_empty() {
        list =
            list.child(div().p_3().text_xs().text_color(theme::muted_ink()).child(
                "暂无社区下载任务。在 GameBanana 点击文件或在 AyakaMods 点击下载即可接管。",
            ));
    } else {
        for task in tasks {
            let progress_text = match task.total_bytes {
                Some(total) if total > 0 => {
                    let pct = ((task.downloaded_bytes as u128 * 100) / total as u128).min(100);
                    format!(
                        "{} ／ {}（{pct}%）",
                        format_bytes(task.downloaded_bytes),
                        format_bytes(total)
                    )
                }
                _ if task.downloaded_bytes > 0 => format_bytes(task.downloaded_bytes),
                _ => String::new(),
            };
            let badge_color = match task.status {
                DownloadTaskStatus::Completed => theme::success(),
                DownloadTaskStatus::Failed => theme::vermilion(),
                _ => theme::warning(),
            };
            list = list.child(
                div()
                    .p_3()
                    .rounded(px(6.0))
                    .bg(theme::paper())
                    .border_1()
                    .border_color(theme::rule())
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(div().text_xs().font_semibold().truncate().child(format!(
                                "[{}] {}",
                                task.source.label(),
                                task.mod_name
                            )))
                            .child(
                                div()
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(badge_color)
                                    .child(task.status.label()),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme::muted_ink())
                            .truncate()
                            .child(task.file_name),
                    )
                    .child(div().text_xs().text_color(theme::muted_ink()).child(
                        if progress_text.is_empty() {
                            task.message
                        } else {
                            format!("{} · {progress_text}", task.message)
                        },
                    )),
            );
        }
    }

    Some(
        div()
            .absolute()
            .inset_0()
            .overflow_hidden()
            .flex()
            .child(
                div()
                    .id("dl-drawer-backdrop")
                    .flex_1()
                    .h_full()
                    .bg(overlay_bg)
                    .when(interactive, |b| {
                        b.on_click(cx.listener(|this, _, _, cx| {
                            this.community
                                .close_drawer(Instant::now(), this.reduced_motion);
                            this.sync_webview_airspace(cx);
                            cx.notify();
                        }))
                    }),
            )
            .child(
                div()
                    .w(px(440.0))
                    .h_full()
                    .mr(px(-slide_offset))
                    .flex_shrink_0()
                    .bg(theme::dark_panel())
                    .text_color(theme::paper())
                    .border_l(px(3.0))
                    .border_color(theme::dark_border())
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .px(px(28.0))
                            .pt(px(56.0))
                            .pb(px(22.0))
                            .bg(theme::dark_header())
                            .border_b_1()
                            .border_color(theme::dark_rule())
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(22.0))
                                    .font_extrabold()
                                    .text_color(theme::paper())
                                    .child("下载列表"),
                            )
                            .child(div().flex().gap_2().child(clear_done).child(close_drawer)),
                    )
                    .child(list),
            ),
    )
}
