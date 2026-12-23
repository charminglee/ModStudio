//! GameBanana 模组详情居中模态弹窗与截图预览灯箱（严格 1:1 对齐原版 `gamebanana-detail.tsx`、
//! `gamebanana-translation.tsx`、`collapsible.tsx` 与 `index.css` 暗暖墨视觉规范）。

use std::collections::hash_map::DefaultHasher;
use std::f32::consts::FRAC_PI_2;
use std::hash::{Hash as _, Hasher as _};
use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement,
    Context,
    ElementId,
    InteractiveElement as _,
    IntoElement,
    MouseButton,
    ObjectFit,
    ParentElement as _,
    ScrollEvent,
    StatefulInteractiveElement as _,
    Styled as _,
    StyledImage as _,
    Transformation,
    Window,
    div,
    img,
    px,
    radians,
};
use modstudio_community::rich_html::{
    RichBlock,
    build_update_translation_html,
    extract_translatable_text,
    parse_safe_html,
};
use modstudio_community::{GameBananaAuthor, GameBananaComment, GameBananaFile, GameBananaMod, GameBananaUpdate};
use modstudio_core::cache::format_bytes;
use modstudio_mods::repository::sanitize_directory_name;
use modstudio_ui_kit::button::{Button, ButtonSize, ButtonVariant};
use modstudio_ui_kit::motion::fade;
use modstudio_ui_kit::theme::{ResolvedTheme, ThemeManager};
use modstudio_ui_kit::tokens::ButtonOverride;

use super::{CommunityEvent, CommunityPage, DetailRequest, DownloadFile, render_rich_blocks};
use crate::app::Session;
use crate::app::updates::{UpdateAction,community_id};
use crate::features::library::LibraryPage;
use modstudio_community::updates::{compare_release,UpdateStatus};
use crate::assets::{spinning_loader_icon, svg_icon, svg_icon_transformed};
use crate::open_external_url;

/// 按 Windows 本地时区将 Unix 秒时间戳格式化为 `YYYY/M/D HH:MM:SS`（对齐 JS `toLocaleString('zh-CN', { hour12: false })`）。
pub(crate) fn format_unix_timestamp(timestamp: u64) -> String {
    if timestamp == 0 {
        return "未提供".to_string();
    }
    use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};

    // Windows FILETIME 纪元为 1601-01-01，单位 100ns；与 Unix 纪元相差 11_644_473_600 秒。
    const UNIX_TO_WIN_SECS: u64 = 11_644_473_600;
    const TICKS_PER_SEC: u64 = 10_000_000;
    let ticks = timestamp
        .saturating_add(UNIX_TO_WIN_SECS)
        .saturating_mul(TICKS_PER_SEC);
    let ft = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let mut utc = SYSTEMTIME::default();
    let mut local = SYSTEMTIME::default();
    let ok = unsafe {
        FileTimeToSystemTime(&ft, &mut utc).is_ok()
            && SystemTimeToTzSpecificLocalTime(None, &utc, &mut local).is_ok()
    };
    if ok {
        format!(
            "{}/{}/{} {:02}:{:02}:{:02}",
            local.wYear, local.wMonth, local.wDay, local.wHour, local.wMinute, local.wSecond
        )
    } else {
        "未提供".to_string()
    }
}

/// 将非负整数格式化为带千分位逗号的字符串（对齐 `toLocaleString('zh-CN')`）。
pub(crate) fn format_number_zh(value: u64) -> String {
    let digits = value.to_string();
    let len = digits.len();
    if len <= 3 {
        return digits;
    }
    let mut out = String::with_capacity(len + (len - 1) / 3);
    for (idx, ch) in digits.chars().enumerate() {
        if idx > 0 && (len - idx).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

pub(crate) fn hash_html(html: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    html.hash(&mut hasher);
    hasher.finish()
}

/// 渲染 GameBanana 模组详情居中模态弹窗（覆盖整个窗口，位于顶层窗口控制按钮与通用弹窗之下）。
pub fn render_gamebanana_detail_overlay(
    app: &mut CommunityPage,
    library: &gpui::Entity<LibraryPage>,
    vw: f32,
    vh: f32,
    cx: &mut Context<CommunityPage>,
) -> Option<impl IntoElement+use<>> {
    let theme = &ThemeManager::snapshot(cx);
    let ty = theme.typography;
    let d = theme.dimensions;
    let colors = theme.colors;
    let now = app.frame_now;
    let frame = app.detail_dialog_presence.sample(now)?;
    let initial = frame.value;
    let interactive = !frame.exiting;
    let progress = fade(frame.progress);
    let overlay_bg = colors.overlay.opacity(progress);
    let panel_offset_y = if frame.exiting {
        0.0
    } else {
        (1.0 - progress) * 8.0
    };

    let narrow = vw <= 720.0;
    let panel_w = if narrow {
        (vw - 32.0).max(280.0)
    } else {
        1220.0_f32.min((vw - 40.0).max(320.0))
    };
    let panel_h = if narrow {
        (vh - 32.0).max(260.0)
    } else {
        940.0_f32.min((vh - 40.0).max(320.0))
    };

    let profile_state = app.detail_profile.clone();
    let ready_mod = match &profile_state {
        DetailRequest::Ready(m) => Some(m.as_ref()),
        _ => None,
    };
    let item = ready_mod.unwrap_or(initial);
    let account = &cx.global::<Session>().gamebanana_account;
    let owned = account.is_me(&item.author);

    let actions = ready_mod.map(|m| {
        let id = m.id;
        let liked = account.has_liked(id);
        let busy_elsewhere = account.pending.is_some() && account.pending_like(id).is_none();
        let like = Button::new("gb-detail-like-btn")
            .variant(ButtonVariant::Inverse)
            .disabled(!interactive || owned || busy_elsewhere)
            .when(account.pending.is_none(), |btn| {
                btn.on_click(cx.listener(move |_, _, _, cx| cx.emit(CommunityEvent::Like(id))))
            });
        let like = if liked {
            like.icon_only("custom/liked.svg", "取消点赞")
                .token_override(ButtonOverride {
                    foreground: Some(colors.inverse_danger),
                    ..Default::default()
                })
        } else {
            let label = if owned {
                "不能给自己的模组点赞"
            } else if account.member_id.is_none() {
                "登录 GameBanana 后点赞"
            } else {
                "点赞"
            };
            like.icon_only("icons/heart.svg", label)
        };
        let profile_url = m.profile_url.clone();
        let source = Button::new("gb-detail-source-btn")
            .variant(ButtonVariant::Inverse)
            .icon("icons/external-link.svg")
            .label("查看原页面")
            .disabled(!interactive)
            .on_click(move |_, _, _| open_external_url(&profile_url));
        div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(d.gap)
            .child(like)
            .child(source)
    });

    let header = div()
        .flex_shrink_0()
        .px(if narrow { px(18.0) } else { px(30.0) })
        .pt(if narrow { px(20.0) } else { px(25.0) })
        .pb(if narrow { px(18.0) } else { px(22.0) })
        .bg(colors.inverse_header)
        .border_b(d.border)
        .border_color(colors.inverse_rule)
        .flex()
        .items_center()
        .justify_between()
        .gap(if narrow { d.gap } else { d.gap * 2. })
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(ty.badge)
                        .font_weight(ty.extrabold)
                        .text_color(colors.inverse_emphasis)
                        .child(format!("GAMEBANANA ／ MOD #{}", initial.id)),
                )
                .child(
                    div()
                        .w_full()
                        .min_w_0()
                        .mt(px(5.0))
                        .mb(px(1.0))
                        .flex()
                        .items_center()
                        .gap(d.gap)
                        .child(
                            div()
                                .debug_selector(|| "gb-detail-title".into())
                                .min_w_0()
                                .text_size(if narrow { ty.article_heading } else { ty.heading })
                                .line_height(if narrow {
                                    ty.compact_detail_heading_line
                                } else {
                                    ty.detail_heading_line
                                })
                                .font_weight(ty.semibold)
                                .text_color(colors.canvas)
                                .child(item.name.clone()),
                        )
                        .when(owned, |row| {
                            row.child(
                                render_accent_badge(theme, "你的 Mod")
                                    .flex_shrink_0()
                                    .relative()
                                    .top(px(2.))
                                    .text_size(ty.caption)
                                    .line_height(ty.caption_line)
                                    .font_weight(ty.semibold)
                                    .debug_selector(|| "gb-detail-owned".into()),
                            )
                        }),
                ),
        )
        .children(actions);

    let body: AnyElement = match &profile_state {
        DetailRequest::Loading => div()
            .flex_1()
            .min_h(px(250.0))
            .p(px(25.0))
            .bg(colors.inverse_panel)
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(d.block_gap)
            .text_size(ty.body)
            .text_color(colors.inverse_body)
            .child(spinning_loader_icon(26.0, colors.inverse_body, cx))
            .child("正在加载模组资料……")
            .into_any_element(),
        DetailRequest::Error(message) => {
            let err_msg = message.clone();
            div()
                .flex_1()
                .min_h(px(250.0))
                .p(px(25.0))
                .bg(colors.inverse_panel)
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(d.block_gap)
                .text_color(colors.inverse_body)
                .child(svg_icon(
                    "icons/triangle-alert.svg",
                    28.0,
                    colors.inverse_body,
                ))
                .child(
                    div()
                        .text_size(ty.base)
                        .font_weight(ty.semibold)
                        .text_color(colors.canvas)
                        .child("详情加载失败"),
                )
                .child(
                    div()
                        .max_w(px(600.0))
                        .text_size(ty.body)
                        .line_height(ty.label_line)
                        .text_center()
                        .text_color(colors.inverse_body)
                        .child(err_msg),
                )
                .child(
                    Button::new("gb-detail-retry-profile")
                        .label("重试")
                        .variant(ButtonVariant::Primary)
                        .disabled(!interactive)
                        .on_click(cx.listener(|this, _, _, cx| this.retry_gamebanana_profile(cx))),
                )
                .into_any_element()
        }
        DetailRequest::Ready(detail) => {
            render_detail_ready_body(app, library, detail, narrow, interactive, cx).into_any_element()
        }
    };

    Some(
        div()
            .id("gb-detail-dialog-overlay")
            .absolute()
            .inset_0()
            .bg(overlay_bg)
            .flex()
            .items_center()
            .justify_center()
            .p(if narrow { px(16.0) } else { px(20.0) })
            .when(interactive, |overlay| {
                overlay.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.close_gamebanana_detail(cx);
                    }),
                )
            })
            .child(
                div()
                    .relative()
                    .top(px(panel_offset_y))
                    .opacity(progress)
                    .w(px(panel_w))
                    .h(px(panel_h))
                    .rounded(d.dialog_radius)
                    .overflow_hidden()
                    .bg(colors.inverse_panel)
                    .text_color(colors.canvas)
                    .border(d.border * 2.)
                    .border_color(colors.inverse_border)
                    .shadow(theme.elevation.overlay_shadow.to_vec())
                    .flex()
                    .flex_col()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    .child(header)
                    .child(body),
            ),
    )
}

