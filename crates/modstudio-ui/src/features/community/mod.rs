//! 社区页面共用下载抽屉。GameBanana 浏览记录和详情按首次访问保留。

mod detail;
mod downloads;
mod requests;
mod rich_text;
mod view;

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::Cursor;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

pub(crate) use detail::{
    format_unix_timestamp,
    hash_html,
    render_gamebanana_detail_overlay,
    render_gamebanana_lightbox_overlay,
};
pub(crate) use downloads::{DownloadFile, render_download_drawer};
use gpui::{AppContext as _, Context, Entity, EventEmitter, RenderImage, ScrollHandle, Subscription, Window};
use image::codecs::gif::GifDecoder;
use image::{AnimationDecoder, DynamicImage, Frame, ImageDecoder, RgbaImage};
use modstudio_community::image_cache::{CommunityImage, fetch_image};
use modstudio_community::rich_html::{RichBlock, parse_safe_html};
use modstudio_community::{CommunityDownloadTask, GameBananaComment, GameBananaMod, GameBananaUpdate};
use modstudio_ui_kit::form::{InputEvent, InputState};
use modstudio_ui_kit::motion::{InteractionMotionBank, InteractionSample, PresenceTransition, ScalarTransition};
use modstudio_ui_kit::theme::ThemeManager;
pub(crate) use requests::GameBananaAccount;
use requests::{PendingRead, ReadKey};
pub(crate) use rich_text::{RichImageState, RichTextHost, render_rich_blocks};
use smallvec::{SmallVec, smallvec};
use tokio::sync::mpsc;
pub(crate) use view::{render_ayakamods_page, render_card_menu};

use crate::app::AppPage;
use crate::assets::BrandImages;
use crate::integrations::webview::InterceptedDownload;

