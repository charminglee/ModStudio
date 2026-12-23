use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement as _, Styled as _, div, px};
use modstudio_community::GameBananaMod;
use modstudio_community::gamebanana::get_mod;
use modstudio_community::rich_html::extract_translatable_text;
use modstudio_community::translation_cache::translate_section;
use modstudio_core::logger::AppLogger;
use modstudio_ui_kit::button::{Button, ButtonSize, ButtonVariant};
use modstudio_ui_kit::theme::ThemeManager;
use modstudio_ui_kit::tokens::ButtonOverride;

use super::{LibraryEvent, LibraryPage};
use crate::app::Session;
use crate::app::updates::community_id;
use crate::assets::spinning_loader_icon;
use crate::features::community::{
    CachedCommunityImage,
    DetailRequest,
    RichImageState,
    RichTextHost,
    SectionTranslationState,
    hash_html,
    load_community_image,
    render_rich_blocks,
};

#[derive(Clone, PartialEq, Eq, Hash)]

pub(super) enum DescriptionReadKey {
    Profile,
    Translation(&'static str),
    Image(String),
}

pub(super) struct PendingDescriptionRead {
    worker:    tokio::task::AbortHandle,
    _response: gpui::Task<()>,
}

impl Drop for PendingDescriptionRead {
    fn drop(&mut self) {

        self.worker.abort();
    }
}

pub(super) struct ModDescriptionState {
    pub(super) profiles:          HashMap<u64, Rc<GameBananaMod>>,
    pub(super) mod_id:            Option<u64>,
    pub(super) request:           DetailRequest<GameBananaMod>,
    pub(super) translations:      HashMap<&'static str, SectionTranslationState>,
    pub(super) revealed_spoilers: HashSet<String>,
    pub(super) images:            HashMap<String, Option<CachedCommunityImage>>,
    pub(super) pending:           HashMap<DescriptionReadKey, PendingDescriptionRead>,
}

impl Default for ModDescriptionState {
    fn default() -> Self {

        Self {
            profiles:          HashMap::new(),
            mod_id:            None,
            request:           DetailRequest::Loading,
            translations:      HashMap::new(),
            revealed_spoilers: HashSet::new(),
            images:            HashMap::new(),
            pending:           HashMap::new(),
        }
    }
}

impl LibraryPage {
    pub(super) fn request_description_read<T: Send+'static>(
        &mut self,
        key: DescriptionReadKey,
        work: impl Future<Output=anyhow::Result<T>>+Send+'static,
        cx: &mut Context<Self>,
        accept: impl FnOnce(&mut Self, anyhow::Result<T>, &mut Context<Self>)+'static,
    ) {

        let job = Session::runtime(cx).spawn(work);

        let worker = job.abort_handle();

        let id = worker.id();

        let target = key.clone();

        let response = cx.spawn(async move |page, cx| {

            let result = job.await.map_err(anyhow::Error::from).and_then(|result| result);

            let _ = page.update(cx, |page, cx| {

                if page
                    .detail_description
                    .pending
                    .get(&target)
                    .is_none_or(|pending| pending.worker.id() != id)
                {

                    return;
                }

                page.detail_description.pending.remove(&target);

                accept(page, result, cx);

                if page.visible {

                    cx.notify();
                }
            });
        });

        self.detail_description.pending.insert(
            key,
            PendingDescriptionRead {
                worker,
                _response: response,
            },
        );
    }

    pub(super) fn release_detail_gifs(&mut self, cx: &mut Context<Self>) {

        self.detail_description.images.retain(|_, cached| {

            if let Some(info) = cached
                && info.is_gif
            {

                cx.drop_image(info.image.clone(), None);

                return false;
            }

            true
        });
    }

    pub(super) fn cancel_detail_description_requests(&mut self) {

        self.detail_description.pending.clear();

        for state in self.detail_description.translations.values_mut() {

            state.loading = false;
        }
    }

    pub(super) fn reset_detail_description(&mut self, cx: Option<&mut Context<Self>>) {

        self.cancel_detail_description_requests();

        if let Some(cx) = cx {

            self.release_detail_gifs(cx);
        }

        self.detail_description.mod_id = None;

        self.detail_description.request = DetailRequest::Loading;

        self.detail_description.translations.clear();

        self.detail_description.revealed_spoilers.clear();

        self.detail_description.images.clear();
    }

    pub(crate) fn clear_description_image_cache(&mut self, cx: &mut Context<Self>) {

        self.detail_description
            .pending
            .retain(|key, _| !matches!(key, DescriptionReadKey::Image(_)));

        self.release_detail_gifs(cx);

        self.detail_description.images.clear();
    }