fn render_detail_ready_body(
    app: &mut CommunityPage,
    library: &gpui::Entity<LibraryPage>,
    detail: &GameBananaMod,
    narrow: bool,
    interactive: bool,
    cx: &mut Context<CommunityPage>,
) -> impl IntoElement + use<> {
    let theme = ThemeManager::current(cx);
    let updates_state = app.detail_updates.clone();
    let has_updates = matches!(&updates_state, DetailRequest::Ready(list) if !list.is_empty());
    let show_updates_section =
        !matches!(&updates_state, DetailRequest::Ready(list) if list.is_empty());

    let mut scroll = div()
        .id("gb-detail-scroll")
        .track_scroll(&app.detail_scroll)
        .flex_1()
        .min_h_0()
        .w_full()
        .overflow_y_scroll()
        .bg(theme.colors.inverse_panel)
        .text_size(theme.typography.body)
        .px(if narrow { px(18.0) } else { px(30.0) })
        .pt(if narrow { px(20.0) } else { px(26.0) })
        .pb(if narrow { px(30.0) } else { px(38.0) })
        .flex()
        .flex_col()
        .on_scroll(cx.listener(|this, _: &ScrollEvent, _, cx| {
            this.maybe_load_next_gamebanana_comments(cx);
        }));

    // 1. 模组信息概览（作者、4 格数据条、上传／修改／更新时间）
    scroll = scroll.child(render_overview_section(
        app,
        detail,
        has_updates,
        narrow,
        cx,
    ));

    // 2. 模组截图（3 列网格，点击打开灯箱）
    scroll = scroll.child(render_screenshots_section(
        app,
        detail,
        narrow,
        interactive,
        cx,
    ));

    // 3. 更新信息（加载中／错误／非空时展示；确认无更新时整块隐藏）
    if show_updates_section {
        scroll = scroll.child(render_updates_section(
            app,
            detail.id,
            &updates_state,
            interactive,
            cx,
        ));
    }

    // 4. 模组介绍 ＋ 可选安装说明
    scroll = scroll.child(render_description_section(app, detail, interactive, cx));

    // 5. 模组文件（本地版本、下载列表与归档文件）
    scroll = scroll.child(render_files_section(app, library, detail, narrow, interactive, cx));

    // 6. 用户评论（含递归嵌套回复与下滑自动加载）
    scroll = scroll.child(render_comments_section(
        app,
        detail,
        narrow,
        interactive,
        cx,
    ));

    scroll
}

