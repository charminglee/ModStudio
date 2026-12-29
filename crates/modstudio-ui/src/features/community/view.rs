use std::cell::Cell;
use std::rc::Rc;

use modstudio_mods::repository::sanitize_directory_name;
use nyui::components::{Button, ButtonSize, ContextMenu, TextInput, popup_menu_separator, popup_menu_surface};
use nyui::gpui::prelude::FluentBuilder as _;
use nyui::gpui::{
    self,
    Context,
    InteractiveElement as _,
    IntoElement,
    ObjectFit,
    ParentElement as _,
    Render,
    StatefulInteractiveElement as _,
    Styled as _,
    StyledImage as _,
    Window,
    div,
    img,
    px,
};

use super::{CardMenu, CommunityEvent, CommunityPage, DownloadFile};
use crate::ModStudioApp;
use crate::app::Session;
use crate::assets::{spinning_loader_icon, svg_icon};
use crate::graphics::MENU_ICON_SIZE;
use crate::integrations::webview::WebViewSlot;
use crate::motion::{InteractionHost as _, content_in_offset_y, fade, mix_color};

const COMMUNITY_TITLE_HEIGHT: f32 = 32.0;
const COMMUNITY_CARD_HEIGHT: f32 = 242.0;

impl Render for CommunityPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        render_gamebanana_page(self, cx)
    }
}
/// 渲染独立 GameBanana 社区页（严格对齐原版：像素字标 ＋ 始终 4 列纵卡网格，详情弹窗与下载抽屉由统一浮层栈挂载）。
pub fn render_gamebanana_page(app: &mut CommunityPage, cx: &mut Context<CommunityPage>) -> impl IntoElement+use<> {
    let theme = &crate::themes::current(cx);
    let ty = theme.typography;
    let d = theme.dimensions;
    let colors = theme.colors;
    let wordmark = app.brand_images.gamebanana_wordmark.clone();

    let search_box = div()
        .flex_1()
        .min_w(px(150.))
        .max_w(px(340.))
        .child(TextInput::new(&app.search_input).leading_icon("icons/search.svg"));

    let drawer_btn = Button::new("gb-open-drawer")
        .icon_only("icons/download.svg", "下载任务")
        .on_click(cx.listener(|this, _, _, cx| {
            this.toggle_drawer(cx.background_executor().now());
            cx.notify();
        }));

    let reload_btn = Button::new("btn-reload-gb")
        .icon_only("icons/refresh-cw.svg", "刷新模组列表")
        .disabled(app.loading_list)
        .on_click(cx.listener(move |this, _, _, cx| {
            this.sync_account(true, cx);
            this.load_gamebanana_page(1, cx);
        }));

    let heading_left = div()
        .flex()
        .flex_col()
        .gap(d.gap)
        .child(match wordmark {
            Some(wm) => img(wm)
                .w(px(318.0))
                .h(px(COMMUNITY_TITLE_HEIGHT))
                .into_any_element(),
            None => div()
                .text_size(ty.wordmark)
                .line_height(px(COMMUNITY_TITLE_HEIGHT))
                .font_weight(ty.black)
                .text_color(colors.text)
                .child("GameBanana")
                .into_any_element(),
        })
        .child(
            div()
                .text_size(ty.caption)
                .text_color(colors.help)
                .child(format!(
                    "浏览「{}」社区模组。",
                    Session::config(cx).game.name
                )),
        );

    let list_view = render_gamebanana_list(app, cx);
    let page_p = app.entry_progress;
    let page_alpha = fade(page_p);
    let page_offset_y = content_in_offset_y(page_p);

    div()
        .relative()
        .flex()
        .flex_col()
        .size_full()
        .min_h_0()
        .px(px(22.0))
        .pb(px(18.0))
        .bg(colors.page)
        .child(
            div()
                .relative()
                .top(px(page_offset_y))
                .opacity(page_alpha)
                .flex_shrink_0()
                .pt(px(25.0))
                .pb(px(20.0))
                .border_b(d.border)
                .border_color(colors.rule)
                .flex()
                .items_end()
                .justify_between()
                .gap(d.section_gap)
                .child(heading_left)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(d.block_gap)
                        .flex_1()
                        .min_w_0()
                        .justify_end()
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
pub fn render_ayakamods_page(app: &ModStudioApp, cx: &mut Context<ModStudioApp>) -> impl IntoElement+use<> {
    let theme = &crate::themes::current(cx);
    let ty = theme.typography;
    let d = theme.dimensions;
    let colors = theme.colors;
    let drawer_btn = Button::new("ayaka-open-drawer")
        .icon_only("icons/download.svg", "下载任务")
        .on_click(cx.listener(|this, _, _, cx| {
            if let Some(page) = &this.pages.community {
                page.update(cx, |page, cx| page.toggle_drawer(cx.background_executor().now()));
            }
            this.sync_webview_airspace(cx);
            cx.notify();
        }));
    let reload_btn = Button::new("btn-reload-ayaka")
        .icon_only("icons/refresh-cw.svg", "重新载入网页")
        .on_click(cx.listener(|this, _, window, cx| {
            if let Some(wv) = this.ayakamods_webview.ready() {
                wv.reload(cx);
            } else {
                this.ayakamods_webview.retry();
                this.ensure_active_webview(window, cx);
                cx.notify();
            }
        }));

    let page_p = app.page_enter_progress();
    let page_alpha = fade(page_p);
    let page_offset_y = content_in_offset_y(page_p);

    let body = if let Some(hosted) = app.ayakamods_webview.ready() {
        div()
            .size_full()
            .child(hosted.entity().clone())
            .into_any_element()
    } else {
        let ayaka_icon = app.brand_images.ayakamods_icon.clone();
        div()
            .size_full()
            .bg(colors.surface.opacity(0.85))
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
                    .rounded(d.panel_radius)
                    .bg(colors.text)
                    .border(d.border)
                    .border_color(colors.inverse_border)
                    .flex()
                    .items_center()
                    .justify_center()
                    .when_some(ayaka_icon, |box_el, ico| box_el.child(img(ico).w(px(32.0)).h(px(32.0)))),
            )
            .child(
                div()
                    .mb(px(8.0))
                    .text_size(ty.dialog_heading)
                    .font_weight(ty.bold)
                    .text_color(colors.text)
                    .child("AyakaMods 社区浏览"),
            )
            .child(
                div()
                    .mb(px(18.0))
                    .max_w(px(520.0))
                    .text_size(ty.label)
                    .text_color(colors.help)
                    .child(match &app.ayakamods_webview {
                        WebViewSlot::Failed(error) => error.clone(),
                        _ => "正在初始化 AyakaMods WebView2 社区浏览器……".to_string(),
                    }),
            )
            .child(
                div()
                    .px(d.block_gap)
                    .py(d.gap)
                    .rounded(d.control_radius)
                    .bg(colors.surface.opacity(0.66))
                    .border(d.border)
                    .border_color(colors.rule)
                    .font_family(ty.mono_family)
                    .text_size(ty.caption)
                    .text_color(colors.text_muted)
                    .child(
                        Session::config(cx)
                            .game
                            .ayakamods_url
                            .clone()
                            .unwrap_or_default(),
                    ),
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
        .bg(colors.page)
        .child(
            div()
                .relative()
                .top(px(page_offset_y))
                .opacity(page_alpha)
                .flex_shrink_0()
                .pt(px(25.0))
                .pb(px(20.0))
                .border_b(d.border)
                .border_color(colors.rule)
                .flex()
                .items_end()
                .justify_between()
                .gap(d.section_gap)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(d.gap)
                        .child(
                            div()
                                .text_size(ty.heading)
                                .line_height(px(COMMUNITY_TITLE_HEIGHT))
                                .font_weight(ty.black)
                                .text_color(colors.text)
                                .child("AyakaMods"),
                        )
                        .child(
                            div()
                                .text_size(ty.caption)
                                .text_color(colors.help)
                                .child("浏览社区模组，点击站内下载即可导入模组库。"),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(d.block_gap)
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
                        .rounded(d.dialog_radius)
                        .overflow_hidden()
                        .border(d.border)
                        .border_color(colors.inverse_border)
                        .bg(colors.surface)
                        .child(body),
                ),
        )
}

fn render_gamebanana_list(app: &mut CommunityPage, cx: &mut Context<CommunityPage>) -> impl IntoElement+use<> {
    let theme = &crate::themes::current(cx);
    let ty = theme.typography;
    let d = theme.dimensions;
    let colors = theme.colors;
    app.filter_list(cx);
    let searching = app
        .query
        .as_ref()
        .is_some_and(|value| !value.trim().is_empty());
    let loading = app.loading_list;
    let failed = app.list_error.is_some();
    let empty = app.mods.is_empty();
    let complete = app.next_page.is_none() && !loading && !failed;
    let mut scroll = div().flex_1().min_h_0().flex().flex_col().justify_center();
    if empty && loading {
        scroll = scroll.child(
            div()
                .min_h(px(260.0))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(d.control_gap)
                .text_size(ty.caption)
                .text_color(colors.text_muted)
                .child(spinning_loader_icon(34.0, colors.text_muted, cx))
                .child("正在读取 GameBanana 模组……"),
        );
    } else if let Some(err) = app.list_error.clone().filter(|_| empty) {
        scroll = scroll.child(
            div()
                .min_h(px(260.0))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(d.control_gap)
                .text_size(ty.caption)
                .text_color(colors.warning)
                .child(svg_icon("icons/triangle-alert.svg", 36.0, colors.warning))
                .child(
                    div()
                        .text_size(ty.base)
                        .font_weight(ty.bold)
                        .text_color(colors.text)
                        .child("GameBanana 加载失败"),
                )
                .child(err),
        );
    } else if app.matches.is_empty() {
        scroll = scroll.child(
            div()
                .min_h(px(260.0))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(d.control_gap)
                .text_size(ty.caption)
                .text_color(colors.text_muted)
                .child(svg_icon("icons/search.svg", 36.0, colors.text_muted))
                .child(
                    div()
                        .text_size(ty.base)
                        .font_weight(ty.bold)
                        .text_color(colors.text)
                        .child(if app.mods.is_empty() {
                            "暂无模组"
                        } else {
                            "已加载的模组中没有匹配项"
                        }),
                )
                .child(if app.mods.is_empty() {
                    "可以刷新列表重试。"
                } else {
                    "换一个关键词试试。"
                }),
        );
    } else {
        const COLS: usize = 4;
        let rows = app.matches.len().div_ceil(COLS);
        let end_height = px(32.0);
        scroll = scroll.child(
            gpui::uniform_list(
                "gb-mod-list-scroll",
                rows,
                cx.processor(move |app, range: std::ops::Range<usize>, window, cx| {
                    if !searching
                        && !failed
                        && range.end == rows
                        && let Some(next) = app.next_page
                    {
                        app.load_gamebanana_page(next, cx);
                    }
                    range
                        .map(|row| {
                            let mut cards = div().w_full().pb(px(14.)).flex().gap(d.padding);
                            for col in 0..COLS {
                                cards = match app.matches.get(row * COLS + col) {
                                    Some(&idx) => cards.child(render_card(app, idx, window, cx)),
                                    None => cards.child(div().flex_1().min_w_0()),
                                };
                            }
                            cards.when(complete && row + 1 == rows, |row| {
                                row.relative().child(
                                    div()
                                        .id("gb-list-end")
                                        .debug_selector(|| "gb-list-end".to_string())
                                        .absolute()
                                        .bottom(-end_height)
                                        .w_full()
                                        .h(end_height)
                                        .flex()
                                        .justify_center()
                                        .text_size(ty.caption)
                                        .text_color(colors.text_muted)
                                        .child("已加载全部模组"),
                                )
                            })
                        })
                        .collect()
                }),
            )
            .when(complete, |list| list.pb(end_height))
            .track_scroll(&app.list_scroll)
            .size_full(),
        );
    }

    div()
        .flex_1()
        .min_w_0()
        .h_full()
        .flex()
        .flex_col()
        .child(scroll)
        .when(!empty && !complete && (loading || failed || searching), |list| {
            let footer = div()
                .flex_shrink_0()
                .w_full()
                .pt(px(8.0))
                .flex()
                .items_center()
                .justify_center()
                .text_size(ty.caption)
                .text_color(colors.text_muted);
            if loading {
                list.child(footer.child("正在加载模组……"))
            } else if let Some(next) = app.next_page {
                list.child(footer.child(
                    Button::new("gb-load-more")
                        .size(ButtonSize::Small)
                        .label(if failed { "加载失败，点击重试" } else { "加载更多模组" })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.load_gamebanana_page(next, cx);
                        })),
                ))
            } else {
                list
            }
        })
}