pub(crate) enum CommunityEvent {
    Like(u64),
    CopyToClipboard(String, &'static str),
    PendingDownload,
    Updates(crate::app::updates::UpdateAction),
    ProfileLoaded(Rc<GameBananaMod>),
    ConfirmDownload(DownloadFile, String),
    Imported,
}
impl EventEmitter<CommunityEvent> for CommunityPage {}

impl modstudio_ui_kit::motion::InteractionHost for CommunityPage {
    fn interactions(&mut self) -> &mut InteractionMotionBank {
        &mut self.interactions
    }
}

/// 详情页独立异步数据请求状态（1:1 对齐原版 `DetailRequest<T>`）。
#[derive(Debug, Clone)]
pub enum DetailRequest<T> {
    Loading,
    Error(String),
    Ready(Rc<T>),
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
    pub cached_orig_blocks: Rc<[RichBlock]>,
    pub cached_trans_key: Option<(usize, u64)>,
    pub cached_trans_blocks: Rc<[RichBlock]>,
}

impl SectionTranslationState {
    pub(crate) fn blocks(&mut self, source_html: &str) -> Rc<[RichBlock]> {
        if self.show_translation
            && let Some(trans_html) = self.translated_html.as_deref()
        {
            let key = (trans_html.len(), hash_html(trans_html));
            if self.cached_trans_key != Some(key) {
                self.cached_trans_blocks = parse_safe_html(trans_html).into();
                self.cached_trans_key = Some(key);
            }
            return self.cached_trans_blocks.clone();
        }

        let key = (source_html.len(), hash_html(source_html));
        if self.cached_orig_key != Some(key) {
            self.cached_orig_blocks = parse_safe_html(source_html).into();
            self.cached_orig_key = Some(key);
        }
        self.cached_orig_blocks.clone()
    }
}

/// 内存解码后的社区图片与原始像素尺寸（供灯箱原始尺寸展示使用）。
#[derive(Clone)]
pub struct CachedCommunityImage {
    pub image: Arc<RenderImage>,
    pub width: u32,
    pub height: u32,
    pub(crate) is_gif: bool,
}

pub(crate) struct CardMenu {
    pub(crate) id: u64,
    index: usize,
    position: gpui::Point<gpui::Pixels>,
    pub(crate) files_anchor: Option<gpui::Bounds<gpui::Pixels>>,
}

pub(crate) struct CommunityPage {
    visible: Option<AppPage>,
    brand_images: BrandImages,
    interactions: InteractionMotionBank,
    frame_now: Instant,
    entry_progress: f32,
    _search_events: Subscription,
    pub search_input: Entity<InputState>,
    next_page: Option<u32>,
    pub mods: Vec<GameBananaMod>,
    pub loaded_once: bool,
    pub loading_list: bool,
    pub list_error: Option<String>,
    pub download_marks: HashMap<u64, String>,
    view_marks: HashMap<u64, u64>,
    pub detail_profile: DetailRequest<GameBananaMod>,
    pub detail_updates: DetailRequest<Vec<GameBananaUpdate>>,
    pub detail_comments: Rc<Vec<GameBananaComment>>,
    pub detail_comments_next_page: Option<u32>,
    pub detail_comments_loading: bool,
    pub detail_comments_error: Option<String>,
    pub detail_scroll: ScrollHandle,
    pub detail_collapsible_open: HashMap<String, bool>,
    pub detail_collapsible_anim: HashMap<String, ScalarTransition>,
    pub detail_translations: HashMap<String, SectionTranslationState>,
    pub revealed_spoilers: HashSet<String>,
    images: HashMap<String, Option<CachedCommunityImage>>,
    pending: HashMap<ReadKey, PendingRead>,
    list_scroll: gpui::UniformListScrollHandle,
    query: Option<gpui::SharedString>,
    matches: Vec<usize>,
    pub(crate) ayaka_download_tx: mpsc::UnboundedSender<InterceptedDownload>,
    pending_ayaka_downloads: VecDeque<InterceptedDownload>,
    pending_reviews: VecDeque<crate::app::updates::Review>,
    pub download_tasks: Vec<CommunityDownloadTask>,
    retry_updates: HashMap<String, DownloadFile>,
    pub(crate) card_menu: PresenceTransition<CardMenu>,
    drawer_presence: PresenceTransition<()>,
    pub detail_dialog_presence: PresenceTransition<GameBananaMod>,
    pub lightbox_presence: PresenceTransition<usize>,
    pub lightbox_original_size: bool,
}

impl CommunityPage {
    pub(crate) fn new(
        brand_images: BrandImages,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (ayaka_download_tx, mut ayaka_download_rx) =
            mpsc::unbounded_channel::<InterceptedDownload>();
        cx.spawn(async move |this, cx| {
            while let Some(download) = ayaka_download_rx.recv().await {
                let updated = this.update(cx, |view, cx| {
                    view.pending_ayaka_downloads.push_back(download);
                    cx.emit(CommunityEvent::PendingDownload);
                });
                if updated.is_err() {
                    break;
                }
            }
        })
        .detach();
        let search_input = cx.new(|cx| InputState::new(window, cx).placeholder("搜索模组或作者"));
        let search_events = cx.subscribe(&search_input, |page, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) && page.visible == Some(AppPage::GameBanana) {
                cx.notify();
            }
        });
        let motion = ThemeManager::current(cx).motion;
        let mut page = Self {
            visible: None,
            brand_images,
            interactions: InteractionMotionBank::default(),
            frame_now: cx.background_executor().now(),
            entry_progress: 1.,
            _search_events: search_events,
            search_input,
            next_page: None,
            mods: Vec::new(),
            loaded_once: false,
            loading_list: false,
            list_error: None,
            download_marks: HashMap::new(),
            view_marks: HashMap::new(),
            detail_profile: DetailRequest::Loading,
            detail_updates: DetailRequest::Loading,
            detail_comments: Rc::default(),
            detail_comments_next_page: None,
            detail_comments_loading: false,
            detail_comments_error: None,
            detail_scroll: ScrollHandle::new(),
            detail_collapsible_open: HashMap::new(),
            detail_collapsible_anim: HashMap::new(),
            detail_translations: HashMap::new(),
            revealed_spoilers: HashSet::new(),
            images: HashMap::new(),
            pending: HashMap::new(),
            list_scroll: gpui::UniformListScrollHandle::new(),
            query: None,
            matches: Vec::new(),
            ayaka_download_tx,
            pending_ayaka_downloads: VecDeque::new(),
            pending_reviews: VecDeque::new(),
            download_tasks: Vec::new(),
            retry_updates: HashMap::new(),
            card_menu: PresenceTransition::new(motion.popover),
            drawer_presence: PresenceTransition::new(motion.drawer),
            detail_dialog_presence: PresenceTransition::new(motion.dialog),
            lightbox_presence: PresenceTransition::new(motion.dialog),
            lightbox_original_size: false,
        };
        page.load_marks(cx);
        page
    }

    fn filter_list(&mut self, cx: &gpui::App) {
        let value = self.search_input.read(cx).value();
        if self.query.as_ref() == Some(&value) {
            return;
        }
        self.query = Some(value);
        self.matches.clear();
        self.filter_from(0);
        self.list_scroll.scroll_to_item_strict(0, gpui::ScrollStrategy::Top);
    }

    fn filter_from(&mut self, start: usize) {
        let Some(value) = &self.query else {
            return;
        };
        let query = value.trim().to_lowercase();
        self.matches
            .extend((start..self.mods.len()).filter(|&index| {
                let item = &self.mods[index];
                query.is_empty()
                    || item.name.to_lowercase().contains(&query)
                    || item.authors.to_lowercase().contains(&query)
            }));
    }

    pub(crate) fn show(&mut self, route: AppPage, cx: &mut Context<Self>) {
        self.visible = Some(route);
        if route == AppPage::GameBanana {
            self.sync_account(false, cx);
            if !self.loaded_once && !cfg!(test) && std::env::var_os("MODSTUDIO_SMOKE_OFFLINE").is_none() {
                self.load_gamebanana_page(1, cx);
            }
            cx.notify();
        }
    }

    pub(crate) fn hide(&mut self) {
        self.card_menu.dismiss();
        if !self.drawer_presence.is_open() {
            self.drawer_presence.dismiss();
        }
        if self.visible == Some(AppPage::GameBanana) {
            if self.detail_dialog_presence.is_mounted() && !self.detail_dialog_presence.is_open() {
                self.detail_dialog_presence.dismiss();
                self.reset_detail_content();
            }
            if !self.lightbox_presence.is_open() {
                self.lightbox_presence.dismiss();
            }
        }
        self.visible = None;
        self.pending
            .retain(|key, _| !matches!(key, ReadKey::Image(_) | ReadKey::Account));
        self.interactions = InteractionMotionBank::default();
    }

    fn interaction_sample(&self, key: &str) -> InteractionSample {
        self.interactions.sample(key, self.frame_now)
    }

    pub fn is_drawer_open(&self) -> bool {
        self.drawer_presence.is_open()
    }

    pub fn is_drawer_mounted(&self) -> bool {
        self.drawer_presence.is_mounted()
    }

    pub fn open_drawer(&mut self, now: Instant) {
        self.drawer_presence.open((), now);
    }

    pub fn close_drawer(&mut self, now: Instant) {
        self.drawer_presence.close(now);
    }

    pub fn toggle_drawer(&mut self, now: Instant) {
        if self.drawer_presence.is_open() {
            self.drawer_presence.close(now);
        } else {
            self.drawer_presence.open((), now);
        }
    }

    pub fn is_detail_open(&self) -> bool {
        self.detail_dialog_presence.is_open()
    }

    fn detail_id(&self) -> Option<u64> {
        self.detail_dialog_presence
            .value()
            .filter(|_| self.is_detail_open())
            .map(|item| item.id)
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

    pub fn collapsible_progress(&self, key: &str, default_open: bool, now: Instant) -> f32 {
        if let Some(anim) = self.detail_collapsible_anim.get(key) {
            anim.value(now).clamp(0.0, 1.0)
        } else if self.is_collapsible_open(key, default_open) {
            1.0
        } else {
            0.0
        }
    }

    pub fn toggle_collapsible(&mut self, key: String, default_open: bool, cx: &gpui::App) {
        let now = cx.background_executor().now();
        let was_open = self.is_collapsible_open(&key, default_open);
        let next_open = !was_open;
        self.detail_collapsible_open.insert(key.clone(), next_open);
        let anim = self
            .detail_collapsible_anim
            .entry(key)
            .or_insert_with(|| ScalarTransition::new(if was_open { 1.0 } else { 0.0 }));
        anim.set_target(
            if next_open { 1.0 } else { 0.0 },
            ThemeManager::current(cx).motion.slide,
            now,
        );
    }

    pub fn advance_motion(&mut self, now: Instant, entry_progress: f32) -> bool {
        self.frame_now = now;
        self.entry_progress = entry_progress;
        let show_detail = self.visible == Some(AppPage::GameBanana);
        let mut active = self.drawer_presence.advance(now);
        if !show_detail {
            return active;
        }
        active |= self.card_menu.advance(now);
        active |= self.interactions.advance(now);
        let mounted = self.is_detail_mounted();
        active |= self.detail_dialog_presence.advance(now);
        if mounted && !self.is_detail_mounted() {
            self.reset_detail_content();
        }
        active |= self.lightbox_presence.advance(now);
        for anim in self.detail_collapsible_anim.values_mut() {
            active |= anim.advance(now);
        }
        active
    }

    pub fn has_pending_motion(&self, now: Instant, show_detail: bool) -> bool {
        if self.drawer_presence.is_animating(now) {
            return true;
        }
        if !show_detail {
            return false;
        }
        self.card_menu.is_animating(now)
            || self.interactions.is_active(now)
            || self.detail_dialog_presence.is_animating(now)
            || self.lightbox_presence.is_animating(now)
            || self
                .detail_collapsible_anim
                .values()
                .any(|anim| anim.is_active(now))
    }

    pub fn clear_image_cache(&mut self) {
        self.pending
            .retain(|key, _| !matches!(key, ReadKey::Image(_)));
        self.images.clear();
    }

    pub fn clear_translation_cache(&mut self) {
        self.pending
            .retain(|key, _| !matches!(key, ReadKey::Translation(_)));
        for state in self.detail_translations.values_mut() {
            state.loading = false;
            state.translated_html = None;
            state.show_translation = false;
            state.error = None;
            state.unchanged_source_hash = None;
            state.cached_trans_key = None;
            state.cached_trans_blocks = Rc::default();
        }
    }

    pub fn clear_download_marks(&mut self) {
        self.pending.remove(&ReadKey::Marks);
        self.download_marks.clear();
    }

    /// 按 URL 从内存缓存读取已解码图片与原始尺寸；未命中时触发后台磁盘缓存与解码，就绪后自动重绘。
    pub fn request_image_info(
        &mut self,
        url: &str,
        cx: &mut Context<CommunityPage>,
    ) -> Option<CachedCommunityImage> {
        if let Some(cached) = self.images.get(url) {
            return cached.clone();
        }
        if self.visible == Some(AppPage::GameBanana)
            && !url.is_empty()
            && !cfg!(test)
            && std::env::var_os("MODSTUDIO_SMOKE_OFFLINE").is_none()
            && (!self.is_detail_mounted() || self.is_detail_open())
        {
            self.load_image(url, cx);
        }
        None
    }

    /// 按 URL 读取已解码的 `RenderImage`（未命中时异步缓存与解码）。
    pub fn request_image(
        &mut self,
        url: &str,
        cx: &mut Context<CommunityPage>,
    ) -> Option<Arc<RenderImage>> {
        self.request_image_info(url, cx).map(|info| info.image)
    }
}