fn render_overview_section(
    app: &mut CommunityPage,
    detail: &GameBananaMod,
    has_updates: bool,
    narrow: bool,
    cx: &mut Context<CommunityPage>,
) -> impl IntoElement+use<> {
    let theme = ThemeManager::current(cx);
    let ty = theme.typography;
    let d = theme.dimensions;
    let colors = theme.colors;
    let author_el = render_author(app, &detail.author, None, "overview", cx);

    let stats_items = [
        ("下载", detail.downloads),
        ("喜欢", cx.global::<Session>().gamebanana_account.like_count(detail)),
        ("浏览", detail.views),
        ("评论", detail.comments),
    ];
    let mut stats_row = div()
        .w_full()
        .rounded(d.panel_radius)
        .border(d.border)
        .border_color(colors.inverse_rule)
        .bg(colors.surface.opacity(0.016))
        .flex()
        .items_stretch();
    for (idx, (label, value)) in stats_items.into_iter().enumerate() {
        let mut cell = div()
            .flex_1()
            .min_w_0()
            .px(if narrow { px(12.0) } else { px(22.0) })
            .py(if narrow { px(12.0) } else { px(15.0) })
            .flex()
            .flex_col()
            .gap(d.compact_gap)
            .child(
                div()
                    .text_size(ty.caption)
                    .text_color(colors.inverse_text_muted)
                    .child(label),
            )
            .child(
                div()
                    .text_size(if narrow { ty.compact_metric } else { ty.metric })
                    .line_height(if narrow {
                        ty.compact_metric_line
                    } else {
                        ty.metric_line
                    })
                    .font_weight(ty.semibold)
                    .text_color(colors.canvas)
                    .child(format_number_zh(value)),
            );
        if idx > 0 {
            cell = cell.border_l(d.border).border_color(colors.inverse_rule);
        }
        stats_row = stats_row.child(cell);
    }

    let mut date_items: Vec<(&'static str, String)> =
        vec![("上传时间", format_unix_timestamp(detail.uploaded_at))];
    if detail.modified_at > 0 && detail.modified_at != detail.uploaded_at {
        date_items.push(("修改时间", format_unix_timestamp(detail.modified_at)));
    }
    if has_updates {
        date_items.push(("更新时间", format_unix_timestamp(detail.updated_at)));
    }

    let dates_row = if narrow {
        let mut col = div()
            .w_full()
            .mt(px(-4.0))
            .flex()
            .flex_col()
            .gap(d.control_gap);
        for (label, value) in date_items {
            col = col.child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(d.block_gap)
                    .child(
                        div()
                            .text_size(ty.hint)
                            .text_color(colors.inverse_text_subtle)
                            .child(label),
                    )
                    .child(
                        div()
                            .text_size(ty.caption)
                            .text_color(colors.inverse_body)
                            .child(value),
                    ),
            );
        }
        col
    } else {
        let mut row = div().w_full().mt(px(-4.0)).flex().gap(d.section_gap);
        let count = date_items.len();
        for (label, value) in date_items {
            row = row.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(d.small_gap)
                    .child(
                        div()
                            .text_size(ty.hint)
                            .text_color(colors.inverse_text_subtle)
                            .child(label),
                    )
                    .child(
                        div()
                            .text_size(ty.caption)
                            .text_color(colors.inverse_body)
                            .child(value),
                    ),
            );
        }
        for _ in count..3 {
            row = row.child(div().flex_1().min_w_0());
        }
        row
    };

    div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(d.group_gap)
        .child(author_el)
        .child(stats_row)
        .child(dates_row)
}

fn render_author(
    app: &mut CommunityPage,
    author: &GameBananaAuthor,
    mod_author: Option<&GameBananaAuthor>,
    id_suffix: &str,
    cx: &mut Context<CommunityPage>,
) -> impl IntoElement+use<> {
    let theme = &ThemeManager::snapshot(cx);
    let ty = theme.typography;
    let d = theme.dimensions;
    let colors = theme.colors;
    let is_comment = mod_author.is_some();
    let is_me = is_comment && cx.global::<Session>().gamebanana_account.is_me(author);
    let is_mod_author = mod_author.is_some_and(|owner| {
        if owner.id != 0 && author.id != 0 {
            owner.id == author.id
        } else {
            !owner.profile_url.is_empty() && owner.profile_url == author.profile_url
        }
    });
    let avatar_size = if is_comment { 34.0 } else { 42.0 };
    let avatar_img = (!author.avatar_url.is_empty())
        .then(|| app.request_image(&author.avatar_url, cx))
        .flatten();
    let initial_char = author
        .name
        .chars()
        .next()
        .map(|c| c.to_string())
        .unwrap_or_else(|| "?".to_string());

    let avatar = match avatar_img {
        Some(image) => div()
            .w(px(avatar_size))
            .h(px(avatar_size))
            .flex_shrink_0()
            .rounded_full()
            .overflow_hidden()
            .border(d.border)
            .border_color(colors.inverse_border)
            .child(img(image).size_full().rounded_full().object_fit(ObjectFit::Cover))
            .into_any_element(),
        None => div()
            .w(px(avatar_size))
            .h(px(avatar_size))
            .flex_shrink_0()
            .rounded_full()
            .border(d.border)
            .border_color(colors.inverse_border)
            .bg(colors.inverse_badge)
            .flex()
            .items_center()
            .justify_center()
            .text_size(if is_comment { ty.body } else { ty.base })
            .font_weight(ty.semibold)
            .text_color(colors.inverse_emphasis)
            .child(initial_char)
            .into_any_element(),
    };

    let name_el = div()
        .id(ElementId::from(format!("gb-author-{id_suffix}")))
        .debug_selector(|| format!("gb-author-{id_suffix}"))
        .min_w_0()
        .text_size(ty.subtitle)
        .font_weight(ty.semibold)
        .text_color(colors.inverse_heading)
        .when(!author.profile_url.is_empty(), |name| {
            let profile_url = author.profile_url.clone();
            name.cursor_pointer()
                .hover(|s| s.text_color(colors.inverse_link).underline())
                .on_click(move |_, _, _| open_external_url(&profile_url))
        })
        .child(author.name.clone());

    div()
        .min_w_0()
        .flex()
        .items_center()
        .gap(d.group_gap * 0.5)
        .child(avatar)
        .child(name_el)
        .when(is_me, |row| {
            row.child(
                render_accent_badge(theme, "你")
                    .flex_shrink_0()
                    .debug_selector(|| format!("gb-me-{id_suffix}")),
            )
        })
        .when(is_mod_author, |row| {
            row.child(
                render_accent_badge(theme, "作者")
                    .flex_shrink_0()
                    .debug_selector(|| format!("gb-owner-{id_suffix}")),
            )
        })
}