    pub(crate) fn clear_description_translation_cache(&mut self) {

        self.detail_description
            .pending
            .retain(|key, _| !matches!(key, DescriptionReadKey::Translation(_)));

        for state in self.detail_description.translations.values_mut() {

            state.loading = false;

            state.translated_html = None;

            state.show_translation = false;

            state.error = None;

            state.unchanged_source_hash = None;

            state.cached_trans_key = None;

            state.cached_trans_blocks = Rc::default();
        }
    }

    pub(crate) fn accept_gamebanana_profile(&mut self, profile: Rc<GameBananaMod>) {

        let id = profile.id;

        self.detail_description.profiles.insert(id, profile.clone());

        if self.is_detail_open() && self.detail_description.mod_id == Some(id) {

            self.detail_description.pending.remove(&DescriptionReadKey::Profile);

            self.detail_description.request = DetailRequest::Ready(profile);
        }
    }

    pub(super) fn sync_detail_description(
        &mut self,
        linked_id: Option<u64>,
        force_reload: bool,
        cx: &mut Context<Self>,
    ) {

        let Some(id) = linked_id else {

            self.reset_detail_description(Some(cx));

            return;
        };

        if !force_reload && self.detail_description.mod_id == Some(id) {

            match &self.detail_description.request {
                DetailRequest::Ready(_) | DetailRequest::Error(_) => return,
                DetailRequest::Loading => {

                    if let Some(profile) = self.detail_description.profiles.get(&id).cloned() {

                        self.detail_description.pending.remove(&DescriptionReadKey::Profile);

                        self.detail_description.request = DetailRequest::Ready(profile);

                        return;
                    }

                    if self
                        .detail_description
                        .pending
                        .contains_key(&DescriptionReadKey::Profile)
                    {

                        return;
                    }
                },
            }
        } else if self.detail_description.mod_id != Some(id) {

            self.reset_detail_description(Some(cx));

            self.detail_description.mod_id = Some(id);
        }

        if !force_reload && let Some(profile) = self.detail_description.profiles.get(&id).cloned() {

            self.detail_description.pending.remove(&DescriptionReadKey::Profile);

            self.detail_description.request = DetailRequest::Ready(profile);

            return;
        }

        self.detail_description.request = DetailRequest::Loading;

        if cfg!(test) || std::env::var_os("MODSTUDIO_SMOKE_OFFLINE").is_some() {

            return;
        }

        self.request_description_read(DescriptionReadKey::Profile, get_mod(id), cx, move |page, result, cx| {

            if !page.is_detail_open() || page.detail_description.mod_id != Some(id) {

                return;
            }

            match result {
                Ok(profile) => {

                    let profile = Rc::new(profile);

                    page.detail_description.profiles.insert(id, profile.clone());

                    page.detail_description.request = DetailRequest::Ready(profile.clone());

                    cx.emit(LibraryEvent::ProfileLoaded(profile));
                },
                Err(error) => {

                    AppLogger::global().warning(format!("加载模组介绍失败：{error:#}"));

                    page.detail_description.request = DetailRequest::Error(format!("{error:#}"));
                },
            }
        });
    }

    pub(super) fn retry_detail_description(&mut self, cx: &mut Context<Self>) {

        if !self.is_detail_open() {

            return;
        }

        let linked_id = self.detail_presence.value().and_then(community_id);

        self.sync_detail_description(linked_id, true, cx);

        cx.notify();
    }

    fn load_detail_image(&mut self, url: &str, cx: &mut Context<Self>) {

        let key = DescriptionReadKey::Image(url.to_owned());

        if self.detail_description.pending.contains_key(&key) {

            return;
        }

        let target = url.to_owned();

        let url = target.clone();

        self.request_description_read(key, load_community_image(url), cx, move |page, result, _| {

            page.detail_description.images.insert(target, result.ok().flatten());
        });
    }

    pub(super) fn toggle_or_translate_detail_section(
        &mut self,
        mod_id: u64,
        section_key: &'static str,
        updated_at: u64,
        source_html: String,
        cx: &mut Context<Self>,
    ) {

        let source_hash = hash_html(&source_html);

        let entry = self.detail_description.translations.entry(section_key).or_default();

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

        if cfg!(test) || std::env::var_os("MODSTUDIO_SMOKE_OFFLINE").is_some() {

            return;
        }

        self.request_description_read(
            DescriptionReadKey::Translation(section_key),
            async move {

                let translated = translate_section(mod_id, section_key, &source_html, updated_at, bypass_cache).await?;

                let normalized = extract_translatable_text(&translated);

                Ok(
                    (!normalized.is_empty() && normalized != extract_translatable_text(&source_html))
                        .then_some(translated),
                )
            },
            cx,
            move |page, result, _| {

                if page.detail_description.mod_id != Some(mod_id) {

                    return;
                }

                let Some(entry) = page.detail_description.translations.get_mut(section_key) else {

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
                    },
                    Ok(None) => {

                        entry.unchanged_source_hash = Some(source_hash);

                        entry.error = Some("译文没有改变正文，请重试翻译。".to_string());
                    },
                    Err(error) => {

                        AppLogger::global().warning(format!("翻译模组介绍失败：{error:#}"));

                        entry.error = Some(format!("{error:#}"));
                    },
                }
            },
        );
    }
}