pub(crate) fn render_card_menu(app: &CommunityPage, cx: &mut Context<CommunityPage>) -> Option<impl IntoElement+use<>> {
    let frame = app.card_menu.sample(app.frame_now)?;
    let menu = frame.value;
    let item = app.mods.get(menu.index).filter(|item| item.id == menu.id)?;
    let count = item.files.len() + item.archived_files.len();
    let account = &cx.global::<Session>().gamebanana_account;
    let (like_icon, like_label) = if account.has_liked(item.id) {
        ("custom/liked.svg", "取消点赞")
    } else {
        ("icons/heart.svg", "点赞")
    };
    let like_disabled = account.pending.is_some() || account.is_me(&item.author);
    let theme = &crate::themes::current(cx);
    let d = theme.dimensions;
    let menu_theme = nyui::theme::ThemeManager::current(cx);
    let colors = theme.colors;
    let mut items = div().flex().flex_col();
    let anchor = Rc::new(Cell::new(gpui::Bounds::default()));
    enum Action {
        Detail,
        Source,
        Like,
        Download,
        CopyId,
        CopyLink,
        LinkLibrary,
    }
    for (key, icon, label, action) in [
        ("gb-menu-detail", "icons/info.svg", "查看详情", Action::Detail),
        ("gb-menu-source", "icons/external-link.svg", "查看原页面", Action::Source),
        ("gb-menu-like", like_icon, like_label, Action::Like),
        ("gb-menu-download", "icons/download.svg", "下载", Action::Download),
        ("gb-menu-copy-id", "icons/copy.svg", "复制 ID", Action::CopyId),
        ("gb-menu-copy-link", "icons/copy.svg", "复制链接", Action::CopyLink),
        ("gb-menu-link-library", "icons/link.svg", "关联至模组库", Action::LinkLibrary),
    ] {
        if matches!(action, Action::Like | Action::CopyId | Action::LinkLibrary) {
            items = items.child(popup_menu_separator(&menu_theme.colors));
        }
        let submenu = matches!(action, Action::Download) && count > 1;
        let disabled = match action {
            Action::Like => like_disabled,
            Action::Download => count == 0,
            _ => false,
        };
        let hover_anchor = anchor.clone();
        let click_anchor = anchor.clone();
        let index = menu.index;
        let id = menu.id;
        let hover = if disabled { 0.0 } else { app.interaction_sample(key).hover_fast };
        let fg = if disabled {
            colors.text_muted
        } else {
            mix_color(colors.text, colors.on_highlight, hover)
        };
        let row = div()
            .id(key)
            .debug_selector(move || key.to_owned())
            .role(gpui::Role::MenuItem)
            .aria_label(label)
            .mx(px(4.0))
            .px(d.gap)
            .py(d.small_gap)
            .rounded(d.control_radius)
            .bg(colors.highlight.opacity(hover))
            .flex()
            .items_center()
            .gap(d.gap)
            .text_size(theme.typography.label)
            .text_color(fg)
            .child(svg_icon(icon, MENU_ICON_SIZE, fg))
            .child(div().flex_1().child(label))
            .when(submenu, |row| {
                row.child(svg_icon("icons/chevron-right.svg", MENU_ICON_SIZE, fg))
            })
            .when(disabled, |row| row.on_click(|_, _, cx| cx.stop_propagation()))
            .when(!frame.exiting, |row| {
                row.on_mouse_move(cx.listener(move |this, _, _, cx| {
                    let next = submenu.then(|| hover_anchor.get());
                    if let Some(menu) = this.card_menu.active_mut()
                        && menu.files_anchor != next
                    {
                        menu.files_anchor = next;
                        cx.notify();
                    }
                }))
            })
            .when(!frame.exiting && !disabled, |row| {
                row.cursor_pointer()
                    .focusable()
                    .tab_stop(true)
                    .focus_visible(move |style| style.shadow(d.focus_ring(colors.focus)))
                    .on_hover(CommunityPage::bind_hover(cx, key))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        if submenu {
                            if let Some(menu) = this.card_menu.active_mut() {
                                menu.files_anchor = Some(click_anchor.get());
                                cx.notify();
                            }
                            return;
                        }
                        this.card_menu.close(cx.background_executor().now());
                        cx.notify();
                        let Some(item) = this.mods.get(index).filter(|item| item.id == id) else {
                            return;
                        };
                        match action {
                            Action::Like => cx.emit(CommunityEvent::Like(id)),
                            Action::CopyId => {
                                cx.emit(CommunityEvent::CopyToClipboard(id.to_string(), "已复制模组 ID。"))
                            },
                            Action::CopyLink => {
                                let url = match item.profile_url.trim() {
                                    "" => format!("https://gamebanana.com/mods/{id}"),
                                    url => url.to_owned(),
                                };
                                cx.emit(CommunityEvent::CopyToClipboard(url, "已复制模组链接。"));
                            },
                            Action::LinkLibrary => cx.emit(CommunityEvent::Updates(
                                crate::app::updates::UpdateAction::LinkLibrary(id, item.name.clone()),
                            )),
                            Action::Download => {
                                if let Some(file) = item.files.iter().chain(&item.archived_files).next() {
                                    cx.emit(CommunityEvent::ConfirmDownload(
                                        DownloadFile::gamebanana(item, file),
                                        sanitize_directory_name(&item.name),
                                    ));
                                }
                            },
                            Action::Detail => {
                                let item = item.clone();
                                this.mark_viewed(id, item.uploaded_at.max(item.updated_at), cx);
                                this.open_gamebanana_detail(item, cx);
                            },
                            Action::Source => {
                                let url = item.profile_url.clone();
                                this.mark_viewed(id, item.uploaded_at.max(item.updated_at), cx);
                                crate::open_external_url(&url);
                            },
                        }
                    }))
            });
        items = if submenu {
            let anchor = anchor.clone();
            items.child(div().child(row).on_children_prepainted(move |bounds, _, _| anchor.set(bounds[0])))
        } else {
            items.child(row)
        };
    }
    let main = ContextMenu::new("gb-card-menu", menu.position, 160., items).progress(frame.progress, frame.exiting);
    Some(div().child(main).when_some(menu.files_anchor, |layer, bounds| {
        let mut list = div()
            .id("gb-download-files")
            .w(px(300.0))
            .max_h(px(300.0))
            .overflow_y_scroll();
        let mod_name = sanitize_directory_name(&item.name);
        for (index, file) in item.files.iter().chain(&item.archived_files).enumerate() {
            let download = DownloadFile::gamebanana(item, file);
            let name = mod_name.clone();
            list = list.child(
                div()
                    .id(("gb-download-file", index))
                    .debug_selector(move || format!("gb-download-file-{index}"))
                    .mx(px(4.0))
                    .px(d.gap)
                    .py(d.small_gap)
                    .rounded(d.control_radius)
                    .flex()
                    .items_center()
                    .gap(d.gap)
                    .text_size(theme.typography.label)
                    .child(div().flex_1().min_w_0().truncate().child(file.name.clone()))
                    .when(file.archived, |row| {
                        row.child(div().text_size(theme.typography.hint).child("归档"))
                    })
                    .when(!frame.exiting, |row| {
                        row.cursor_pointer()
                            .hover(|s| s.bg(colors.highlight).text_color(colors.on_highlight))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.card_menu.close(cx.background_executor().now());
                                cx.emit(CommunityEvent::ConfirmDownload(download.clone(), name.clone()));
                                cx.notify();
                            }))
                    }),
            );
        }
        layer.child(
            gpui::anchored()
                .attach(bounds, gpui::Anchor::TopRight)
                .child(popup_menu_surface(
                    &menu_theme,
                    300.0,
                    frame.progress,
                    frame.exiting,
                    list,
                )),
        )
    }))
}