fn render_screenshots_section(
    app: &mut CommunityPage,
    detail: &GameBananaMod,
    narrow: bool,
    interactive: bool,
    cx: &mut Context<CommunityPage>,
) -> impl IntoElement + use<> {
    let theme = &ThemeManager::snapshot(cx);
    let d = theme.dimensions;
    let colors = theme.colors;
    let heading = render_section_heading(
        theme,
        "模组截图",
        Some(detail.screenshots.len().to_string()),
        None,
    );

    let content: AnyElement = if detail.screenshots.is_empty() {
        render_empty_text(theme, "作者没有提供截图。").into_any_element()
    } else {
        let cols = if narrow { 2 } else { 3 };
        let shot_h = if narrow { 145.0 } else { 190.0 };
        let mut grid = div().w_full().flex().flex_col().gap(d.block_gap);
        for (row_idx, chunk) in detail.screenshots.chunks(cols).enumerate() {
            let mut row = div().w_full().flex().gap(d.block_gap);
            for (col_idx, shot) in chunk.iter().enumerate() {
                let idx = row_idx * cols + col_idx;
                let image = app.request_image(&shot.url, cx).or_else(|| {
                    (!shot.thumbnail_url.is_empty() && shot.thumbnail_url != shot.url)
                        .then(|| app.request_image(&shot.thumbnail_url, cx))
                        .flatten()
                });
                let shot_key = format!("gb-detail-shot::{}::{idx}", detail.id);
                let shot_t = app.interaction_sample(&shot_key).hover_fast;
                let border_color = modstudio_ui_kit::motion::mix_color(
                    colors.inverse_panel_border,
                    colors.inverse_emphasis,
                    if interactive { shot_t } else { 0.0 },
                );
                // 原版 `.gamebanana-screenshots button:hover img { transform: scale(1.025); }`（180ms ease）
                let img_scale = if !interactive {
                    1.0
                } else {
                    1.0 + 0.025 * shot_t
                };
                let shot_key_hover = shot_key.clone();
                let tile = div()
                    .id(("gb-detail-shot", idx))
                    .flex_1()
                    .min_w_0()
                    .h(px(shot_h))
                    .bg(colors.inverse_media)
                    .border(d.border)
                    .border_color(border_color)
                    .overflow_hidden()
                    .when(interactive, |el| {
                        el.cursor_pointer()
                            .on_hover(cx.listener(move |this, &hovered: &bool, _, cx| {
                                let hover = ThemeManager::current(cx).motion.media_hover;
                                this.interactions.set_hover(
                                    &shot_key_hover,
                                    hovered,
                                    hover,
                                    hover,
                                    cx.background_executor().now(),
                                );
                                cx.notify();
                            }))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.open_gamebanana_lightbox(idx, cx);
                            }))
                    })
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(match image {
                        Some(img_data) => div()
                            .w(gpui_kit::relative(img_scale))
                            .h(gpui_kit::relative(img_scale))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(img(img_data).size_full().object_fit(ObjectFit::Contain))
                            .into_any_element(),
                        None => {
                            spinning_loader_icon(20.0, colors.inverse_border, cx).into_any_element()
                        }
                    });
                row = row.child(tile);
            }
            for _ in chunk.len()..cols {
                row = row.child(div().flex_1().min_w_0());
            }
            grid = grid.child(row);
        }
        grid.into_any_element()
    };

    render_detail_section(colors.inverse_rule, heading, content)
}

fn render_updates_section(
    app: &mut CommunityPage,
    mod_id: u64,
    updates_state: &DetailRequest<Vec<GameBananaUpdate>>,
    interactive: bool,
    cx: &mut Context<CommunityPage>,
) -> impl IntoElement + use<> {
    let theme = &ThemeManager::snapshot(cx);
    let d = theme.dimensions;
    let colors = theme.colors;
    let count_badge = match updates_state {
        DetailRequest::Ready(list) => Some(list.len().to_string()),
        _ => None,
    };
    let heading = render_section_heading(theme, "更新信息", count_badge, None);

    let content: AnyElement = match updates_state {
        DetailRequest::Loading => render_empty_text(theme, "正在加载更新信息……").into_any_element(),
        DetailRequest::Error(msg) => render_section_error(
            theme,
            "更新信息",
            msg,
            "gb-retry-updates",
            interactive,
            cx.listener(|this, _, _, cx| {
                this.retry_gamebanana_updates(cx);
            }),
        )
        .into_any_element(),
        DetailRequest::Ready(updates) => {
            let mut list = div()
                .w_full()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(d.control_gap)
                .text_size(theme.typography.label);
            for (index, update) in updates.iter().enumerate() {
                let collapse_key = format!("update:{}", update.id);
                let default_open = index == 0;
                let section_key = format!("update:{}", update.id);
                let combined_html =
                    build_update_translation_html(&update.description, &update.changes);
                let categories: Vec<String> =
                    update.changes.iter().map(|c| c.category.clone()).collect();
                let updated_at = update.uploaded_at.max(update.modified_at);
                let title = if !update.name.trim().is_empty() {
                    update.name.clone()
                } else if !update.version.trim().is_empty() {
                    update.version.clone()
                } else {
                    "模组更新".to_string()
                };

                let mut badges = Vec::new();
                if !update.version.trim().is_empty() {
                    badges.push(render_tag_badge(theme, &update.version).into_any_element());
                }
                if index == 0 {
                    badges.push(render_accent_badge(theme, "最新").into_any_element());
                }

                let trans_btn = render_translation_button(
                    app,
                    mod_id,
                    &section_key,
                    updated_at,
                    &combined_html,
                    interactive,
                    cx,
                );

                let has_body = !update.description.trim().is_empty() || !update.changes.is_empty();
                let body_el: AnyElement = if has_body {
                    render_translated_html_body(
                        app,
                        &section_key,
                        &combined_html,
                        Some(&categories),
                        cx,
                    )
                    .into_any_element()
                } else {
                    render_empty_text(theme, "作者没有填写更新说明。").into_any_element()
                };

                list = list.child(render_collapsible(
                    app,
                    &collapse_key,
                    title,
                    true,
                    badges,
                    Some(format_unix_timestamp(update.uploaded_at)),
                    trans_btn,
                    default_open,
                    interactive,
                    body_el,
                    cx,
                ));
            }
            list.into_any_element()
        }
    };

    render_detail_section(colors.inverse_rule, heading, content)
}