impl RichTextHost for CommunityPage {
    fn rich_image(&mut self, url: &str, cx: &mut Context<Self>) -> RichImageState {
        if let Some(image) = self.request_image(url, cx) {
            RichImageState::Ready(image)
        } else if matches!(self.images.get(url), Some(None)) {
            RichImageState::Failed
        } else {
            RichImageState::Loading
        }
    }

    fn is_spoiler_revealed(&self, key: &str) -> bool {
        self.revealed_spoilers.contains(key)
    }

    fn toggle_spoiler(&mut self, key: String, cx: &mut Context<Self>) {
        if !self.revealed_spoilers.remove(&key) {
            self.revealed_spoilers.insert(key);
        }
        cx.notify();
    }
}

pub(crate) async fn load_community_image(url: String) -> anyhow::Result<Option<CachedCommunityImage>> {
    match fetch_image(&url).await? {
        CommunityImage::Cached(path) => Ok(tokio::task::spawn_blocking(move || decode_render_image(&path)).await?),
        CommunityImage::Gif(bytes) => {
            // 取消请求会丢弃接收端，让阻塞线程及时停止解码并释放已生成的帧。
            let (tx, rx) = tokio::sync::oneshot::channel();
            tokio::task::spawn_blocking(move || {
                let image = decode_gif(&bytes, || tx.is_closed());
                let _ = tx.send(image);
            });
            Ok(rx.await?)
        },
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
        is_gif: false,
    })
}