impl RichTextHost for LibraryPage {
    fn rich_image(&mut self, url: &str, cx: &mut Context<Self>) -> RichImageState {

        if let Some(cached) = self.detail_description.images.get(url) {

            return match cached {
                Some(info) => RichImageState::Ready(info.image.clone()),
                None => RichImageState::Failed,
            };
        }

        if self.visible
            && self.is_detail_open()
            && !url.is_empty()
            && !cfg!(test)
            && std::env::var_os("MODSTUDIO_SMOKE_OFFLINE").is_none()
        {

            self.load_detail_image(url, cx);
        }

        RichImageState::Loading
    }

    fn is_spoiler_revealed(&self, key: &str) -> bool {

        self.detail_description.revealed_spoilers.contains(key)
    }

    fn toggle_spoiler(&mut self, key: String, cx: &mut Context<Self>) {

        if !self.detail_description.revealed_spoilers.remove(&key) {

            self.detail_description.revealed_spoilers.insert(key);
        }

        cx.notify();
    }
}

pub(super) fn render_mod_description_section(
    app: &mut LibraryPage,
    mod_id: u64,
    interactive: bool,
    content_offset_y: f32,
    content_alpha: f32,
    cx: &mut Context<LibraryPage>,
) -> impl IntoElement+use<> {

    let theme = ThemeManager::snapshot(cx);

    let ty = theme.typography;

    let d = theme.dimensions;

    let colors = theme.colors;

    let state = if app.detail_description.mod_id == Some(mod_id) {

        app.detail_description.request.clone()
    } else {

        DetailRequest::Loading
    };

    let desc_trans_btn = match &state {
        DetailRequest::Ready(detail) if !detail.description.trim().is_empty() => render_translation_button(
            app,
            detail,
            "description",
            "drawer-desc-trans",
            &detail.description,
            interactive,
            cx,
        ),
        _ => None,
    };

    let heading = div()
        .mb(px(14.0))
        .flex()
        .items_center()
        .gap(d.control_gap)
        .child(div().w(px(3.0)).h(px(17.0)).bg(colors.inverse_accent))
        .child(
            div()
                .text_size(ty.subtitle)
                .font_weight(ty.semibold)
                .text_color(colors.inverse_heading)
                .child("模组介绍"),
        )
        .when_some(desc_trans_btn, |row, btn| row.child(div().ml_auto().child(btn)));

    let content: AnyElement = match &state {
        DetailRequest::Loading => div()
            .debug_selector(|| "drawer-description-loading".to_string())
            .w_full()
            .min_w_0()
            .py(d.small_gap)
            .flex()
            .items_center()
            .gap(d.gap)
            .text_size(ty.label)
            .text_color(colors.inverse_text_muted)
            .child(spinning_loader_icon(15.0, colors.inverse_text_muted, cx))
            .child("正在加载模组介绍……")
            .into_any_element(),
        DetailRequest::Error(message) => div()
            .debug_selector(|| "drawer-description-error".to_string())
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .items_start()
            .gap(d.control_gap)
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .text_size(ty.label)
                    .line_height(ty.label_line)
                    .text_color(colors.inverse_text_muted)
                    .child(format!("模组介绍加载失败：{message}")),
            )
            .child(
                Button::new("drawer-desc-retry")
                    .variant(ButtonVariant::Inverse)
                    .size(ButtonSize::Small)
                    .label("重试")
                    .disabled(!interactive)
                    .on_click(cx.listener(|this, _, _, cx| this.retry_detail_description(cx))),
            )
            .into_any_element(),
        DetailRequest::Ready(detail) => {

            let has_description = !detail.description.trim().is_empty();

            let has_instructions = !detail.install_instructions.trim().is_empty();

            if !has_description && !has_instructions {

                div()
                    .debug_selector(|| "drawer-description-empty".to_string())
                    .w_full()
                    .min_w_0()
                    .text_size(ty.label)
                    .line_height(ty.label_line)
                    .text_color(colors.inverse_text_muted)
                    .child("作者没有提供介绍。")
                    .into_any_element()
            } else {

                let mut body = div()
                    .debug_selector(|| "drawer-description-body".to_string())
                    .w_full()
                    .min_w_0()
                    .flex()
                    .flex_col();

                if has_description {

                    body = body.child(render_translated_body(
                        app,
                        "description",
                        "drawer-desc",
                        &detail.description,
                        cx,
                    ));
                }

                if has_instructions {

                    let inst_btn = render_translation_button(
                        app,
                        detail,
                        "instructions",
                        "drawer-inst-trans",
                        &detail.install_instructions,
                        interactive,
                        cx,
                    );

                    body = body
                        .child(
                            div()
                                .w_full()
                                .when(has_description, |row| {

                                    row.mt(px(16.0))
                                        .pt(px(14.0))
                                        .border_t(d.border)
                                        .border_color(colors.inverse_rule)
                                })
                                .mb(px(10.0))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(d.control_gap)
                                .child(
                                    div()
                                        .text_size(ty.body)
                                        .font_weight(ty.semibold)
                                        .text_color(colors.inverse_heading)
                                        .child("安装说明"),
                                )
                                .when_some(inst_btn, |row, btn| row.child(btn)),
                        )
                        .child(render_translated_body(
                            app,
                            "instructions",
                            "drawer-inst",
                            &detail.install_instructions,
                            cx,
                        ));
                }

                body.into_any_element()
            }
        },
    };

    let panel = div()
        .debug_selector(|| "drawer-description-panel".to_string())
        .relative()
        .top(px(content_offset_y))
        .opacity(content_alpha)
        .w_full()
        .min_w_0()
        .p(d.block_gap)
        .rounded(d.panel_radius)
        .border(d.border)
        .border_color(colors.inverse_panel_border)
        .flex()
        .flex_col()
        .child(content);

    div()
        .debug_selector(|| "drawer-description-section".to_string())
        .mt(px(24.0))
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .child(heading)
        .child(panel)
}