fn render_description_section(
    app: &mut CommunityPage,
    detail: &GameBananaMod,
    interactive: bool,
    cx: &mut Context<CommunityPage>,
) -> impl IntoElement + use<> {
    let theme = &ThemeManager::snapshot(cx);
    let ty = theme.typography;
    let d = theme.dimensions;
    let colors = theme.colors;
    let mod_updated_at = detail
        .uploaded_at
        .max(detail.modified_at)
        .max(detail.updated_at);

    let desc_trans_btn = (!detail.description.trim().is_empty())
        .then(|| {
            render_translation_button(
                app,
                detail.id,
                "description",
                mod_updated_at,
                &detail.description,
                interactive,
                cx,
            )
        })
        .flatten();

    let heading = render_section_heading(theme, "模组介绍", None, desc_trans_btn);

    let mut content = div().w_full().min_w_0().flex().flex_col();
    if detail.description.trim().is_empty() {
        content = content.child(render_empty_text(theme, "作者没有提供介绍。"));
    } else {
        content = content.child(render_translated_html_body(
            app,
            "description",
            &detail.description,
            None,
            cx,
        ));
    }

    if !detail.install_instructions.trim().is_empty() {
        let inst_btn = render_translation_button(
            app,
            detail.id,
            "instructions",
            mod_updated_at,
            &detail.install_instructions,
            interactive,
            cx,
        );
        content = content
            .child(
                div()
                    .w_full()
                    .mt(px(22.0))
                    .mb(px(12.0))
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
            .child(render_translated_html_body(
                app,
                "instructions",
                &detail.install_instructions,
                None,
                cx,
            ));
    }

    render_detail_section(colors.inverse_rule, heading, content.into_any_element())
}

fn render_local_versions(
    app: &CommunityPage,
    library: &LibraryPage,
    detail: &GameBananaMod,
    narrow: bool,
    interactive: bool,
    cx: &Context<CommunityPage>,
) -> Option<impl IntoElement + use<>> {
    let copies = library
        .mods
        .iter()
        .enumerate()
        .filter(|(_, item)| community_id(item) == Some(detail.id))
        .collect::<Vec<_>>();
    let count = copies.len();
    if count == 0 {
        return None;
    }
    let theme = ThemeManager::current(cx);
    let colors = theme.colors;
    let d = theme.dimensions;
    let ty = theme.typography;
    let mut rows = div().w_full().min_w_0().flex().flex_col();
    for (position, (index, item)) in copies.into_iter().enumerate() {
        let status = item.gamebanana.as_ref().map(|local| compare_release(local, detail));
        let local = item.gamebanana.as_ref().map_or("待确认", |local| local.label());
        let meta = match status {
            Some(UpdateStatus::Available(file) | UpdateStatus::Ignored(file)) => format!(
                "{local}  ·  最新版本  ·  {}  ·  更新于 {}",
                file.release(detail.id).label(),
                format_unix_timestamp(file.uploaded_at)
            ),
            Some(UpdateStatus::NewFiles) => format!("{local}  ·  有新文件，请选择对应版本。"),
            Some(UpdateStatus::Current) => format!("{local}  ·  已是最新"),
            Some(UpdateStatus::Unavailable) => format!("{local}  ·  暂无可用文件"),
            None => "待确认，请关联本地对应的文件。".into(),
        };
        let action = |key: &str, icon: &'static str, label: &'static str, action: UpdateAction| {
            Button::new(format!("gb-local-{key}-{index}"))
                .variant(ButtonVariant::Inverse)
                .icon(icon)
                .label(label)
                .disabled(!interactive)
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(CommunityEvent::Updates(action.clone()))))
        };

        let mut buttons = div().flex().flex_wrap().items_center().gap(d.gap);

        if !matches!(status, Some(UpdateStatus::Current)) {

            let can_update = matches!(status, Some(UpdateStatus::Available(_) | UpdateStatus::NewFiles));

            let update = action(
                "update",
                "icons/download.svg",
                "更新",
                UpdateAction::Update(item.name.clone()),
            );

            buttons = buttons.child(update.when(!can_update, |button| button.disabled(true)));
        }

        buttons = buttons.child(action(
            "switch",
            "icons/arrow-right-left.svg",
            "切换版本",
            UpdateAction::Switch(item.name.clone()),
        ));

        if matches!(status, Some(UpdateStatus::Available(_) | UpdateStatus::Ignored(_))) {
            let label = if matches!(status, Some(UpdateStatus::Ignored(_))) {
                "取消忽略"
            } else {
                "忽略此版本"
            };
            buttons = buttons.child(action(
                "ignore",
                "icons/triangle-alert.svg",
                label,
                UpdateAction::Ignore(item.name.clone()),
            ));
        } else if status.is_none() {
            buttons = buttons.child(action(
                "link",
                "icons/link.svg",
                "关联版本",
                UpdateAction::Manage(item.name.clone()),
            ));
        }
        let info = div()
            .debug_selector(|| format!("gb-local-info-{index}"))
            .min_w_0()
            .when(!narrow, |info| info.flex_1())
            .flex()
            .flex_col()
            .gap(d.padding * 0.5)
            .child(
                div()
                    .text_size(ty.body)
                    .font_weight(ty.semibold)
                    .text_color(colors.inverse_body)
                    .child(item.name.clone()),
            )
            .child(div().text_color(colors.inverse_text_subtle).text_size(ty.hint).child(meta));
        rows = rows.child(
            file_list_row(theme, position, count)
                .when(narrow, |row| row.flex_col().gap(d.gap))
                .child(info)
                .child(buttons),
        );
    }
    let count_tag = render_tag_badge(theme, &count.to_string()).into_any_element();
    Some(render_collapsible(
        app,
        "local-versions",
        "本地版本".into(),
        false,
        vec![count_tag],
        None,
        None,
        true,
        interactive,
        rows.into_any_element(),
        cx,
    ))
}

fn render_files_section(
    app: &CommunityPage,
    library: &gpui::Entity<LibraryPage>,
    detail: &GameBananaMod,
    narrow: bool,
    interactive: bool,
    cx: &mut Context<CommunityPage>,
) -> impl IntoElement + use<> {
    let theme = &ThemeManager::snapshot(cx);
    let total_files = detail.files.len() + detail.archived_files.len();
    let heading = render_section_heading(theme, "模组文件", Some(total_files.to_string()), None);
    let last_downloaded_file_id = app.download_marks.get(&detail.id).map(String::as_str);
    let mut stack = div()
        .debug_selector(|| "gb-files-content".into())
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(theme.dimensions.group_gap)
        .children(render_local_versions(app, library.read(cx), detail, narrow, interactive, cx));
    if total_files == 0 {
        stack = stack.child(render_empty_text(theme, "暂无可下载文件。"));
    }
    if !detail.files.is_empty() {
        stack = stack.child(render_file_list(
            detail,
            &detail.files,
            last_downloaded_file_id,
            "active",
            interactive,
            cx,
        ));
    }
    if !detail.archived_files.is_empty() {
        let archived_body = render_file_list(
            detail,
            &detail.archived_files,
            last_downloaded_file_id,
            "archived",
            interactive,
            cx,
        )
        .into_any_element();
        let count_tag = render_tag_badge(theme, &detail.archived_files.len().to_string()).into_any_element();
        stack = stack.child(render_collapsible(
            app,
            "archived-files",
            "归档文件".to_string(),
            false,
            vec![count_tag],
            None,
            None,
            false,
            interactive,
            archived_body,
            cx,
        ));
    }
    render_detail_section(theme.colors.inverse_rule, heading, stack.into_any_element())
}

fn file_list_row(theme: &ResolvedTheme, index: usize, total: usize) -> gpui::Div {
    let d = theme.dimensions;
    div()
        .w_full()
        .min_w_0()
        .flex()
        .items_start()
        .justify_between()
        .gap(d.section_gap)
        .when(index > 0, |row| row.pt(px(18.0)))
        .when(index + 1 < total, |row| {
            row.pb(px(18.0)).border_b(d.border).border_color(theme.colors.inverse_rule)
        })
}

fn render_file_list(
    detail: &GameBananaMod,
    files: &[GameBananaFile],
    last_downloaded_file_id: Option<&str>,
    group_tag: &str,
    interactive: bool,
    cx: &mut Context<CommunityPage>,
) -> impl IntoElement + use<> {
    let theme = &ThemeManager::snapshot(cx);
    let ty = theme.typography;
    let d = theme.dimensions;
    let colors = theme.colors;
    let mut list = div().w_full().min_w_0().flex().flex_col();
    let total = files.len();
    let default_mod_name = sanitize_directory_name(&detail.name);

    for (idx, file) in files.iter().enumerate() {
        let is_last_downloaded = last_downloaded_file_id == Some(file.id.as_str());

        let meta_line = if file.version.trim().is_empty() {
            format!(
                "{}  ·  {} 次下载",
                format_bytes(file.size_bytes),
                format_number_zh(file.download_count)
            )
        } else {
            format!(
                "{}  ·  {}  ·  {} 次下载",
                file.version.trim(),
                format_bytes(file.size_bytes),
                format_number_zh(file.download_count)
            )
        };

        let download = DownloadFile::gamebanana(detail, file);
        let mod_name_for_modal = default_mod_name.clone();
        let dl_btn = Button::new(format!("gb-dl-{group_tag}-{}", file.id))
            .label("下载")
            .icon("icons/download.svg")
            .variant(ButtonVariant::Primary)
            .disabled(!interactive || file.download_url.is_empty())
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.emit(CommunityEvent::ConfirmDownload(download.clone(), mod_name_for_modal.clone()));
            }));

        let mut info = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(d.padding * 0.5)
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_x(d.gap)
                    .gap_y(d.compact_gap)
                    .child(
                        div()
                            .text_size(ty.body)
                            .font_weight(ty.semibold)
                            .text_color(colors.inverse_body)
                            .child(file.name.clone()),
                    )
                    .when(is_last_downloaded, |row| {
                        row.child(render_accent_badge(theme, "上次下载"))
                    }),
            )
            .child(
                div()
                    .text_size(ty.hint)
                    .text_color(colors.inverse_text_subtle)
                    .child(meta_line),
            )
            .child(
                div()
                    .text_size(ty.hint)
                    .text_color(colors.inverse_text_subtle)
                    .child(format!(
                        "上传时间：{}",
                        format_unix_timestamp(file.uploaded_at)
                    )),
            );
        if !file.description.trim().is_empty() {
            info = info.child(
                div()
                    .w_full()
                    .min_w_0()
                    .mt(px(3.0))
                    .text_size(ty.label)
                    .line_height(ty.label_line)
                    .text_color(colors.inverse_body)
                    .child(file.description.clone()),
            );
        }

        list = list.child(file_list_row(theme, idx, total).child(info).child(dl_btn));
    }
    list
}

