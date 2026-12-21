#[cfg(test)]
#[path = "../../tests/features/community/requests.rs"]
mod tests;

use std::collections::HashSet;
use std::rc::Rc;

use gpui::{Context, point, px};
use modstudio_community::gamebanana::{get_mod, get_mod_comments, get_mod_updates, list_liked_mods, list_mods};
use modstudio_community::image_cache::{CommunityImage, fetch_image};
use modstudio_community::rich_html::extract_translatable_text;
use modstudio_community::translation_cache::translate_section;
use modstudio_community::view_marks::{load_view_marks, record_view};
use modstudio_community::{GameBananaAuthor, GameBananaMod};
use modstudio_core::logger::AppLogger;

use super::detail::hash_html;
use super::{CommunityPage, DetailRequest};
use crate::app::Session;
use crate::integrations::webview::GameBananaAction;

#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) enum ReadKey {
    List,
    Account,
    Profile,
    Updates,
    Comments,
    Translation(String),
    Image(String),
    Marks,
    ViewMarks,
}

#[derive(Default)]
pub(crate) struct GameBananaAccount {
    pub(crate) username: String,
    pub(crate) member_id: Option<u64>,
    pub(crate) pending: Option<GameBananaAction>,
    pub(crate) checked: bool,
    liked: HashSet<u64>,
    sync: Option<LikesSync>,
}

struct LikesSync {
    next_page: u32,
    ids:       HashSet<u64>,
    removed:   HashSet<u64>,
}

impl GameBananaAccount {
    pub(crate) fn sign_in(&mut self, member: u64, username: String) {
        *self = Self {
            username,
            member_id: Some(member),
            checked: true,
            ..Default::default()
        };
        self.refresh();
    }

    fn refresh(&mut self) {
        if let Some(sync) = self.sync.take() {
            self.liked.extend(sync.ids);
        }
        self.sync = self.member_id.map(|_| LikesSync {
            next_page: 1,
            ids:       HashSet::new(),
            removed:   HashSet::new(),
        });
    }

    fn append(&mut self, ids: Vec<u64>, next: Option<u32>) {
        let Some(sync) = &mut self.sync else {
            return;
        };
        sync.ids.extend(ids.into_iter().filter(|id| !sync.removed.contains(id)));
        // 刷新时立即显示新增点赞，等最后一页成功后再移除已取消的点赞。
        if let Some(next) = next {
            sync.next_page = next;
        } else {
            self.liked = std::mem::take(&mut sync.ids);
            self.sync = None;
        }
    }

    pub(crate) fn set_liked(&mut self, id: u64, liked: bool) {
        if liked {
            self.liked.insert(id);
            if let Some(sync) = &mut self.sync {
                sync.removed.remove(&id);
                sync.ids.insert(id);
            }
        } else {
            self.liked.remove(&id);
            if let Some(sync) = &mut self.sync {
                sync.ids.remove(&id);
                sync.removed.insert(id);
            }
        }
    }

    pub(super) fn pending_like(&self, id: u64) -> Option<bool> {
        let GameBananaAction::Like { mod_id, member, liked } = self.pending? else {
            return None;
        };
        (mod_id == id && self.member_id == Some(member)).then_some(liked)
    }

    pub(crate) fn has_liked(&self, id: u64) -> bool {
        self.pending_like(id).unwrap_or_else(|| {
            self.liked.contains(&id) || self.sync.as_ref().is_some_and(|sync| sync.ids.contains(&id))
        })
    }

    pub(super) fn like_count(&self, item: &GameBananaMod) -> u64 {
        match self.pending_like(item.id) {
            Some(true) => item.likes.saturating_add(1),
            Some(false) => item.likes.saturating_sub(1),
            None => item.likes,
        }
    }

    pub(super) fn is_me(&self, author: &GameBananaAuthor) -> bool {
        if let Some(id) = self.member_id
            && author.id != 0
        {
            return id == author.id;
        }
        !self.username.is_empty() && author.name != "未知作者" && self.username.eq_ignore_ascii_case(author.name.trim())
    }
}