fn render_translation_button(
    app: &LibraryPage,
    detail: &GameBananaMod,
    section_key: &'static str,
    button_id: &'static str,
    html: &str,
    interactive: bool,
    cx: &mut Context<LibraryPage>,
) -> Option<AnyElement> {

    if extract_translatable_text(html).is_empty() {

        return None;
    }

    let state = app.detail_description.translations.get(section_key);

    let loading = state.is_some_and(|s| s.loading);

    let is_translated = state.is_some_and(|s| s.translated_html.is_some() && s.show_translation);

    let button = Button::new(button_id)
        .variant(ButtonVariant::Inverse)
        .size(ButtonSize::Small)
        .disabled(!interactive);

    if loading {

        return Some(
            button
                .icon_only("icons/loader-circle.svg", "正在翻译")
                .spin_icon(true)
                .into_any_element(),
        );
    }

    let button = if is_translated {

        let colors = ThemeManager::current(cx).colors;

        button
            .icon_only("icons/globe.svg", "显示原文")
            .token_override(ButtonOverride {
                background: Some(colors.accent),
                foreground: Some(colors.on_accent),
            })
    } else {

        button.icon_only("icons/globe.svg", "翻译")
    };

    let mod_id = detail.id;

    let updated_at = detail.uploaded_at.max(detail.modified_at).max(detail.updated_at);

    let html_owned = html.to_string();

    Some(
        button
            .on_click(cx.listener(move |this, _, _, cx| {

                this.toggle_or_translate_detail_section(mod_id, section_key, updated_at, html_owned.clone(), cx);
            }))
            .into_any_element(),
    )
}

fn render_translated_body(
    app: &mut LibraryPage,
    section_key: &'static str,
    scope_prefix: &'static str,
    source_html: &str,
    cx: &mut Context<LibraryPage>,
) -> impl IntoElement+use<> {

    let theme = ThemeManager::snapshot(cx);

    let ty = theme.typography;

    let colors = theme.colors;

    let error = app
        .detail_description
        .translations
        .get(section_key)
        .and_then(|s| s.error.clone());

    let blocks = app
        .detail_description
        .translations
        .entry(section_key)
        .or_default()
        .blocks(source_html);

    let mut wrap = div().w_full().min_w_0().flex().flex_col();

    if let Some(err_text) = error {

        wrap = wrap.child(
            div()
                .w_full()
                .min_w_0()
                .mb(px(6.0))
                .text_size(ty.hint)
                .line_height(ty.hint_line)
                .text_color(colors.inverse_danger)
                .child(err_text),
        );
    }

    wrap.child(render_rich_blocks(&theme, &blocks, scope_prefix, None, Some((app, cx))))
}