fn render_comments_section(
    app: &mut CommunityPage,
    detail: &GameBananaMod,
    narrow: bool,
    interactive: bool,
    cx: &mut Context<CommunityPage>,
) -> impl IntoElement+use<> {
    let theme = &ThemeManager::snapshot(cx);
    let ty = theme.typography;
    let d = theme.dimensions;
    let colors = theme.colors;
    let heading = render_section_heading(
        theme,
        "用户评论",
        Some(format_number_zh(detail.comments)),
        None,
    );

    let comments = app.detail_comments.clone();
    let next_page = app.detail_comments_next_page;
    let loading = app.detail_comments_loading;
    let error = app.detail_comments_error.clone();

    let mut content = div().w_full().min_w_0().flex().flex_col();
    if !comments.is_empty() {
        content = content.child(render_comment_thread(
            app,
            detail,
            &comments,
            narrow,
            interactive,
            cx,
        ));
    }

    if let Some(err_msg) = error {
        let label = if comments.is_empty() {
            "评论"
        } else {
            "更多评论"
        };
        content = content.child(
            div()
                .mt(if comments.is_empty() {
                    px(0.0)
                } else {
                    px(16.0)
                })
                .child(render_section_error(
                    theme,
                    label,
                    &err_msg,
                    "gb-retry-comments",
                    interactive,
                    cx.listener(|this, _, _, cx| {
                        this.retry_gamebanana_comments(cx);
                    }),
                )),
        );
    } else if next_page.is_none() {
        if comments.is_empty() {
            content = content.child(render_empty_text(theme, "暂无评论。"));
        }
    } else {
        let status_label = if next_page == Some(1) {
            "正在加载评论……"
        } else if loading {
            "正在加载更多评论……"
        } else {
            "继续下滑加载更多评论"
        };
        let can_click = interactive && !loading && next_page.is_some();
        content = content.child(
            div()
                .id("gb-comments-load-more")
                .w_full()
                .mt(if comments.is_empty() {
                    px(0.0)
                } else {
                    px(14.0)
                })
                .min_h(px(32.0))
                .py(d.gap)
                .flex()
                .items_center()
                .justify_center()
                .gap(d.gap)
                .text_size(ty.label)
                .text_color(colors.inverse_text_muted)
                .when(can_click, |el| {
                    el.cursor_pointer()
                        .hover(|s| s.text_color(colors.inverse_body))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.load_next_gamebanana_comments(cx);
                        }))
                })
                .when(loading, |el| {
                    el.child(spinning_loader_icon(14.0, colors.inverse_text_muted, cx))
                })
                .child(status_label),
        );
    }

    render_detail_section(colors.inverse_rule, heading, content.into_any_element())
}

fn render_comment_thread(
    app: &mut CommunityPage,
    detail: &GameBananaMod,
    comments: &[GameBananaComment],
    narrow: bool,
    interactive: bool,
    cx: &mut Context<CommunityPage>,
) -> impl IntoElement+use<> {
    let theme = ThemeManager::current(cx);
    let ty = theme.typography;
    let d = theme.dimensions;
    let colors = theme.colors;
    let mut thread = div().w_full().min_w_0().flex().flex_col();
    for (idx, comment) in comments.iter().enumerate() {
        let section_key = format!("comment:{}", comment.id);
        let updated_at = comment.uploaded_at.max(comment.edited_at);
        let author_el = render_author(
            app,
            &comment.author,
            Some(&detail.author),
            &format!("cmt-{}", comment.id),
            cx,
        );
        let trans_btn = render_translation_button(
            app,
            detail.id,
            &section_key,
            updated_at,
            &comment.content,
            interactive,
            cx,
        );
        let body_el = render_translated_html_body(app, &section_key, &comment.content, None, cx);

        let mut dates_row = div()
            .min_w_0()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_end()
            .gap_x(d.padding)
            .gap_y(d.small_gap)
            .text_size(ty.badge)
            .text_color(colors.inverse_text_subtle)
            .child(format!(
                "发布于 {}",
                format_unix_timestamp(comment.uploaded_at)
            ));
        if comment.edited_at > 0 {
            dates_row = dates_row.child(format!(
                "编辑于 {}",
                format_unix_timestamp(comment.edited_at)
            ));
        }

        let mut article = div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .when(idx > 0, |el| {
                el.mt(px(24.0))
                    .pt(px(24.0))
                    .border_t(d.border)
                    .border_color(colors.inverse_footer_rule)
            })
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .mb(px(14.0))
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_x(d.control_gap * 2.)
                    .gap_y(d.control_gap)
                    .child(author_el)
                    .child(
                        div()
                            .ml_auto()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap_x(d.control_gap * 2.)
                            .child(dates_row)
                            .when_some(trans_btn, |row, btn| row.child(div().flex_shrink_0().child(btn))),
                    ),
            )
            .child(body_el);

        if !comment.replies.is_empty() {
            article = article.child(
                div()
                    .min_w_0()
                    .mt(px(18.0))
                    .ml(if narrow { px(0.0) } else { px(15.0) })
                    .pl(if narrow { px(12.0) } else { px(22.0) })
                    .border_l(d.border * 2.)
                    .border_color(colors.inverse_panel_border)
                    .child(render_comment_thread(
                        app,
                        detail,
                        &comment.replies,
                        narrow,
                        interactive,
                        cx,
                    )),
            );
        }

        thread = thread.child(article);
    }
    thread
}