const ARTICLE_IMAGE_HEIGHT: u32 = 460;

fn decode_gif(bytes: &[u8], cancelled: impl Fn() -> bool) -> Option<CachedCommunityImage> {
    let decoder = GifDecoder::new(Cursor::new(bytes)).ok()?;
    let (width, height) = decoder.dimensions();
    let mut frames = SmallVec::<[Frame; 1]>::new();
    for frame in decoder.into_frames() {
        if cancelled() {
            return None;
        }
        let frame = frame.ok()?;
        let delay = frame.delay();
        let mut pixels = frame.into_buffer();
        if width > ARTICLE_IMAGE_HEIGHT * 2 || height > ARTICLE_IMAGE_HEIGHT {
            pixels = DynamicImage::ImageRgba8(pixels)
                .thumbnail(ARTICLE_IMAGE_HEIGHT * 2, ARTICLE_IMAGE_HEIGHT)
                .into_rgba8();
        }
        for pixel in pixels.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        frames.push(Frame::from_parts(pixels, 0, 0, delay));
    }
    if frames.is_empty() {
        return None;
    }
    Some(CachedCommunityImage {
        image: Arc::new(RenderImage::new(frames)),
        width,
        height,
        is_gif: true,
    })
}

#[cfg(test)]
#[path = "../../tests/features/community/mod.rs"]
mod tests;