pub(super) struct PendingRead {
    worker: tokio::task::AbortHandle,
    _response: gpui::Task<()>,
}

impl Drop for PendingRead {
    fn drop(&mut self) {
        self.worker.abort();
    }
}

impl CommunityPage {
    fn request<T: Send+'static>(
        &mut self,
        key: ReadKey,
        work: impl Future<Output=anyhow::Result<T>>+Send+'static,
        cx: &mut Context<Self>,
        accept: impl FnOnce(&mut Self, anyhow::Result<T>, &mut Context<Self>)+'static,
    ) {
        let job = Session::runtime(cx).spawn(work);
        let worker = job.abort_handle();
        let id = worker.id();
        let target = key.clone();
        let response = cx.spawn(async move |page, cx| {
            let result = job
                .await
                .map_err(anyhow::Error::from)
                .and_then(|result| result);
            let _ = page.update(cx, |page, cx| {
                if page
                    .pending
                    .get(&target)
                    .is_none_or(|pending| pending.worker.id() != id)
                {
                    return;
                }
                page.pending.remove(&target);
                accept(page, result, cx);
                if page.visible == Some(crate::app::AppPage::GameBanana) {
                    cx.notify();
                }
            });
        });
        self.pending.insert(
            key,
            PendingRead {
                worker,
                _response: response,
            },
        );
    }

    pub(crate) fn sync_account(&mut self, refresh: bool, cx: &mut Context<Self>) {
        let account = &mut cx.global_mut::<Session>().gamebanana_account;
        if refresh {
            self.pending.remove(&ReadKey::Account);
            account.refresh();
        }
        let (Some(member), Some(sync)) = (account.member_id, &account.sync) else {
            return;
        };
        if self.pending.contains_key(&ReadKey::Account)
            || cfg!(test)
            || std::env::var_os("MODSTUDIO_SMOKE_OFFLINE").is_some()
        {
            return;
        }
        self.request(
            ReadKey::Account,
            list_liked_mods(member, sync.next_page),
            cx,
            move |page, result, cx| match result {
                Ok((ids, next)) => {
                    let account = &mut cx.global_mut::<Session>().gamebanana_account;
                    if account.member_id != Some(member) {
                        return;
                    }
                    account.append(ids, next);
                    if next.is_some() {
                        page.sync_account(false, cx);
                    }
                },
                Err(error) => AppLogger::global().warning(format!("读取 GameBanana 点赞记录失败：{error:#}")),
            },
        );
    }

    pub(crate) fn update_like_count(&mut self, mod_id: u64, count: u64) {
        if let Some(item) = self.mods.iter_mut().find(|item| item.id == mod_id) {
            item.likes = count;
        }
        if let DetailRequest::Ready(item) = &mut self.detail_profile
            && item.id == mod_id
        {
            Rc::make_mut(item).likes = count;
        }
    }

    pub(super) fn load_marks(&mut self, cx: &mut Context<Self>) {
        if !cfg!(test) {
            let root = Session::config(cx).game.data_dir();
            self.request(
                ReadKey::ViewMarks,
                async move { tokio::task::spawn_blocking(move || load_view_marks(&root)).await? },
                cx,
                |page, result, _| match result {
                    Ok(marks) => page.view_marks = marks,
                    Err(err) => AppLogger::global().warning(format!("加载 GameBanana 浏览记录失败：{err:#}")),
                },
            );
        }
        let root = Session::config(cx).game.data_dir();
        self.request(
            ReadKey::Marks,
            async move {
                Ok(tokio::task::spawn_blocking(move || {
                    modstudio_community::download_marks::load_download_marks(&root)
                })
                .await?)
            },
            cx,
            |page, result, _| match result {
                Ok(marks) => {
                    for (id, file) in marks {
                        page.download_marks.entry(id).or_insert(file);
                    }
                }
                Err(err) => AppLogger::global().warning(format!("读取下载标记失败：{err:#}")),
            },
        );
    }

    pub(super) fn is_unseen(&self, id: u64, revision: u64) -> bool {
        !self.pending.contains_key(&ReadKey::ViewMarks) && self.view_marks.get(&id).is_none_or(|&seen| seen < revision)
    }

    pub(super) fn mark_viewed(&mut self, id: u64, revision: u64, cx: &mut Context<Self>) {
        if !self.is_unseen(id, revision) {
            return;
        }
        self.view_marks.insert(id, revision);
        cx.notify();
        if !cfg!(test) {
            let root = Session::config(cx).game.data_dir();
            Session::runtime(cx).spawn_blocking(move || {
                if let Err(err) = record_view(&root, id, revision) {
                    AppLogger::global().warning(format!("保存 GameBanana 模组 {id} 的浏览记录失败：{err:#}"));
                }
            });
        }
    }

    fn release_gifs(&mut self, cx: &mut Context<Self>) {
        self.images.retain(|_, cached| {
            if let Some(info) = cached
                && info.is_gif
            {
                cx.drop_image(info.image.clone(), None);
                return false;
            }
            true
        });
    }

    fn release_detail(&mut self, keep_images: bool) {
        let covers: HashSet<_> = self
            .mods
            .iter()
            .filter_map(|item| item.preview_url.as_deref())
            .collect();
        self.pending.retain(|key, _| match key {
            ReadKey::List | ReadKey::Account | ReadKey::Marks | ReadKey::ViewMarks => true,
            ReadKey::Image(url) => covers.contains(url.as_str()),
            _ => false,
        });
        if !keep_images {
            self.images.retain(|url, _| covers.contains(url.as_str()));
        }
    }

    pub(super) fn load_image(&mut self, url: &str, cx: &mut Context<Self>) {
        let key = ReadKey::Image(url.to_owned());
        if self.pending.contains_key(&key) {
            return;
        }
        let target = url.to_owned();
        let url = target.clone();
        self.request(
            key,
            async move {
                match fetch_image(&url).await? {
                    CommunityImage::Cached(path) => {
                        Ok(tokio::task::spawn_blocking(move || super::decode_render_image(&path)).await?)
                    },
                    CommunityImage::Gif(bytes) => {
                        // 取消请求会丢弃接收端，让阻塞线程及时停止解码并释放已生成的帧。
                        let (tx, rx) = tokio::sync::oneshot::channel();
                        tokio::task::spawn_blocking(move || {
                            let image = super::decode_gif(&bytes, || tx.is_closed());
                            let _ = tx.send(image);
                        });
                        Ok(rx.await?)
                    },
                }
            },
            cx,
            move |page, result, _| {
                page.images.insert(target, result.ok().flatten());
            },
        );
    }

    pub(crate) fn load_gamebanana_page(&mut self, page: u32, cx: &mut Context<Self>) {
        if self.loading_list {
            return;
        }
        let Some(game_id) = Session::config(cx).game.gamebanana_id else {
            return;
        };
        let target_page = page.max(1);
        self.loading_list = true;
        self.loaded_once = true;
        self.list_error = None;
        self.next_page = Some(target_page);
        cx.notify();
        self.request(
            ReadKey::List,
            list_mods(game_id, target_page),
            cx,
            move |page, result, _| page.finish_list(target_page, result),
        );
    }

    fn finish_list(&mut self, target: u32, result: anyhow::Result<Vec<GameBananaMod>>) {
        self.loading_list = false;
        let mods = match result {
            Ok(mods) => mods,
            Err(error) => {
                let msg = format!("{error:#}");
                AppLogger::global().warning(format!("加载 GameBanana 列表失败：{msg}"));
                self.list_error = Some(msg);
                return;
            }
        };
        if target == 1 {
            self.card_menu.dismiss();
            self.mods.clear();
            self.query = None;
        }
        let start = self.mods.len();
        let mut seen: HashSet<_> = self.mods.iter().map(|item| item.id).collect();
        self.mods
            .extend(mods.into_iter().filter(|item| seen.insert(item.id)));
        self.next_page = if self.mods.len() > start {
            target.checked_add(1)
        } else {
            None
        };
        self.filter_from(start);
        if target == 1 && !self.is_detail_mounted() {
            self.release_detail(false);
        }
    }

    /// 打开单个 GameBanana 模组详情居中模态弹窗（立刻展示初始标题，同时并发拉取资料、更新日志与第 1 页评论）。
    pub(crate) fn open_gamebanana_detail(
        &mut self,
        initial: GameBananaMod,
        cx: &mut Context<Self>,
    ) {
        let now = cx.background_executor().now();
        self.release_gifs(cx);
        self.reset_detail_content();
        self.detail_comments_next_page = Some(1);
        self.lightbox_presence.dismiss();
        self.detail_dialog_presence.reopen(initial, now);
        cx.notify();

        self.retry_gamebanana_profile(cx);
        self.retry_gamebanana_updates(cx);
        self.load_next_gamebanana_comments(cx);
    }

    pub(super) fn reset_detail_content(&mut self) {
        self.release_detail(false);
        self.detail_profile = DetailRequest::Loading;
        self.detail_updates = DetailRequest::Loading;
        self.detail_comments = Rc::default();
        self.detail_comments_next_page = None;
        self.detail_comments_loading = false;
        self.detail_comments_error = None;
        self.detail_scroll.set_offset(point(px(0.0), px(0.0)));
        self.detail_collapsible_open.clear();
        self.detail_collapsible_anim.clear();
        self.detail_translations.clear();
        self.revealed_spoilers.clear();
        self.lightbox_original_size = false;
    }

    /// 关闭 GameBanana 模组详情弹窗（若灯箱打开也会同步关闭）。
    pub(crate) fn close_gamebanana_detail(&mut self, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        self.lightbox_original_size = false;
        self.lightbox_presence.close(now);
        self.detail_dialog_presence.close(now);
        self.release_gifs(cx);
        if self.is_detail_mounted() {
            self.release_detail(true);
        } else {
            self.reset_detail_content();
        }
        cx.notify();
    }

    pub(crate) fn retry_gamebanana_profile(&mut self, cx: &mut Context<Self>) {
        let Some(mod_id) = self.detail_id() else {
            return;
        };
        self.detail_profile = DetailRequest::Loading;
        cx.notify();
        self.request(ReadKey::Profile, get_mod(mod_id), cx, |page, result, cx| {
            page.detail_profile = match result {
                Ok(detail) => {
                    let detail = Rc::new(detail);
                    cx.emit(super::CommunityEvent::ProfileLoaded(detail.clone()));
                    DetailRequest::Ready(detail)
                }
                Err(error) => {
                    AppLogger::global().warning(format!("加载模组详情失败：{error:#}"));
                    DetailRequest::Error(format!("{error:#}"))
                }
            };
        });
    }

    pub(crate) fn retry_gamebanana_updates(&mut self, cx: &mut Context<Self>) {
        let Some(mod_id) = self.detail_id() else {
            return;
        };
        self.detail_updates = DetailRequest::Loading;
        cx.notify();
        self.request(
            ReadKey::Updates,
            get_mod_updates(mod_id),
            cx,
            |page, result, _| {
                page.detail_updates = match result {
                    Ok(updates) => DetailRequest::Ready(Rc::new(updates)),
                    Err(error) => {
                        AppLogger::global().warning(format!("加载模组更新信息失败：{error:#}"));
                        DetailRequest::Error(format!("{error:#}"))
                    }
                };
            },
        );
    }

    pub(crate) fn load_next_gamebanana_comments(&mut self, cx: &mut Context<Self>) {
        if self.detail_comments_loading {
            return;
        }
        let Some(next) = self.detail_comments_next_page else {
            return;
        };
        let Some(mod_id) = self.detail_id() else {
            return;
        };
        self.detail_comments_loading = true;
        self.detail_comments_error = None;
        cx.notify();
        self.request(
            ReadKey::Comments,
            get_mod_comments(mod_id, next),
            cx,
            move |page, result, _| {
                page.detail_comments_loading = false;
                match result {
                    Ok(comments) => {
                        page.append_comments(next, comments);
                    }
                    Err(error) => {
                        AppLogger::global().warning(format!("加载模组评论失败：{error:#}"));
                        page.detail_comments_error = Some(format!("{error:#}"));
                    }
                }
            },
        );
    }

    fn append_comments(
        &mut self,
        next: u32,
        comments: modstudio_community::GameBananaCommentsPage,
    ) {
        let mut ids: HashSet<_> = self.detail_comments.iter().map(|c| c.id.clone()).collect();
        Rc::make_mut(&mut self.detail_comments).extend(
            comments
                .comments
                .into_iter()
                .filter(|c| ids.insert(c.id.clone())),
        );
        self.detail_comments_next_page = comments.next_page.filter(|n| *n > next);
    }

    pub(crate) fn retry_gamebanana_comments(&mut self, cx: &mut Context<Self>) {
        self.detail_comments_error = None;
        self.load_next_gamebanana_comments(cx);
    }

    /// 滚动详情区接近底部（剩余不足 240px）时自动触发下一页评论加载。
    pub(crate) fn maybe_load_next_gamebanana_comments(&mut self, cx: &mut Context<Self>) {
        if self.detail_comments_loading
            || self.detail_comments_error.is_some()
            || self.detail_comments_next_page.is_none()
        {
            return;
        }
        let max_y = f32::from(self.detail_scroll.max_offset().y);
        let scrolled_y = -f32::from(self.detail_scroll.offset().y);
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

        let section_for_req = section_key.clone();
        self.request(
            ReadKey::Translation(section_key.clone()),
            async move {
                let translated = translate_section(
                    mod_id,
                    &section_for_req,
                    &source_html,
                    updated_at,
                    bypass_cache,
                )
                .await?;
                let normalized = extract_translatable_text(&translated);
                Ok((!normalized.is_empty()
                    && normalized != extract_translatable_text(&source_html))
                .then_some(translated))
            },
            cx,
            move |page, result, _| {
                let Some(entry) = page.detail_translations.get_mut(&section_key) else {
                    return;
                };
                entry.loading = false;
                match result {
                    Ok(Some(translated)) => {
                        entry.unchanged_source_hash = None;
                        entry.translated_html = Some(translated);
                        entry.show_translation = true;
                        entry.error = None;
                        entry.cached_trans_key = None;
                    }
                    Ok(None) => {
                        entry.unchanged_source_hash = Some(source_hash);
                        entry.error = Some("译文没有改变正文，请重试翻译。".to_string());
                    }
                    Err(error) => {
                        AppLogger::global().warning(format!("翻译模组内容失败：{error:#}"));
                        entry.error = Some(format!("{error:#}"));
                    }
                }
            },
        );
    }

    /// 打开截图预览灯箱（默认“适应窗口”模式）。
    pub(crate) fn open_gamebanana_lightbox(&mut self, index: usize, cx: &mut Context<Self>) {
        self.lightbox_original_size = false;
        self.lightbox_presence
            .reopen(index, cx.background_executor().now());
        cx.notify();
    }

    /// 关闭截图预览灯箱（不关闭底层的模组详情弹窗）。
    pub(crate) fn close_gamebanana_lightbox(&mut self, cx: &mut Context<Self>) {
        self.lightbox_original_size = false;
        self.lightbox_presence.close(cx.background_executor().now());
        cx.notify();
    }

    /// 在截图灯箱中向前或向后翻页并重置为“适应窗口”模式。
    pub(crate) fn step_gamebanana_lightbox(&mut self, delta: isize, cx: &mut Context<Self>) {
        let DetailRequest::Ready(detail) = &self.detail_profile else {
            return;
        };
        let total = detail.screenshots.len();
        if total < 2 {
            return;
        }
        let Some(&current) = self.lightbox_presence.value() else {
            return;
        };
        let next = ((current as isize + delta).rem_euclid(total as isize)) as usize;
        self.lightbox_original_size = false;
        if let Some(slot) = self.lightbox_presence.active_mut() {
            *slot = next;
        }
        cx.notify();
    }
}