/// 渲染对齐原版 `AppCollapsible` 的暗色折叠面板（带 240ms `MotionOut` 箭头 90° 旋转）。
#[allow(clippy::too_many_arguments)]
fn render_collapsible(
    app: &CommunityPage,
    collapse_key: &str,
    title: String,
    large_title: bool,
    badges: Vec<AnyElement>,
    meta: Option<String>,
    action: Option<AnyElement>,
    default_open: bool,
    interactive: bool,
    body: AnyElement,
    cx: &Context<CommunityPage>,
) -> impl IntoElement + use<> {
    let theme = ThemeManager::current(cx);
    let ty = theme.typography;
    let d = theme.dimensions;
    let colors = theme.colors;
    let is_open = app.is_collapsible_open(collapse_key, default_open);
    let progress = app.collapsible_progress(collapse_key, default_open, app.frame_now);
    let chevron = svg_icon_transformed(
        "icons/chevron-right.svg",
        15.0,
        colors.inverse_text_muted,
        Transformation::rotate(radians(FRAC_PI_2 * progress)),
    );

    let key_for_click = collapse_key.to_string();
    let toggle_btn = div()
        .debug_selector(|| format!("gb-collapse-{collapse_key}"))
        .id(ElementId::from(format!("gb-collapse-{collapse_key}")))
        .role(gpui::Role::Button)
        .aria_label(title.clone())
        .aria_expanded(is_open)
        .flex_1()
        .min_w_0()
        .py(px(15.0))
        .pl(px(16.0))
        .pr(if action.is_some() { px(8.0) } else { px(16.0) })
        .when(interactive, |el| {
            el.cursor_pointer()
                .focusable()
                .tab_stop(true)
                .focus_visible(|style| style.shadow(d.focus_ring(colors.canvas)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.toggle_collapsible(key_for_click.clone(), default_open, cx);
                    cx.notify();
                }))
        })
        .flex()
        .flex_wrap()
        .items_center()
        .gap(d.inline_gap)
        .child(chevron)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(d.inline_gap)
                .child(
                    div()
                        .text_size(if large_title { ty.emphasis } else { ty.body })
                        .font_weight(ty.semibold)
                        .text_color(colors.canvas)
                        .child(title),
                )
                .children(badges),
        )
        .when_some(meta, |row, meta_text| {
            row.child(
                div()
                    .ml_auto()
                    .flex_shrink_0()
                    .text_size(ty.hint)
                    .text_color(colors.inverse_text_muted)
                    .child(meta_text),
            )
        });

    let header_row = div()
        .w_full()
        .min_w_0()
        .flex()
        .items_center()
        .child(toggle_btn)
        .when_some(action, |row, act| {
            row.child(div().pr(px(16.0)).flex_shrink_0().child(act))
        });

    div()
        .w_full()
        .min_w_0()
        .rounded(d.panel_radius)
        .border(d.border)
        .border_color(colors.inverse_rule)
        .bg(colors.surface.opacity(0.012))
        .overflow_hidden()
        .flex()
        .flex_col()
        .child(header_row)
        .when(is_open, |panel| {
            panel.child(
                div()
                    .w_full()
                    .min_w_0()
                    .p(px(18.0))
                    .border_t(d.border)
                    .border_color(colors.inverse_rule)
                    .child(body),
            )
        })
}

fn render_translation_button(
    app: &CommunityPage,
    mod_id: u64,
    section_key: &str,
    updated_at: u64,
    html: &str,
    interactive: bool,
    cx: &mut Context<CommunityPage>,
) -> Option<AnyElement> {
    if extract_translatable_text(html).is_empty() {
        return None;
    }
    let state = app.detail_translations.get(section_key);
    let loading = state.is_some_and(|s| s.loading);
    let is_translated = state.is_some_and(|s| s.translated_html.is_some() && s.show_translation);

    let button = Button::new(format!("gb-trans-{section_key}"))
        .variant(ButtonVariant::Inverse)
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
    let key_owned = section_key.to_string();
    let html_owned = html.to_string();
    Some(
        button
            .on_click(cx.listener(move |this, _, _, cx| {
                this.toggle_or_translate_section(mod_id, key_owned.clone(), updated_at, html_owned.clone(), cx);
            }))
            .into_any_element(),
    )
}

fn render_translated_html_body(
    app: &mut CommunityPage,
    section_key: &str,
    source_html: &str,
    update_categories: Option<&[String]>,
    cx: &mut Context<CommunityPage>,
) -> impl IntoElement + use<> {
    let theme = ThemeManager::snapshot(cx);
    let ty = theme.typography;
    let colors = theme.colors;
    let error = app
        .detail_translations
        .get(section_key)
        .and_then(|s| s.error.clone());
    let blocks = get_or_parse_section_blocks(app, section_key, source_html);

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
    wrap.child(render_rich_blocks(
        &theme,
        &blocks,
        section_key,
        update_categories,
        Some((app, cx)),
    ))
}

fn get_or_parse_section_blocks(
    app: &mut CommunityPage,
    section_key: &str,
    source_html: &str,
) -> Rc<[RichBlock]> {
    let entry = app
        .detail_translations
        .entry(section_key.to_string())
        .or_default();
    if entry.show_translation
        && let Some(trans_html) = entry.translated_html.as_deref()
    {
        let key = (trans_html.len(), hash_html(trans_html));
        if entry.cached_trans_key != Some(key) {
            entry.cached_trans_blocks = parse_safe_html(trans_html).into();
            entry.cached_trans_key = Some(key);
        }
        return entry.cached_trans_blocks.clone();
    }

    let key = (source_html.len(), hash_html(source_html));
    if entry.cached_orig_key != Some(key) {
        entry.cached_orig_blocks = parse_safe_html(source_html).into();
        entry.cached_orig_key = Some(key);
    }
    entry.cached_orig_blocks.clone()
}

fn render_detail_section(
    rule: gpui::Hsla,
    heading: impl IntoElement,
    content: AnyElement,
) -> impl IntoElement {
    div()
        .w_full()
        .min_w_0()
        .mt(px(27.0))
        .pt(px(30.0))
        .border_t_1()
        .border_color(rule)
        .flex()
        .flex_col()
        .child(heading)
        .child(content)
}

fn render_section_heading(
    theme: &ResolvedTheme,
    title: &'static str,
    badge: Option<String>,
    action: Option<AnyElement>,
) -> impl IntoElement + use<> {
    let colors = &theme.colors;
    let ty = theme.typography;
    let d = theme.dimensions;
    div()
        .w_full()
        .min_w_0()
        .mb(px(18.0))
        .flex()
        .items_center()
        .gap(d.control_gap)
        .child(
            div()
                .w(px(3.0))
                .h(px(17.0))
                .flex_shrink_0()
                .bg(colors.inverse_accent),
        )
        .child(
            div()
                .text_size(ty.subtitle)
                .font_weight(ty.semibold)
                .text_color(colors.inverse_heading)
                .child(title),
        )
        .when_some(badge, |row, count| {
            row.child(
                div()
                    .px(px(7.0))
                    .py(px(1.0))
                    .rounded(d.badge_radius)
                    .border(d.border)
                    .border_color(colors.inverse_panel_border)
                    .text_size(ty.hint)
                    .text_color(colors.inverse_emphasis)
                    .child(count),
            )
        })
        .when_some(action, |row, act| row.child(div().ml_auto().child(act)))
}

fn render_tag_badge(theme: &ResolvedTheme, label: &str) -> impl IntoElement + use<> {
    let colors = &theme.colors;
    let ty = theme.typography;
    let d = theme.dimensions;
    div()
        .px(px(7.0))
        .py(px(2.0))
        .rounded(d.badge_radius)
        .border(d.border)
        .border_color(colors.inverse_panel_border)
        .text_size(ty.badge)
        .text_color(colors.inverse_emphasis)
        .child(label.to_string())
}

