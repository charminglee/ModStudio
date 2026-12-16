//! 双社区统一视图：GameBanana 原生网格浏览／居中富文本详情与灯箱／多区块有道翻译 ＋ AyakaMods WebView2 ＋ 统一下载队列抽屉。

use crate::app::Session;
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
    AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, ObjectFit,
    ParentElement as _, RenderImage, ScrollHandle, StatefulInteractiveElement as _, Styled as _,
    StyledImage as _, Window, div, img, point, px, rgb,
};
use image::{Frame, RgbaImage};
use modstudio_community::download_marks::{load_download_marks, record_download_mark};
use modstudio_community::gamebanana::{
    download_file_streaming, get_mod, get_mod_comments, get_mod_updates, list_mods,
};
use modstudio_community::image_cache::fetch_cached_image;
use modstudio_community::rich_html::{RichBlock, extract_translatable_text};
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
    MOTION_DIALOG_IN, MOTION_DRAWER_IN, MOTION_DRAWER_OUT, MOTION_EXIT, MOTION_NORMAL, MotionCurve,
    PresenceTransition, ScalarTransition, clamp_opacity, content_in_offset_y,
};
use crate::views::gamebanana_detail::hash_html;
use crate::views::modals::ActiveModal;
use crate::{ModStudioApp, theme};

/// 详情页独立异步数据请求状态（1:1 对齐原版 `DetailRequest<T>`）。
#[derive(Debug, Clone)]
pub enum DetailRequest<T> {
    Loading,
    Error(String),
    Ready(T),
}

/// 单个可翻译内容区块的翻译状态与富文本 AST 缓存（1:1 对齐原版 `GameBananaTranslation`）。
#[derive(Debug, Clone, Default)]
pub struct SectionTranslationState {
    pub translated_html: Option<String>,
    pub show_translation: bool,
    pub loading: bool,
    pub error: Option<String>,
    pub unchanged_source_hash: Option<u64>,
    pub cached_orig_key: Option<(usize, u64)>,
    pub cached_orig_blocks: Vec<RichBlock>,
    pub cached_trans_key: Option<(usize, u64)>,
    pub cached_trans_blocks: Vec<RichBlock>,
}

/// 内存解码后的社区图片与原始像素尺寸（供灯箱原始尺寸展示使用）。
#[derive(Clone)]
pub struct CachedCommunityImage {
    pub image: Arc<RenderImage>,
    pub width: u32,
    pub height: u32,
}

pub struct CommunityState {
    pub search_input: Entity<InputState>,
    pub page: u32,
    pub mods: Vec<GameBananaMod>,
    pub loaded_once: bool,
    pub loading_list: bool,
    pub list_error: Option<String>,
    pub download_marks: HashMap<u64, String>,
    pub detail_initial: Option<GameBananaMod>,
    pub detail_request_gen: u64,
    pub detail_profile: DetailRequest<GameBananaMod>,
    pub detail_updates: DetailRequest<Vec<GameBananaUpdate>>,
    pub detail_comments: Vec<GameBananaComment>,
    pub detail_comments_next_page: Option<u32>,
    pub detail_comments_loading: bool,
    pub detail_comments_error: Option<String>,
    pub detail_scroll: ScrollHandle,
    pub detail_collapsible_open: HashMap<String, bool>,
    pub detail_collapsible_anim: HashMap<String, ScalarTransition>,
    pub detail_translations: HashMap<String, SectionTranslationState>,
    pub revealed_spoilers: HashSet<String>,
    images: HashMap<String, Option<CachedCommunityImage>>,
    loading_images: HashSet<String>,
    pub(crate) ayaka_download_tx: mpsc::UnboundedSender<InterceptedDownload>,
    pending_ayaka_downloads: VecDeque<InterceptedDownload>,
    pub download_tasks: Vec<CommunityDownloadTask>,
    drawer_presence: PresenceTransition<()>,
    pub detail_dialog_presence: PresenceTransition<GameBananaMod>,
    pub lightbox_presence: PresenceTransition<usize>,
    pub lightbox_original_size: bool,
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
            download_marks: load_download_marks(),
            detail_initial: None,
            detail_request_gen: 0,
            detail_profile: DetailRequest::Loading,
            detail_updates: DetailRequest::Loading,
            detail_comments: Vec::new(),
            detail_comments_next_page: None,
            detail_comments_loading: false,
            detail_comments_error: None,
            detail_scroll: ScrollHandle::new(),
            detail_collapsible_open: HashMap::new(),
            detail_collapsible_anim: HashMap::new(),
            detail_translations: HashMap::new(),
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
            detail_dialog_presence: PresenceTransition::new(
                MOTION_DIALOG_IN,
                MotionCurve::MotionOut,
                MOTION_EXIT,
                MotionCurve::EaseIn,
            ),
            lightbox_presence: PresenceTransition::new(
                MOTION_DIALOG_IN,
                MotionCurve::MotionOut,
                MOTION_EXIT,
                MotionCurve::EaseIn,
            ),
            lightbox_original_size: false,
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

