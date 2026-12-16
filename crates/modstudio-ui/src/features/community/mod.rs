//! 社区页面共用下载抽屉。GameBanana 浏览记录和详情按首次访问保留。

mod detail;
mod downloads;
mod requests;
mod rich_text;
mod view;

pub(crate) use detail::{render_gamebanana_detail_overlay, render_gamebanana_lightbox_overlay};
pub(crate) use downloads::render_download_drawer;
pub(crate) use view::render_ayakamods_page;

use crate::app::{AppPage, modals::ActiveModal};
use crate::assets::BrandImages;
use crate::hosted_webview::InterceptedDownload;
use crate::motion::{
    InteractionMotionBank, InteractionSample, MOTION_DIALOG_IN, MOTION_DRAWER_IN,
    MOTION_DRAWER_OUT, MOTION_EXIT, MOTION_NORMAL, MotionCurve, PresenceTransition,
    ScalarTransition,
};
use gpui::{
    AppContext as _, Context, Entity, EventEmitter, RenderImage, ScrollHandle, Subscription, Window,
};
use image::{Frame, RgbaImage};
use modstudio_community::rich_html::RichBlock;
use modstudio_community::{
    CommunityDownloadTask, GameBananaComment, GameBananaMod, GameBananaUpdate,
};
use modstudio_ui_kit::form::{InputEvent, InputState};
use requests::{PendingRead, ReadKey};
use smallvec::smallvec;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::mpsc;

pub(crate) enum CommunityEvent {
    PendingDownload,
    ConfirmDownload(Box<ActiveModal>, String),
    Imported,
}
impl EventEmitter<CommunityEvent> for CommunityPage {}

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

/// 内存解码后的社区图片与原始像素尺寸（供灯箱原始尺寸展示使用）。
#[derive(Clone)]
pub struct CachedCommunityImage {
    pub image: Arc<RenderImage>,
    pub width: u32,
    pub height: u32,
}

pub(crate) struct CommunityPage {
    visible: Option<AppPage>,
    brand_images: BrandImages,
    interactions: InteractionMotionBank,
    frame_now: Instant,
    reduced_motion: bool,
    entry_progress: f32,
    _search_events: Subscription,
    pub search_input: Entity<InputState>,
    pub page: u32,
    pub mods: Vec<GameBananaMod>,
    pub loaded_once: bool,
    pub loading_list: bool,
    pub list_error: Option<String>,
    pub download_marks: HashMap<u64, String>,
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
    pub download_tasks: Vec<CommunityDownloadTask>,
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
        let mut page = Self {
            visible: None,
            brand_images,
            interactions: InteractionMotionBank::default(),
            frame_now: Instant::now(),
            reduced_motion: false,
            entry_progress: 1.,
            _search_events: search_events,
            search_input,
            page: 1,
            mods: Vec::new(),
            loaded_once: false,
            loading_list: false,
            list_error: None,
            download_marks: HashMap::new(),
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
        };
        page.load_marks(cx);
        page
    }

    fn filter_list(&mut self, cx: &gpui::App) {
        let value = self.search_input.read(cx).value();
        if self.query.as_ref() == Some(&value) {
            return;
        }
        let query = value.trim().to_lowercase();
        self.query = Some(value);
        self.matches.clear();
        self.matches.extend(
            self.mods
                .iter()
                .enumerate()
                .filter(|(_, item)| {
                    query.is_empty()
                        || item.name.to_lowercase().contains(&query)
                        || item.authors.to_lowercase().contains(&query)
                })
                .map(|(index, _)| index),
        );
        self.list_scroll
            .scroll_to_item_strict(0, gpui::ScrollStrategy::Top);
    }

    pub(crate) fn show(&mut self, route: AppPage, cx: &mut Context<Self>) {
        self.visible = Some(route);
        if route == AppPage::GameBanana
            && !self.loaded_once
            && !cfg!(test)
            && std::env::var_os("MODSTUDIO_SMOKE_OFFLINE").is_none()
        {
            self.load_gamebanana_page(1, cx);
        }
    }

    pub(crate) fn hide(&mut self) {
        if self.visible == Some(AppPage::GameBanana) {
            self.advance_motion(Instant::now(), true, 1.);
        }
        self.visible = None;
        self.pending
            .retain(|key, _| !matches!(key, ReadKey::Image(_)));
        self.interactions = InteractionMotionBank::default();
    }

    fn interaction_sample(&self, key: &str) -> InteractionSample {
        self.interactions
            .sample(key, self.frame_now, self.reduced_motion)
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
        entry_progress: f32,
    ) -> bool {
        self.frame_now = now;
        self.reduced_motion = reduced_motion;
        self.entry_progress = entry_progress;
        let show_detail = self.visible == Some(AppPage::GameBanana);
        let mut active = self.drawer_presence.advance(now, reduced_motion);
        if !show_detail {
            return active;
        }
        active |= self.interactions.advance(now, reduced_motion);
        let mounted = self.is_detail_mounted();
        active |= self.detail_dialog_presence.advance(now, reduced_motion);
        if mounted && !self.is_detail_mounted() {
            self.reset_detail_content();
        }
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
        self.interactions.is_active(now, reduced_motion)
            || self
                .detail_dialog_presence
                .is_animating(now, reduced_motion)
            || self.lightbox_presence.is_animating(now, reduced_motion)
            || self
                .detail_collapsible_anim
                .values()
                .any(|anim| anim.is_active(now, reduced_motion))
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