fn render_accent_badge(theme: &ResolvedTheme, label: &'static str) -> gpui::Div {
    let colors = &theme.colors;
    let ty = theme.typography;
    let d = theme.dimensions;
    div()
        .px(px(7.0))
        .py(px(2.0))
        .rounded(d.badge_radius)
        .border(d.border)
        .border_color(colors.inverse_accent)
        .bg(colors.inverse_accent.opacity(0.1))
        .text_size(ty.badge)
        .text_color(colors.inverse_link)
        .child(label)
}

fn render_empty_text(theme: &ResolvedTheme, text: &str) -> impl IntoElement + use<> {
    let colors = &theme.colors;
    let ty = theme.typography;
    div()
        .w_full()
        .min_w_0()
        .line_height(ty.empty_line)
        .text_color(colors.inverse_text_muted)
        .child(text.to_string())
}

fn render_section_error<F>(
    theme: &ResolvedTheme,
    label: &'static str,
    message: &str,
    btn_id: &'static str,
    interactive: bool,
    on_retry: F,
) -> impl IntoElement + use<F>
where
    F: Fn(&gpui_kit::ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
{
    let d = theme.dimensions;
    div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .items_start()
        .gap(d.control_gap)
        .child(render_empty_text(
            theme,
            &format!("{label}加载失败：{message}"),
        ))
        .child(
            Button::new(btn_id)
                .label(format!("重试{label}"))
                .size(ButtonSize::Small)
                .disabled(!interactive)
                .on_click(on_retry),
        )
}

/// 渲染 GameBanana 截图预览灯箱（位于模组详情弹窗之上，支持适应窗口／原始尺寸切换与键盘左右翻页）。
pub fn render_gamebanana_lightbox_overlay(
    app: &mut CommunityPage,
    vw: f32,
    vh: f32,
    cx: &mut Context<CommunityPage>,
) -> Option<impl IntoElement + use<>> {
    let theme = &ThemeManager::snapshot(cx);
    let ty = theme.typography;
    let d = theme.dimensions;
    let colors = theme.colors;
    let now = app.frame_now;
    let frame = app.lightbox_presence.sample(now)?;
    let DetailRequest::Ready(detail) = app.detail_profile.clone() else {
        return None;
    };
    if detail.screenshots.is_empty() {
        return None;
    }

    let total = detail.screenshots.len();
    let idx = (*frame.value).min(total - 1);
    let shot = &detail.screenshots[idx];
    let interactive = !frame.exiting;
    let progress = fade(frame.progress);
    let overlay_bg = colors.overlay.opacity(progress);
    let panel_offset_y = if frame.exiting {
        0.0
    } else {
        (1.0 - progress) * 8.0
    };
    let original_size = app.lightbox_original_size;
    let img_info = app.request_image_info(&shot.url, cx);

    let narrow = vw <= 720.0;
    let panel_w = 1800.0_f32.min((vw - 64.0).max(320.0));
    let panel_h = 1040.0_f32.min((vh - 120.0).max(280.0));

    let canvas: AnyElement = match img_info {
        Some(info) if original_size => div()
            .id("gb-lightbox-canvas-original")
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_scroll()
            .bg(colors.lightbox)
            .child(
                div()
                    .id("gb-lightbox-img-toggle")
                    .w(px(info.width.max(1) as f32))
                    .h(px(info.height.max(1) as f32))
                    .flex_shrink_0()
                    .when(interactive, |el| {
                        el.cursor_pointer().on_click(cx.listener(|this, _, _, cx| {
                            this.lightbox_original_size = !this.lightbox_original_size;
                            cx.notify();
                        }))
                    })
                    .child(img(info.image).size_full().object_fit(ObjectFit::Contain)),
            )
            .into_any_element(),
        Some(info) => div()
            .id("gb-lightbox-canvas-fit")
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .bg(colors.lightbox)
            .when(interactive, |el| {
                el.cursor_pointer().on_click(cx.listener(|this, _, _, cx| {
                    this.lightbox_original_size = !this.lightbox_original_size;
                    cx.notify();
                }))
            })
            .flex()
            .items_center()
            .justify_center()
            .child(img(info.image).size_full().object_fit(ObjectFit::Contain))
            .into_any_element(),
        None => div()
            .flex_1()
            .min_h_0()
            .w_full()
            .bg(colors.lightbox)
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(d.control_gap)
            .text_size(ty.body)
            .text_color(colors.inverse_text_muted)
            .child(spinning_loader_icon(24.0, colors.inverse_text_muted, cx))
            .child("正在加载高清截图……")
            .into_any_element(),
    };

    let navigate = |id: &'static str, label: &'static str, delta| {
        Button::new(id)
            .variant(ButtonVariant::Inverse)
            .label(label)
            .disabled(!interactive || total < 2)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.step_gamebanana_lightbox(delta, cx);
            }))
    };
    Some(
        div()
            .id("gb-lightbox-overlay")
            .absolute()
            .inset_0()
            .bg(overlay_bg)
            .flex()
            .items_center()
            .justify_center()
            .p(px(16.0))
            .when(interactive, |overlay| {
                overlay.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.close_gamebanana_lightbox(cx);
                    }),
                )
            })
            .child(
                div()
                    .relative()
                    .top(px(panel_offset_y))
                    .opacity(progress)
                    .mt(px(35.0))
                    .w(px(panel_w))
                    .h(px(panel_h))
                    .rounded(d.dialog_radius)
                    .overflow_hidden()
                    .bg(colors.inverse_media)
                    .text_color(colors.inverse_heading)
                    .border(d.border * 2.)
                    .border_color(colors.inverse_panel_border)
                    .shadow(theme.elevation.overlay_shadow.to_vec())
                    .flex()
                    .flex_col()
                    .gap(d.padding)
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    .child(
                        div()
                            .flex_shrink_0()
                            .px(px(30.0))
                            .pt(px(23.0))
                            .pb(px(20.0))
                            .bg(colors.inverse_header)
                            .border_b(d.border)
                            .border_color(colors.inverse_rule)
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(d.gap * 2.)
                            .child(
                                div()
                                    .text_size(ty.preview_heading)
                                    .font_weight(ty.semibold)
                                    .text_color(colors.canvas)
                                    .child("截图预览"),
                            )
                            .child(
                                div()
                                    .text_size(ty.caption)
                                    .text_color(colors.inverse_text_muted)
                                    .child(format!(
                                        "{} ／ {total}  ·  点击图片切换原始尺寸",
                                        idx + 1
                                    )),
                            ),
                    )
                    .child(canvas)
                    .child(
                        div()
                            .flex_shrink_0()
                            .px(px(20.0))
                            .pb(px(18.0))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(d.dialog_padding * 0.5)
                            .child(navigate("gb-lightbox-prev", "上一张", -1))
                            .child(
                                div()
                                    .text_size(if narrow { ty.badge } else { ty.caption })
                                    .text_color(colors.inverse_text_muted)
                                    .child(if original_size {
                                        "原始尺寸"
                                    } else {
                                        "适应窗口"
                                    }),
                            )
                            .child(navigate("gb-lightbox-next", "下一张", 1)),
                    ),
            ),
    )
}

#[cfg(test)]
#[path = "../../tests/features/community/detail.rs"]
mod tests;