    pub fn is_detail_open(&self) -> bool {
        self.detail_dialog_presence.is_open()
    }

    pub fn is_detail_mounted(&self) -> bool {
        self.detail_dialog_presence.is_mounted()
    }

    pub fn is_lightbox_open(&self) -> bool {
        self.lightbox_presence.is_open()
    }

    pub fn is_collapsible_open(&self, key: &str, default_open: bool) -> bool {
        self.detail_collapsible_open
            .get(key)
            .copied()
            .unwrap_or(default_open)
    }

    pub fn collapsible_progress(
        &self,
        key: &str,
        default_open: bool,
        now: Instant,
        reduced_motion: bool,
    ) -> f32 {
        if let Some(anim) = self.detail_collapsible_anim.get(key) {
            anim.value(now, reduced_motion).clamp(0.0, 1.0)
        } else if self.is_collapsible_open(key, default_open) {
            1.0
        } else {
            0.0
        }
    }

    pub fn toggle_collapsible(
        &mut self,
        key: String,
        default_open: bool,
        now: Instant,
        reduced_motion: bool,
    ) {
        let was_open = self.is_collapsible_open(&key, default_open);
        let next_open = !was_open;
        self.detail_collapsible_open.insert(key.clone(), next_open);
        let anim = self
            .detail_collapsible_anim
            .entry(key)
            .or_insert_with(|| ScalarTransition::new(if was_open { 1.0 } else { 0.0 }));
        anim.set_target(
            if next_open { 1.0 } else { 0.0 },
            MOTION_NORMAL,
            MotionCurve::MotionOut,
            now,
            reduced_motion,
        );
    }

    pub fn advance_motion(
        &mut self,
        now: Instant,
        reduced_motion: bool,
        show_detail: bool,
    ) -> bool {
        let mut active = self.drawer_presence.advance(now, reduced_motion);
        if !show_detail {
            return active;
        }
        active |= self.detail_dialog_presence.advance(now, reduced_motion);
        active |= self.lightbox_presence.advance(now, reduced_motion);
        for anim in self.detail_collapsible_anim.values_mut() {
            active |= anim.advance(now, reduced_motion);
        }
        active
    }

    pub fn has_pending_motion(
        &self,
        now: Instant,
        reduced_motion: bool,
        show_detail: bool,
    ) -> bool {
        if self.drawer_presence.is_animating(now, reduced_motion) {
            return true;
        }
        if !show_detail {
            return false;
        }
        self.detail_dialog_presence
            .is_animating(now, reduced_motion)
            || self.lightbox_presence.is_animating(now, reduced_motion)
            || self
                .detail_collapsible_anim
                .values()
                .any(|anim| anim.is_active(now, reduced_motion))
    }

    pub fn clear_image_cache(&mut self) {
        self.images.clear();
    }

    pub fn clear_translation_cache(&mut self) {
        for state in self.detail_translations.values_mut() {
            state.translated_html = None;
            state.show_translation = false;
            state.error = None;
            state.unchanged_source_hash = None;
            state.cached_trans_key = None;
            state.cached_trans_blocks.clear();
        }
    }

    pub fn clear_download_marks(&mut self) {
        self.download_marks.clear();
    }

