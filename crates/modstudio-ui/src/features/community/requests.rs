use super::{CommunityPage, DetailRequest, detail::hash_html};
use crate::app::Session;
use gpui::{Context, point, px};
use modstudio_community::GameBananaMod;
use modstudio_community::gamebanana::{get_mod, get_mod_comments, get_mod_updates, list_mods};
use modstudio_community::rich_html::extract_translatable_text;
use modstudio_community::translation_cache::translate_section;
use modstudio_core::logger::AppLogger;
use std::collections::HashSet;
use std::time::Instant;

impl CommunityPage {
    /// 加载指定页的 GameBanana 模组列表。
    pub(crate) fn load_gamebanana_page(&mut self, page: u32, cx: &mut Context<Self>) {
        if self.loading_list {
            return;
        }
        let target_page = page.max(1);
        self.page = target_page;
        self.loading_list = true;
        self.loaded_once = true;
        self.list_error = None;
        cx.notify();

        let runtime = Session::runtime(cx);
        cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(async move { list_mods(target_page).await })
                .await;
            let _ = this.update(cx, |view, cx| {
                view.loading_list = false;
                match result {
                    Ok(Ok(mods)) => {
                        view.mods = mods;
                        view.list_error = None;
                    }
                    Ok(Err(error)) => {
                        let msg = format!("{error:#}");
                        AppLogger::global().warning(format!("加载 GameBanana 列表失败：{msg}"));
                        view.list_error = Some(msg);
                    }
                    Err(error) => {
                        view.list_error = Some(format!("加载任务异常：{error}"));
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
        self.detail_request_gen = self.detail_request_gen.wrapping_add(1);
        let request_gen = self.detail_request_gen;

        self.detail_initial = Some(initial.clone());
        self.reset_detail_content();
        self.detail_comments_next_page = Some(1);
        self.lightbox_presence.close(now, true);
        self.detail_dialog_presence
            .reopen(initial, now, self.reduced_motion);
        cx.notify();

        self.spawn_gamebanana_profile(mod_id, request_gen, cx);
        self.spawn_gamebanana_updates(mod_id, request_gen, cx);
        self.load_next_gamebanana_comments(cx);
    }

    pub(super) fn reset_detail_content(&mut self) {
        self.detail_profile = DetailRequest::Loading;
        self.detail_updates = DetailRequest::Loading;
        self.detail_comments.clear();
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
        let now = Instant::now();
        self.detail_request_gen = self.detail_request_gen.wrapping_add(1);
        self.detail_initial = None;
        self.lightbox_original_size = false;
        self.lightbox_presence.close(now, self.reduced_motion);
        self.detail_dialog_presence.close(now, self.reduced_motion);
        if !self.is_detail_mounted() {
            self.reset_detail_content();
        }
        cx.notify();
    }

    fn spawn_gamebanana_profile(&mut self, mod_id: u64, request_gen: u64, cx: &mut Context<Self>) {
        let runtime = Session::runtime(cx);
        cx.spawn(async move |this, cx| {
            let result = runtime.spawn(async move { get_mod(mod_id).await }).await;
            let _ = this.update(cx, |view, cx| {
                if view.detail_request_gen != request_gen {
                    return;
                }
                match result {
                    Ok(Ok(detail)) => {
                        view.detail_profile = DetailRequest::Ready(detail);
                    }
                    Ok(Err(error)) => {
                        let msg = format!("{error:#}");
                        AppLogger::global().warning(format!("加载模组详情失败：{msg}"));
                        view.detail_profile = DetailRequest::Error(msg);
                    }
                    Err(error) => {
                        view.detail_profile =
                            DetailRequest::Error(format!("详情任务异常：{error}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn retry_gamebanana_profile(&mut self, cx: &mut Context<Self>) {
        let Some(mod_id) = self.detail_initial.as_ref().map(|m| m.id) else {
            return;
        };
        let request_gen = self.detail_request_gen;
        self.detail_profile = DetailRequest::Loading;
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
                if view.detail_request_gen != request_gen {
                    return;
                }
                match result {
                    Ok(Ok(updates)) => {
                        view.detail_updates = DetailRequest::Ready(updates);
                    }
                    Ok(Err(error)) => {
                        let msg = format!("{error:#}");
                        AppLogger::global().warning(format!("加载模组更新信息失败：{msg}"));
                        view.detail_updates = DetailRequest::Error(msg);
                    }
                    Err(error) => {
                        view.detail_updates =
                            DetailRequest::Error(format!("更新信息任务异常：{error}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn retry_gamebanana_updates(&mut self, cx: &mut Context<Self>) {
        let Some(mod_id) = self.detail_initial.as_ref().map(|m| m.id) else {
            return;
        };
        let request_gen = self.detail_request_gen;
        self.detail_updates = DetailRequest::Loading;
        cx.notify();
        self.spawn_gamebanana_updates(mod_id, request_gen, cx);
    }

    /// 加载下一页模组评论（按 ID 去重合并，防止重复追加）。
    pub(crate) fn load_next_gamebanana_comments(&mut self, cx: &mut Context<Self>) {
        if self.detail_comments_loading {
            return;
        }
        let Some(next_page) = self.detail_comments_next_page else {
            return;
        };
        let Some(mod_id) = self.detail_initial.as_ref().map(|m| m.id) else {
            return;
        };
        let request_gen = self.detail_request_gen;
        self.detail_comments_loading = true;
        self.detail_comments_error = None;
        cx.notify();

        let runtime = Session::runtime(cx);
        cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(async move { get_mod_comments(mod_id, next_page).await })
                .await;
            let _ = this.update(cx, |view, cx| {
                if view.detail_request_gen != request_gen {
                    return;
                }
                view.detail_comments_loading = false;
                match result {
                    Ok(Ok(page_res)) => {
                        let existing_ids: HashSet<String> =
                            view.detail_comments.iter().map(|c| c.id.clone()).collect();
                        for comment in page_res.comments {
                            if !existing_ids.contains(&comment.id) {
                                view.detail_comments.push(comment);
                            }
                        }
                        view.detail_comments_next_page = page_res.next_page;
                        view.detail_comments_error = None;
                    }
                    Ok(Err(error)) => {
                        let msg = format!("{error:#}");
                        AppLogger::global().warning(format!("加载模组评论失败：{msg}"));
                        view.detail_comments_error = Some(msg);
                    }
                    Err(error) => {
                        view.detail_comments_error = Some(format!("评论任务异常：{error}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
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

        let request_gen = self.detail_request_gen;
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
                if view.detail_request_gen != request_gen {
                    return;
                }
                let entry = view.detail_translations.entry(section_key).or_default();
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
        self.lightbox_original_size = false;
        self.lightbox_presence
            .reopen(index, Instant::now(), self.reduced_motion);
        cx.notify();
    }

    /// 关闭截图预览灯箱（不关闭底层的模组详情弹窗）。
    pub(crate) fn close_gamebanana_lightbox(&mut self, cx: &mut Context<Self>) {
        self.lightbox_original_size = false;
        self.lightbox_presence
            .close(Instant::now(), self.reduced_motion);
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