fn render_card(
    app: &mut CommunityPage,
    idx: usize,
    window: &mut Window,
    cx: &mut Context<CommunityPage>,
) -> impl IntoElement+use<> {
    let theme = &crate::themes::current(cx);
    let ty = theme.typography;
    let d = theme.dimensions;
    let colors = theme.colors;
    let thumb = app.mods[idx]
        .preview_url
        .clone()
        .and_then(|url| app.request_image(&url, cx));
    let item = &app.mods[idx];
    let id = item.id;
    let revision = item.uploaded_at.max(item.updated_at);
    let is_new = app.is_unseen(id, revision);
    let show_new = is_new && Session::config(cx).gamebanana_show_new;
    let downloaded = app.download_marks.contains_key(&id);
    let account = &cx.global::<Session>().gamebanana_account;
    let liked = account.has_liked(id);
    let owned = account.is_me(&item.author);
    let mut label = item.name.clone();
    if owned {
        label.push_str("，你的 Mod");
    }
    if downloaded {
        label.push_str("，下载过");
    }
    if liked {
        label.push_str("，已点赞");
    }
    let is_selected = app.detail_id() == Some(id);
    let has_cover = thumb.is_some();
    let cover = div()
        .debug_selector(move || format!("gb-card-cover-{id}"))
        .absolute()
        .inset_0()
        .bg(colors.inverse_header)
        .when_some(thumb, |cover, image| {
            cover.child(img(image).size_full().object_fit(ObjectFit::Cover))
        });
    let info_bg = if is_selected {
        colors.row_selected
    } else {
        colors.surface
    };
    let secondary_text = mix_color(colors.text_muted, colors.text, 0.5);
    let metrics = [
        ("下载", item.downloads),
        ("喜欢", account.like_count(item)),
        ("浏览", item.views),
        ("评论", item.comments),
    ];
    let info_scroll = window
        .use_keyed_state(("gb-card-info-scroll", id), cx, |_, _| gpui::ScrollHandle::new())
        .read(cx)
        .clone();
    let info_offset = Cell::new(info_scroll.offset().y);
    div()
        .id(("gb-card", id))
        .group("gb-card")
        .role(gpui::Role::Button)
        .aria_label(label)
        .focusable()
        .tab_stop(true)
        .debug_selector(move || format!("gb-card-{id}"))
        .relative()
        .flex_1()
        .min_w_0()
        .h(px(COMMUNITY_CARD_HEIGHT))
        .rounded(d.panel_radius)
        .overflow_hidden()
        .cursor_pointer()
        .border(d.border * 2.)
        .border_color(if is_selected { colors.accent } else { colors.card_border })
        .hover(|s| s.border_color(colors.accent))
        .flex()
        .flex_col()
        .when(is_new, |card| {
            card.on_mouse_move(cx.listener(move |this, _, _, cx| {
                this.mark_viewed(id, revision, cx);
            }))
        })
        .on_mouse_down(
            gpui::MouseButton::Right,
            cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                this.card_menu.reopen(
                    CardMenu {
                        id,
                        index: idx,
                        position: event.position,
                        files_anchor: None,
                    },
                    cx.background_executor().now(),
                );
                cx.notify();
            }),
        )
        .on_click(cx.listener(move |this, _, _, cx| {
            if let Some(item) = this.mods.get(idx).filter(|item| item.id == id).cloned() {
                this.mark_viewed(id, revision, cx);
                this.open_gamebanana_detail(item, cx);
            }
        }))
        .child(cover)
        .when(show_new || owned || downloaded || liked, |card| {
            let badge = || {
                div()
                    .flex_shrink_0()
                    .min_w(ty.caption + d.small_gap * 2.)
                    .h(ty.label_line)
                    .px(d.small_gap)
                    .rounded(d.badge_radius)
                    .bg(colors.accent)
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(colors.on_accent)
                    .text_size(ty.caption)
                    .line_height(ty.label_line)
                    .font_weight(ty.bold)
            };
            let icon_badge = |path| badge().child(svg_icon(path, ty.caption.into(), colors.on_accent));
            let labels = div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_wrap()
                .gap(d.small_gap)
                .when(show_new, |row| {
                    row.child(badge().child("新").debug_selector(move || format!("gb-new-{id}")))
                })
                .when(owned, |row| {
                    row.child(badge().child("你的 Mod").debug_selector(move || format!("gb-owned-{id}")))
                });
            card.child(
                div()
                    .flex_shrink_0()
                    .m(d.gap)
                    .flex()
                    .items_start()
                    .gap(d.small_gap)
                    .child(labels)
                    .when(downloaded, |row| {
                        row.child(
                            icon_badge("icons/download.svg").debug_selector(move || format!("gb-downloaded-{id}")),
                        )
                    })
                    .when(liked, |row| {
                        row.child(icon_badge("custom/liked.svg").debug_selector(move || format!("gb-liked-{id}")))
                    }),
            )
        })
        .child(div().flex_1().min_h_0().overflow_hidden().when(!has_cover, |area| {
            area.flex().items_center().justify_center().child(svg_icon(
                "icons/package.svg",
                26.0,
                colors.inverse_text_muted,
            ))
        }))
        .child(
            div()
                .id(("gb-card-info", id))
                .debug_selector(move || format!("gb-card-info-{id}"))
                .w_full()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&info_scroll)
                .on_scroll(move |_, _, cx| {
                    // GPUI 在下一次布局时才限制偏移量，仅在内容实际滚动时拦截滚轮。
                    let min_y = -info_scroll.max_offset().y;
                    let offset = info_scroll.offset().y.clamp(min_y, px(0.));
                    if info_offset.replace(offset).clamp(min_y, px(0.)) != offset {
                        cx.stop_propagation();
                    }
                })
                .bg(info_bg.alpha(0.64))
                .group_hover("gb-card", |s| s.bg(colors.row_hover.alpha(0.70)))
                .px(d.block_gap)
                .pt(d.gap)
                .pb(d.block_gap)
                .flex()
                .flex_col()
                .gap(d.small_gap * 0.5)
                .child(
                    div()
                        .debug_selector(move || format!("gb-card-title-{id}"))
                        .w_full()
                        .flex_shrink_0()
                        .line_height(ty.subheading_line)
                        .text_size(ty.emphasis)
                        .font_weight(ty.bold)
                        .text_color(colors.text)
                        .child(item.name.clone()),
                )
                .child(
                    div()
                        .debug_selector(move || format!("gb-card-authors-{id}"))
                        .w_full()
                        .flex_shrink_0()
                        .line_height(ty.caption_line)
                        .text_size(ty.caption)
                        .text_color(secondary_text)
                        .child(item.authors.clone()),
                )
                .child(
                    div()
                        .debug_selector(move || format!("gb-card-metrics-{id}"))
                        .w_full()
                        .flex_shrink_0()
                        .flex()
                        .flex_wrap()
                        .gap_x(d.padding)
                        .overflow_hidden()
                        .line_height(ty.hint_line)
                        .text_size(ty.hint)
                        .text_color(secondary_text)
                        .children(metrics.into_iter().map(|(label, count)| {
                            // 分隔符放在左侧间距内，换行后由容器裁掉行首的分隔符。
                            div()
                                .relative()
                                .min_w_0()
                                .max_w_full()
                                .child(div().absolute().left(-d.padding).w(d.padding).text_center().child("－"))
                                .child(format!("{label} {}", super::detail::format_number_zh(count)))
                        })),
                ),
        )
}