    /// 按 URL 从内存缓存读取已解码图片与原始尺寸；未命中时触发后台磁盘缓存与解码，就绪后自动重绘。
    pub fn request_image_info(
        &mut self,
        url: &str,
        cx: &mut Context<ModStudioApp>,
    ) -> Option<CachedCommunityImage> {
        if let Some(cached) = self.images.get(url) {
            return cached.clone();
        }
        if self.loading_images.contains(url) {
            return None;
        }
        let target_url = url.to_string();
        self.loading_images.insert(target_url.clone());

        cx.spawn(async move |this, cx| {
            let runtime = this.read_with(cx, |_, cx| Session::runtime(cx)).ok();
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

    /// 按 URL 读取已解码的 `RenderImage`（未命中时异步缓存与解码）。
    pub fn request_image(
        &mut self,
        url: &str,
        cx: &mut Context<ModStudioApp>,
    ) -> Option<Arc<RenderImage>> {
        self.request_image_info(url, cx).map(|info| info.image)
    }
}

fn decode_render_image(path: &Path) -> Option<CachedCommunityImage> {
    let decoded = image::open(path).ok()?.to_rgba8();
    let (w, h) = (decoded.width(), decoded.height());
    let mut bgra = decoded.into_raw();
    for pixel in bgra.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let buf = RgbaImage::from_raw(w, h, bgra)?;
    Some(CachedCommunityImage {
        image: Arc::new(RenderImage::new(smallvec![Frame::new(buf)])),
        width: w,
        height: h,
    })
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

        let runtime = Session::runtime(cx);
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

    /// 打开单个 GameBanana 模组详情居中模态弹窗（立刻展示初始标题，同时并发拉取资料、更新日志与第 1 页评论）。
    pub(crate) fn open_gamebanana_detail(
        &mut self,
        initial: GameBananaMod,
        cx: &mut Context<Self>,
    ) {
        let mod_id = initial.id;
        let now = Instant::now();
        self.community.detail_request_gen = self.community.detail_request_gen.wrapping_add(1);
        let request_gen = self.community.detail_request_gen;

        self.community.detail_initial = Some(initial.clone());
        self.community.detail_profile = DetailRequest::Loading;
        self.community.detail_updates = DetailRequest::Loading;
        self.community.detail_comments.clear();
        self.community.detail_comments_next_page = Some(1);
        self.community.detail_comments_loading = false;
        self.community.detail_comments_error = None;
        self.community
            .detail_scroll
            .set_offset(point(px(0.0), px(0.0)));
        self.community.detail_collapsible_open.clear();
        self.community.detail_collapsible_anim.clear();
        self.community.detail_translations.clear();
        self.community.revealed_spoilers.clear();
        self.community.lightbox_original_size = false;
        self.community.lightbox_presence.close(now, true);
        self.community
            .detail_dialog_presence
            .reopen(initial, now, self.reduced_motion);
        cx.notify();

        self.spawn_gamebanana_profile(mod_id, request_gen, cx);
        self.spawn_gamebanana_updates(mod_id, request_gen, cx);
        self.load_next_gamebanana_comments(cx);
    }

    /// 关闭 GameBanana 模组详情弹窗（若灯箱打开也会同步关闭）。
    pub(crate) fn close_gamebanana_detail(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        self.community.detail_initial = None;
        self.community.lightbox_original_size = false;
        self.community
            .lightbox_presence
            .close(now, self.reduced_motion);
        self.community
            .detail_dialog_presence
            .close(now, self.reduced_motion);
        cx.notify();
    }

    fn spawn_gamebanana_profile(&mut self, mod_id: u64, request_gen: u64, cx: &mut Context<Self>) {
        let runtime = Session::runtime(cx);
        cx.spawn(async move |this, cx| {
            let result = runtime.spawn(async move { get_mod(mod_id).await }).await;
            let _ = this.update(cx, |view, cx| {
                if view.community.detail_request_gen != request_gen {
                    return;
                }
                match result {
                    Ok(Ok(detail)) => {
                        view.community.detail_profile = DetailRequest::Ready(detail);
                    }
                    Ok(Err(error)) => {
                        let msg = format!("{error:#}");
                        AppLogger::global().warning(format!("加载模组详情失败：{msg}"));
                        view.community.detail_profile = DetailRequest::Error(msg);
                    }
                    Err(error) => {
                        view.community.detail_profile =
                            DetailRequest::Error(format!("详情任务异常：{error}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn retry_gamebanana_profile(&mut self, cx: &mut Context<Self>) {
        let Some(mod_id) = self.community.detail_initial.as_ref().map(|m| m.id) else {
            return;
        };
        let request_gen = self.community.detail_request_gen;
        self.community.detail_profile = DetailRequest::Loading;
        cx.notify();
        self.spawn_gamebanana_profile(mod_id, request_gen, cx);
    }

    fn spawn_gamebanana_updates(&mut self, mod_id: u64, request_gen: u64, cx: &mut Context<Self>) {
        let runtime = Session::runtime(cx);
        cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(async move { get_mod_updates(mod_id).await })
                .await;
            let _ = this.update(cx, |view, cx| {
                if view.community.detail_request_gen != request_gen {
                    return;
                }
                match result {
                    Ok(Ok(updates)) => {
                        view.community.detail_updates = DetailRequest::Ready(updates);
                    }
                    Ok(Err(error)) => {
                        let msg = format!("{error:#}");
                        AppLogger::global().warning(format!("加载模组更新信息失败：{msg}"));
                        view.community.detail_updates = DetailRequest::Error(msg);
                    }
                    Err(error) => {
                        view.community.detail_updates =
                            DetailRequest::Error(format!("更新信息任务异常：{error}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn retry_gamebanana_updates(&mut self, cx: &mut Context<Self>) {
        let Some(mod_id) = self.community.detail_initial.as_ref().map(|m| m.id) else {
            return;
        };
        let request_gen = self.community.detail_request_gen;
        self.community.detail_updates = DetailRequest::Loading;
        cx.notify();
        self.spawn_gamebanana_updates(mod_id, request_gen, cx);
    }

    /// 加载下一页模组评论（按 ID 去重合并，防止重复追加）。
    pub(crate) fn load_next_gamebanana_comments(&mut self, cx: &mut Context<Self>) {
        if self.community.detail_comments_loading {
            return;
        }
        let Some(next_page) = self.community.detail_comments_next_page else {
            return;
        };
        let Some(mod_id) = self.community.detail_initial.as_ref().map(|m| m.id) else {
            return;
        };
        let request_gen = self.community.detail_request_gen;
        self.community.detail_comments_loading = true;
        self.community.detail_comments_error = None;
        cx.notify();

        let runtime = Session::runtime(cx);
        cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(async move { get_mod_comments(mod_id, next_page).await })
                .await;
            let _ = this.update(cx, |view, cx| {
                if view.community.detail_request_gen != request_gen {
                    return;
                }
                view.community.detail_comments_loading = false;
                match result {
                    Ok(Ok(page_res)) => {
                        let existing_ids: HashSet<String> = view
                            .community
                            .detail_comments
                            .iter()
                            .map(|c| c.id.clone())
                            .collect();
                        for comment in page_res.comments {
                            if !existing_ids.contains(&comment.id) {
                                view.community.detail_comments.push(comment);
                            }
                        }
                        view.community.detail_comments_next_page = page_res.next_page;
                        view.community.detail_comments_error = None;
                    }
                    Ok(Err(error)) => {
                        let msg = format!("{error:#}");
                        AppLogger::global().warning(format!("加载模组评论失败：{msg}"));
                        view.community.detail_comments_error = Some(msg);
                    }
                    Err(error) => {
                        view.community.detail_comments_error =
                            Some(format!("评论任务异常：{error}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn retry_gamebanana_comments(&mut self, cx: &mut Context<Self>) {
        self.community.detail_comments_error = None;
        self.load_next_gamebanana_comments(cx);
    }

    /// 滚动详情区接近底部（剩余不足 240px）时自动触发下一页评论加载。
    pub(crate) fn maybe_load_next_gamebanana_comments(&mut self, cx: &mut Context<Self>) {
        if self.community.detail_comments_loading
            || self.community.detail_comments_error.is_some()
            || self.community.detail_comments_next_page.is_none()
        {
            return;
        }
        let max_y = f32::from(self.community.detail_scroll.max_offset().y);
        let scrolled_y = -f32::from(self.community.detail_scroll.offset().y);
        if max_y - scrolled_y <= 240.0 {
            self.load_next_gamebanana_comments(cx);
        }
    }

    /// 切换指定区块的译文／原文展示；若尚未翻译则异步请求有道大模型翻译（与原版 `GameBananaTranslation` 1:1 一致）。
    pub(crate) fn toggle_or_translate_section(
        &mut self,
        mod_id: u64,
        section_key: String,
        updated_at: u64,
        source_html: String,
        cx: &mut Context<Self>,
    ) {
        let source_hash = hash_html(&source_html);
        let entry = self
            .community
            .detail_translations
            .entry(section_key.clone())
            .or_default();
        if entry.loading {
            return;
        }
        if entry.translated_html.is_some() {
            entry.show_translation = !entry.show_translation;
            cx.notify();
            return;
        }

        let bypass_cache = entry.unchanged_source_hash == Some(source_hash);
        entry.loading = true;
        entry.error = None;
        cx.notify();

        let request_gen = self.community.detail_request_gen;
        let source_norm = extract_translatable_text(&source_html);
        let runtime = Session::runtime(cx);
        let section_for_req = section_key.clone();
        cx.spawn(async move |this, cx| {
            let res = runtime
                .spawn(async move {
                    translate_section(
                        mod_id,
                        &section_for_req,
                        &source_html,
                        updated_at,
                        bypass_cache,
                    )
                    .await
                })
                .await;
            let _ = this.update(cx, |view, cx| {
                if view.community.detail_request_gen != request_gen {
                    return;
                }
                let entry = view
                    .community
                    .detail_translations
                    .entry(section_key)
                    .or_default();
                entry.loading = false;
                match res {
                    Ok(Ok(translated)) => {
                        let translated_norm = extract_translatable_text(&translated);
                        if translated_norm.is_empty() || translated_norm == source_norm {
                            entry.unchanged_source_hash = Some(source_hash);
                            entry.error = Some("译文没有改变正文，请重试翻译。".to_string());
                        } else {
                            entry.unchanged_source_hash = None;
                            entry.translated_html = Some(translated);
                            entry.show_translation = true;
                            entry.error = None;
                            entry.cached_trans_key = None;
                        }
                    }
                    Ok(Err(error)) => {
                        let msg = format!("{error:#}");
                        AppLogger::global().warning(format!("翻译模组内容失败：{msg}"));
                        entry.error = Some(msg);
                    }
                    Err(error) => {
                        entry.error = Some(format!("翻译任务异常：{error}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// 打开截图预览灯箱（默认“适应窗口”模式）。
    pub(crate) fn open_gamebanana_lightbox(&mut self, index: usize, cx: &mut Context<Self>) {
        self.community.lightbox_original_size = false;
        self.community
            .lightbox_presence
            .reopen(index, Instant::now(), self.reduced_motion);
        cx.notify();
    }

    /// 关闭截图预览灯箱（不关闭底层的模组详情弹窗）。
    pub(crate) fn close_gamebanana_lightbox(&mut self, cx: &mut Context<Self>) {
        self.community.lightbox_original_size = false;
        self.community
            .lightbox_presence
            .close(Instant::now(), self.reduced_motion);
        cx.notify();
    }

    /// 在截图灯箱中向前或向后翻页并重置为“适应窗口”模式。
    pub(crate) fn step_gamebanana_lightbox(&mut self, delta: isize, cx: &mut Context<Self>) {
        let DetailRequest::Ready(detail) = &self.community.detail_profile else {
            return;
        };
        let total = detail.screenshots.len();
        if total < 2 {
            return;
        }
        let Some(&current) = self.community.lightbox_presence.value() else {
            return;
        };
        let next = ((current as isize + delta).rem_euclid(total as isize)) as usize;
        self.community.lightbox_original_size = false;
        if let Some(slot) = self.community.lightbox_presence.active_mut() {
            *slot = next;
        }
        cx.notify();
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
            let auto_install = Session::config(cx).gamebanana_install_after_download;
            self.open_modal_with_text(
                ActiveModal::CommunityDownload {
                    source: DownloadSource::AyakaMods,
                    mod_id: None,
                    file_id: None,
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
        mod_id: Option<u64>,
        file_id: Option<String>,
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

        let runtime = Session::runtime(cx);
        let (tx, mut rx) =
            mpsc::unbounded_channel::<(DownloadTaskStatus, u64, Option<u64>, String, bool)>();

        let id_for_ui = task_id.clone();
        let name_for_log = clean_name.clone();
        let mark_info = if source == DownloadSource::GameBanana {
            mod_id.zip(file_id)
        } else {
            None
        };
        let mark_info_for_ui = mark_info.clone();

        runtime.spawn(async move {
            let _ = tx.send((
                DownloadTaskStatus::Downloading,
                0,
                size_bytes,
                "正在下载压缩包……".to_string(),
                false,
            ));

            let dl_res = download_file_streaming(&download_url, &download_path, |got, total| {
                let _ = tx.send((
                    DownloadTaskStatus::Downloading,
                    got,
                    total.or(size_bytes),
                    "正在下载压缩包……".to_string(),
                    false,
                ));
            })
            .await;

            if let Err(error) = dl_res {
                let msg = format!("下载失败：{error:#}");
                AppLogger::global().error(format!("[{}] {name_for_log} {msg}", source.label()));
                let _ = tx.send((DownloadTaskStatus::Failed, 0, size_bytes, msg, false));
                return;
            }

            let _ = tx.send((
                DownloadTaskStatus::Importing,
                size_bytes.unwrap_or(0),
                size_bytes,
                "下载完成，正在解压并导入模组库……".to_string(),
                false,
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
                        false,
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
                        false,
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
            let mark_recorded = if matches!(status, DownloadTaskStatus::Completed)
                && let Some((mid, fid)) = mark_info
            {
                tokio::task::spawn_blocking(move || record_download_mark(mid, &fid))
                    .await
                    .ok()
                    .and_then(Result::ok)
                    .is_some()
            } else {
                false
            };
            if matches!(status, DownloadTaskStatus::Partial) {
                AppLogger::global().warning(&message);
            } else {
                AppLogger::global().info(&message);
            }
            let _ = tx.send((
                status,
                size_bytes.unwrap_or(0),
                size_bytes,
                message,
                mark_recorded,
            ));
        });

        cx.spawn(async move |this, cx| {
            while let Some((status, downloaded, total, message, mark_recorded)) = rx.recv().await {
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
                    if mark_recorded && let Some((mid, fid)) = &mark_info_for_ui {
                        view.community.download_marks.insert(*mid, fid.clone());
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

/// 渲染独立 GameBanana 社区页（严格对齐原版：像素字标 ＋ 始终 4 列纵卡网格，详情弹窗与下载抽屉由统一浮层栈挂载）。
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

    let list_view = render_gamebanana_list(app, cx);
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
                .child(list_view),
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

fn render_gamebanana_list(
    app: &mut ModStudioApp,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<> {
    let page = app.community.page;
    let loading = app.community.loading_list;
    let error = app.community.list_error.clone();
    let selected_id = app.community.detail_initial.as_ref().map(|m| m.id);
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
        // 原版固定 4 列纵卡网格（详情改为全窗口居中模态弹窗，不再挤压列表列数）。
        let cols = 4;
        for (row_idx, chunk) in mods.chunks(cols).enumerate() {
            let mut row_el = div().w_full().flex().gap(px(14.0));
            for (col_idx, item) in chunk.iter().enumerate() {
                let idx = row_idx * cols + col_idx;
                let is_selected = selected_id == Some(item.id);
                let thumb = item
                    .preview_url
                    .as_deref()
                    .and_then(|u| app.community.request_image(u, cx));
                let item_for_open = item.clone();

                let cover = match thumb {
                    Some(image) => div()
                        .w_full()
                        .h(px(154.0))
                        .flex_shrink_0()
                        .bg(rgb(0x2f2e2a))
                        .overflow_hidden()
                        .child(img(image).size_full().object_fit(ObjectFit::Cover)),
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
                            this.open_gamebanana_detail(item_for_open.clone(), cx);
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
