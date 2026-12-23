use gpui::prelude::FluentBuilder as _;
use gpui::{
    Context,
    InteractiveElement as _,
    IntoElement,
    MouseButton,
    ParentElement as _,
    Pixels,
    Render,
    StatefulInteractiveElement as _,
    Styled as _,
    Window,
    div,
    px,
};
use modstudio_mods::BatchModAction;
use modstudio_mods::logic::{ALL_CATEGORY, OTHER_CATEGORY};
use modstudio_mods::repository::RandomSetting;
use modstudio_ui_kit::button::{Button, ButtonSize, ButtonVariant};
use modstudio_ui_kit::category::Ripple;
use modstudio_ui_kit::form::{TextInput, Toggle, ToggleKind};
use modstudio_ui_kit::motion::{InteractionHost as _, InteractionSample, content_in_offset_y, fade};
use modstudio_ui_kit::navigation::{NavigationIcon, NavigationItem};
use modstudio_ui_kit::theme::{ResolvedTheme, ThemeManager};
use modstudio_ui_kit::tokens::Colors;

use super::motion::ModStatusKind;
use super::{ESTIMATED_GROUP_GAP, LibraryEvent, LibraryPage, StatusFilter};
use crate::app::Session;
use crate::app::updates::{UpdateAction, VersionState};
use crate::app::modals::ActiveModal;
use crate::app::sidebar::{render_sidebar, sidebar_layout};
use crate::assets::svg_icon;
use crate::graphics::{GroupBorders, GroupHeadingAction, trapezoid_group_heading};

impl Render for LibraryPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = render_mod_library_view(self, cx);
        if self.visible && self.has_pending_motion(self.frame_now) {
            window.request_animation_frame();
        }
        body
    }
}
fn render_mod_library_view(
    app: &mut LibraryPage,
    cx: &mut Context<LibraryPage>,
) -> impl IntoElement + use<> {
    let search_lower = app.search_input.read(cx).value().trim().to_lowercase();
    let now = app.frame_now;
    app.ensure_derived_cache(
        Session::config(cx),
        ThemeManager::current(cx),
        &search_lower,
        now,
    );

    let sidebar = render_category_sidebar(app, cx);
    let library = if Session::config(cx).library_ready() {
        render_mod_list(app, &search_lower, cx).into_any_element()
    } else {
        let theme = ThemeManager::current(cx);
        let config = Session::config(cx);
        div()
            .flex_1()
            .h_full()
            .flex()
            .items_center()
            .bg(theme.colors.page)
            .child(render_empty_library_state(
                theme,
                "尚未配置模组库",
                if config.game.supports_library() {
                    "请在「设置」的「通用」中选择模组安装目录和模组备份目录。"
                } else {
                    "当前游戏的模组适配规则待补充，请检查 game.ini。"
                },
                None,
                1.,
            ))
            .into_any_element()
    };

    sidebar_layout("library-layout", sidebar, library, cx)
}

fn render_category_sidebar(
    app: &mut LibraryPage,
    cx: &mut Context<LibraryPage>,
) -> impl IntoElement + use<> {
    let now = app.frame_now;
    let enter_progress = app.sidebar_enter.sample(now);
    let selected = app.selected_category.as_str();
    let categories = &app.index.normalized;
    if app.visible {
        app.avatars
            .preload(categories.iter().map(String::as_str), cx);
    }
    let ripple = app.ripple.as_ref();
    let theme = ThemeManager::current(cx);
    let entry = |id, name: &str, label: &str, icon| {
        let paint = theme.category(name);
        let target = name.to_owned();
        let on_select = cx.listener(move |this, &origin: &gpui::Point<Pixels>, _, cx| {
            let now = cx.background_executor().now();
            this.ripple = paint.map(|_| (target.clone(), Ripple { origin, start: now }));
            cx.emit(LibraryEvent::SelectCategory(target.clone()));
            cx.notify();
        });
        NavigationItem::new(id, label.to_owned())
            .icon(icon)
            .count(app.index.category_counts.get(name).copied().unwrap_or(0))
            .selected(selected == name)
            .when_some(paint, |item, paint| {
                let ripple = ripple
                    .filter(|(key, _)| key == name)
                    .map(|(_, ripple)| *ripple);
                item.category(paint, ripple)
            })
            .on_select(on_select)
    };
    let mut items = Vec::with_capacity(categories.len());
    for name in categories {
        let icon = match app.avatars.get(name) {
            Some(img) => NavigationIcon::Avatar(img),
            None => NavigationIcon::Svg("icons/blocks.svg"),
        };
        items.push(entry(format!("cat-item-{name}"), name, name, icon));
    }

    let footer_items = vec![
        entry(
            "cat-footer-other".to_owned(),
            OTHER_CATEGORY,
            OTHER_CATEGORY,
            NavigationIcon::Svg("icons/blocks.svg"),
        ),
        entry(
            "cat-footer-all".to_owned(),
            ALL_CATEGORY,
            "全部模组",
            NavigationIcon::Svg("icons/blocks.svg"),
        ),
    ];

    render_sidebar(
        "mod-category-sidebar-scroll",
        items,
        footer_items,
        Some("暂无角色分类"),
        enter_progress,
        now,
        &mut app.sidebar_motion,
        cx,
    )
}

fn render_mod_list(
    app: &LibraryPage,
    search: &str,
    cx: &mut Context<LibraryPage>,
) -> impl IntoElement + use<> {
    let theme = &ThemeManager::snapshot(cx);
    let ty = theme.typography;
    let d = theme.dimensions;
    let now = app.frame_now;
    let colors = theme.colors;
    let category = app.selected_category.clone();
    let heading_title = if category == ALL_CATEGORY {
        "全部模组".to_string()
    } else {
        category.clone()
    };
    let status_filter = app.status_filter;
    let selected_batch = &app.selected_batch;
    let selection_mode = !selected_batch.is_empty();

    let cache = &app.cache;
    let count_all = cache.count_all;
    let count_installed = cache.count_installed;
    let count_not_installed = cache.count_not_installed;
    let count_invalid = cache.count_invalid;
    let supports_updates = Session::config(cx).game.gamebanana_id.is_some();
    let check_updates = Button::new("mod-check-updates")
        .label(
            if app.checking_updates {
                "检查中…"
            } else {
                "检查更新"
            },
        )
        .disabled(app.checking_updates || app.scanning)
        .on_click(cx.listener(|_, _, _, cx| cx.emit(LibraryEvent::Updates(UpdateAction::CheckAll))));
    let update_all = Button::new("mod-update-all")
        .label("全部更新")
        .disabled(
            cx.global::<Session>().busy_activity.is_some()
                || app.checking_updates
                || app.scanning
                || !app.versions.values().any(VersionState::available),
        )
        .on_click(cx.listener(|_, _, _, cx| cx.emit(LibraryEvent::Updates(UpdateAction::UpdateAll))));

    let header_p = app.header_enter.sample(now);
    let header_opacity = fade(header_p);
    let header_offset_y = content_in_offset_y(header_p);

    let busy = cx.global::<Session>().busy_activity.is_some();
    let install_all_btn = Button::new("mod-install-all")
        .variant(ButtonVariant::Primary)
        .label("全部安装")
        .disabled(busy)
        .on_click(cx.listener(|_, _, _, cx| cx.emit(LibraryEvent::SetCategoryInstalled(true))));
    let uninstall_all_btn = Button::new("mod-uninstall-all")
        .label("全部卸载")
        .disabled(busy)
        .on_click(cx.listener(|_, _, _, cx| cx.emit(LibraryEvent::SetCategoryInstalled(false))));
    let refresh_btn = Button::new("mod-rescan")
        .icon_only("icons/refresh-cw.svg", "重新扫描模组库")
        .spin_icon(app.is_rescan_spinning(now))
        .on_click(cx.listener(|this, _, _, cx| {
            this.trigger_rescan_spin(cx.background_executor().now(), cx);
            this.force_package_check = true;
            this.refresh_mod_library(None, cx);
            cx.notify();
        }));
    let search_row = div()
        .flex()
        .items_center()
        .gap(d.gap)
        .child(TextInput::new(&app.search_input).leading_icon("icons/search.svg"))
        .when(supports_updates, |row| row.child(check_updates).child(update_all))
        .child(install_all_btn)
        .child(uninstall_all_btn)
        .child(refresh_btn);

    let filter_pill = |id: &'static str,
                       label: &'static str,
                       count: usize,
                       target: StatusFilter,
                       sample: InteractionSample,
                       cx: &mut Context<LibraryPage>| {
        let active = status_filter == target;
        let bg = if active {
            modstudio_ui_kit::motion::mix_color(
                colors.accent,
                colors.accent_hover,
                sample.hover_fast,
            )
        } else {
            modstudio_ui_kit::motion::mix_color(
                colors.surface_hover,
                colors.surface_pressed,
                sample.hover_fast,
            )
        };
        let press_inset = sample.press_inset();
        div()
            .id(id)
            .relative()
            .h(px(30.0))
            .px(px(13.0))
            .rounded(d.control_radius)
            .cursor_pointer()
            .on_hover(LibraryPage::bind_hover(cx, id))
            .on_mouse_down(MouseButton::Left, LibraryPage::bind_press_down(cx, id))
            .on_mouse_up(MouseButton::Left, LibraryPage::bind_press_up(cx, id))
            .on_click(cx.listener(move |this, _, _, cx| {
                if this.status_filter == target {
                    return;
                }
                this.status_filter = target;
                this.clear_batch_selection(cx.background_executor().now());
                this.mark_filter_changed();
                cx.notify();
            }))
            .flex()
            .items_center()
            .child(
                div()
                    .absolute()
                    .inset(px(press_inset))
                    .rounded(d.control_radius)
                    .bg(bg),
            )
            .child(
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .gap(d.gap)
                    .text_size(ty.caption)
                    .font_weight(ty.bold)
                    .text_color(if active { colors.surface } else { colors.text })
                    .child(label)
                    .child(count.to_string()),
            )
    };

    let f_all = filter_pill(
        "f-all",
        "全部",
        count_all,
        StatusFilter::All,
        app.interaction_sample("f-all"),
        cx,
    );
    let f_ins = filter_pill(
        "f-ins",
        "已安装",
        count_installed,
        StatusFilter::Installed,
        app.interaction_sample("f-ins"),
        cx,
    );
    let f_un = filter_pill(
        "f-un",
        "未安装",
        count_not_installed,
        StatusFilter::NotInstalled,
        app.interaction_sample("f-un"),
        cx,
    );
    let f_updates = filter_pill(
        "f-updates",
        "有更新",
        cache.count_updates,
        StatusFilter::Updates,
        app.interaction_sample("f-updates"),
        cx,
    );
    let f_inv = filter_pill(
        "f-inv",
        "失效",
        count_invalid,
        StatusFilter::Invalid,
        app.interaction_sample("f-inv"),
        cx,
    );

    let mut scroll = div()
        .id("mod-list-scroll")
        .relative()
        .flex_1()
        .min_h_0()
        .overflow_hidden()
        .pt(px(3.0))
        .pb(if selection_mode { px(110.0) } else { px(20.0) })
        .flex()
        .flex_col();

    let empty_p = app.empty_enter.sample(now);

    if let Some(warning) = &app.scan_warning {
        scroll = scroll.child(
            div()
                .flex_shrink_0()
                .p_2()
                .text_sm()
                .text_color(colors.danger)
                .child(warning.clone()),
        );
    }
    if app.scanning && app.mods.is_empty() {
        scroll = scroll.child(render_empty_library_state(
            theme,
            "正在扫描模组库……",
            "",
            None,
            empty_p,
        ));
    } else if app.backups_unavailable {
        scroll = scroll.child(render_empty_library_state(
            theme,
            "无法读取模组库",
            "请检查备份路径、访问权限及状态清单后重新扫描。",
            None,
            empty_p,
        ));
    } else if app.mods.is_empty() && app.scan_warning.is_some() {
        scroll = scroll.child(render_empty_library_state(
            theme,
            "扫描未完成",
            "请查看上方的读取错误。",
            None,
            empty_p,
        ));
    } else if cache.rows.is_empty() {
        let filtered = !search.is_empty() || status_filter != StatusFilter::All;
        let action_btn = if filtered {
            Button::new("empty-clear-filter")
                .label("清空筛选")
                .on_click(cx.listener(|this, _, window, cx| {
                    this.search_input
                        .update(cx, |s, cx| s.set_value(String::new(), window, cx));
                    this.status_filter = StatusFilter::All;
                    this.mark_filter_changed();
                    cx.notify();
                }))
        } else {
            Button::new("empty-import-mod")
                .label("导入模组")
                .variant(ButtonVariant::Primary)
                .disabled(busy)
                .on_click(cx.listener(|_, _, _, cx| {
                    cx.emit(LibraryEvent::PickArchives);
                }))
        };
        scroll = scroll.child(render_empty_library_state(
            theme,
            if filtered {
                "没有匹配的模组"
            } else {
                "该分类还没有模组"
            },
            if filtered {
                "试试其他搜索词，或清空筛选条件。"
            } else {
                "导入压缩包，开始整理当前游戏的模组。"
            },
            Some(action_btn),
            empty_p,
        ));
    } else {
        let state = app.row_list.clone();
        let previous_width = state.viewport_bounds().size.width;
        let estimate = cache.estimated_row_height;
        let view = cx.weak_entity();
        let borders = GroupBorders::default();
        let segments = borders.clone();
        scroll = scroll.child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .child(
                    gpui::list(state.clone(), move |index, _, cx| {
                        view.update(cx, |view, cx| {
                            render_mod_row(view, index, segments.clone(), cx)
                        })
                        .unwrap_or_else(|_| div().into_any_element())
                    })
                    .size_full(),
                )
                .child(borders.overlay(colors.card_border, d))
                .on_children_prepainted(move |_, _, _| {
                    // GPUI 首次排版和改宽时会清空未测行的高度，保留刚测出的行并补回其余估值。
                    if state.viewport_bounds().size.width != previous_width {
                        state.clone().with_uniform_item_height(estimate);
                    }
                }),
        );
    }

    // 底部居中悬浮暗墨批量操作胶囊（对齐 `.batch-surface`＋`MotionPresence` 300ms 回弹入场／160ms 淡出退场＋「标记失效」下拉菜单）
    let batch_bar = app.batch_bar_presence.sample(now).map(|frame| {
        let names = frame.value.clone();
        let count = names.len();
        let interactive = !frame.exiting;
        let bar_alpha = fade(frame.progress);
        let bar_offset_y = if frame.exiting {
            0.0
        } else {
            content_in_offset_y(frame.progress)
        };

        let button = |id: &'static str, icon: &'static str, label: &'static str| {
            Button::new(id)
                .label(label)
                .icon(icon)
                .size(ButtonSize::Small)
                .disabled(!interactive || busy)
        };
        let batch = |id, icon, label, action| {
            let targets = names.clone();
            button(id, icon, label).on_click(cx.listener(move |this, _, _, cx| {
                this.close_batch_invalid_menu(cx.background_executor().now());
                cx.emit(LibraryEvent::Batch(action, targets.to_vec()));
            }))
        };
        let b_all = button("batch-select-all", "icons/list-checks.svg", "全选")
            .disabled(!interactive)
            .on_click(cx.listener(move |this, _, _, cx| {
                let rows = &this.cache.rows;
                if !rows.is_empty()
                    && rows
                        .iter()
                        .all(|row| this.selected_batch.contains(&row.name))
                {
                    this.selected_batch.clear();
                } else {
                    this.selected_batch
                        .extend(rows.iter().map(|row| row.name.clone()));
                }
                this.sync_batch_presence(cx.background_executor().now());
                cx.notify();
            }));
        let b_ins = batch(
            "batch-ins",
            "icons/download.svg",
            "安装",
            BatchModAction::Install,
        );
        let b_un = batch(
            "batch-un",
            "icons/package-open.svg",
            "卸载",
            BatchModAction::Uninstall,
        );
        let b_re = batch(
            "batch-re",
            "icons/refresh-ccw.svg",
            "重新安装",
            BatchModAction::Reinstall,
        );
        let batch_anchor = app.batch_anchor.clone();
        let b_inv_group = div()
            .child(
                button("batch-inv-trigger", "icons/triangle-alert.svg", "标记失效")
                    .disclosure("批量标记失效", app.is_batch_invalid_menu_open())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.toggle_batch_invalid_menu(cx.background_executor().now());
                        cx.notify();
                    })),
            )
            .on_children_prepainted(move |bounds, _, _| batch_anchor.set(bounds[0]));
        let b_del = button("batch-del", "icons/trash.svg", "删除")
            .variant(ButtonVariant::Danger)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.close_batch_invalid_menu(cx.background_executor().now());
                cx.emit(LibraryEvent::Modal(
                    Box::new(ActiveModal::ConfirmBatchDelete {
                        mod_names: names.to_vec(),
                    }),
                    None,
                ));
            }));
        let b_cancel = button("batch-cancel", "icons/x.svg", "取消")
            .disabled(!interactive)
            .on_click(cx.listener(|this, _, _, cx| {
                this.clear_batch_selection(cx.background_executor().now());
                cx.notify();
            }));

        div()
            .absolute()
            .bottom(px(20.0 - bar_offset_y))
            .left_0()
            .right_0()
            .opacity(bar_alpha)
            .flex()
            .justify_center()
            .child(
                div()
                    .occlude()
                    .max_w_full()
                    .flex_wrap()
                    .justify_center()
                    .p(d.control_gap)
                    .rounded(d.dialog_radius)
                    .bg(colors.text)
                    .border(d.border)
                    .border_color(colors.inverse_border)
                    .flex()
                    .items_center()
                    .gap(d.small_gap)
                    .child(
                        div()
                            .px(d.gap)
                            .text_size(ty.caption)
                            .font_weight(ty.semibold)
                            .text_color(colors.canvas)
                            .child(format!("已选 {count} 个")),
                    )
                    .child(div().w(px(1.0)).h(px(20.0)).bg(colors.inverse_rule))
                    .child(b_all)
                    .child(b_ins)
                    .child(b_un)
                    .child(b_re)
                    .child(b_inv_group)
                    .child(b_del)
                    .child(div().w(px(1.0)).h(px(20.0)).bg(colors.inverse_rule))
                    .child(b_cancel),
            )
    });

    div()
        .relative()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .flex()
        .flex_col()
        .px(px(18.0))
        .pb(px(16.0))
        .bg(colors.page)
        .child(
            div()
                .relative()
                .top(px(header_offset_y))
                .opacity(header_opacity)
                .flex_shrink_0()
                .pt(px(18.0))
                .flex()
                .flex_col()
                .child(
                    div()
                        .min_h(px(74.0))
                        .pb(px(14.0))
                        .flex()
                        .flex_col()
                        .justify_end()
                        .child(
                            div()
                                .flex()
                                .items_end()
                                .gap(d.block_gap)
                                .child(
                                    div()
                                        .text_size(ty.display)
                                        .font_weight(ty.black)
                                        .line_height(ty.display_line)
                                        .text_color(colors.text)
                                        .child(heading_title),
                                )
                                .child(div().w(px(38.0)).h(px(4.0)).mb(px(8.0)).bg(colors.accent)),
                        )
                        .child(
                            div()
                                .mt(px(8.0))
                                .text_size(ty.caption)
                                .text_color(colors.text)
                                .child(format!(
                                    "{count_all} 个模组  ·  {count_installed} 个已安装"
                                )),
                        ),
                )
                .child(search_row)
                .child(
                    div()
                        .py(d.block_gap)
                        .pb(px(10.0))
                        .mb(px(6.0))
                        .border_b(d.border)
                        .border_color(colors.rule)
                        .flex()
                        .items_center()
                        .gap(d.small_gap)
                        .child(f_all)
                        .child(f_ins)
                        .child(f_un)
                        .child(f_inv)
                        .when(supports_updates, |row| row.child(f_updates)),
                ),
        )
        .child(scroll)
        .when_some(batch_bar, |root, bar| root.child(bar))
}

pub(super) fn modified_dot(id: String, size: Pixels, color: gpui::Hsla) -> impl IntoElement {

    div()
        .debug_selector(|| id.clone())
        .id(gpui::SharedString::from(id))
        .role(gpui::Role::Image)
        .aria_label("已修改")
        .size(size * 0.5)
        .flex_shrink_0()
        .rounded_full()
        .bg(color)
}

fn render_mod_row(
    app: &LibraryPage,
    index: usize,
    borders: GroupBorders,
    cx: &mut Context<LibraryPage>,
) -> gpui::AnyElement {
    let theme = ThemeManager::current(cx);
    let ty = theme.typography;
    let d = theme.dimensions;
    let colors = theme.colors;
    let Some(row) = app.cache.rows.get(index) else {
        return div().into_any_element();
    };
    let now = app.frame_now;
    let item = &app.mods[row.source];
    let indexed = &app.index.items[row.source];
    let display_name = app
        .cache
        .display_prefix
        .as_deref()
        .and_then(|prefix| item.name.strip_prefix(prefix))
        .unwrap_or(&item.name);
    let selected_batch = &app.selected_batch;
    let selected_mod = app.selected_mod_name.as_deref();
    let detail_open = app.is_detail_open();
    let busy = cx.global::<Session>().busy_activity.is_some();
    let group_alpha = fade(app.list_enter.item(now, row.group));
    let is_last = row.last;
    let is_active = detail_open && selected_mod == Some(item.name.as_str());
    let is_checked = selected_batch.contains(&item.name);

    let row_hover_key = format!("mod-row::{}", item.name);
    let row_sample = app.interaction_sample(&row_hover_key);

    // 列表错峰入场与同分类 FLIP 位移补间（FLIP 优先，避免叠加跳动）
    let (row_offset_y, row_alpha) =
        if let Some((flip_dy, flip_op)) = app.flip_tracker.sample(&item.name, now) {
            (flip_dy, flip_op)
        } else {
            let p = app.list_enter.item(now, row.position);
            (content_in_offset_y(p), fade(p))
        };

    // 原版 `.mod-row` 240ms 平滑背景过渡
    let row_bg = if is_active || is_checked {
        colors.row_selected
    } else {
        modstudio_ui_kit::motion::mix_color(colors.row, colors.row_hover, row_sample.hover_normal)
    };

    // 原版 `.mod-status` 状态变更 240ms 淡入与 140ms 颜色平滑过渡
    let status_kind = ModStatusKind::from_flags(item.installed, item.invalid);
    let (status_icon, status_text, target_status_color) = status_visual(&colors, status_kind);
    let (status_color, status_alpha) = if let Some((prev_kind, color_t, fade_alpha)) =
        app.status_tracker.sample(&item.name, now)
    {
        let (_, _, prev_color) = status_visual(&colors, prev_kind);
        (
            modstudio_ui_kit::motion::mix_color(prev_color, target_status_color, color_t),
            fade_alpha,
        )
    } else {
        (target_status_color, 1.0)
    };

    let name_for_open = item.name.clone();
    let name_for_check = item.name.clone();
    let name_for_ctx = item.name.clone();
    let installed = item.installed;
    let invalid = item.invalid;

    let (random_group, random_enabled) = app.random_group_state(&item.name, cx);
    let random_buttons = (random_enabled && !invalid)
        .then_some(random_group.as_deref())
        .flatten()
        .map(|group| {
            let pinned = app.is_random_next_launch(group, &item.name);
            let exclude_name = item.name.clone();
            let excluded = item.random_excluded;
            let action = if excluded { "恢复" } else { "禁用" };
            let exclude_button = Button::new(gpui::SharedString::from(format!(
                "mod-random-exclude-{}",
                item.name
            )))
            .size(ButtonSize::Small)
            .icon_only(
                "custom/dices-off.svg",
                format!("{action}「{}」的启动随机切换", item.name),
            )
            .toggled(excluded)
            .disabled(busy || pinned)
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.stop_propagation();
                cx.emit(LibraryEvent::ToggleRandomOnLaunch(
                    RandomSetting::ExcludeMod(exclude_name.clone()),
                    !excluded,
                ));
            }));

            let pin_group = group.to_owned();
            let pin_name = item.name.clone();
            let pin_label = if pinned {
                format!("取消「{}」的下次启用", item.name)
            } else {
                format!("将「{}」设为下次启用", item.name)
            };
            let pin_button = Button::new(gpui::SharedString::from(format!("mod-random-pin-{}", item.name)))
                .size(ButtonSize::Small)
                .icon_only("icons/pin.svg", pin_label)
                .toggled(pinned)
                .disabled(busy)
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.stop_propagation();
                    cx.emit(LibraryEvent::ToggleRandomOnLaunch(
                        RandomSetting::NextLaunch {
                            group:    pin_group.clone(),
                            mod_name: pin_name.clone(),
                        },
                        !pinned,
                    ));
                }));

            div()
                .id(gpui::SharedString::from(format!("mod-random-actions-{}", item.name)))
                .flex()
                .items_center()
                .flex_shrink_0()
                .gap(d.small_gap)
                .on_click(|_, _, cx| cx.stop_propagation())
                .child(exclude_button)
                .child(pin_button)
        });

    let install_button = (!random_enabled).then(|| {
        let name = item.name.clone();
        let label = if installed {
            "卸载"
        } else if invalid {
            "仍要安装"
        } else {
            "安装"
        };
        Button::new(gpui::SharedString::from(format!("mod-act-{name}")))
            .size(ButtonSize::Small)
            .variant(if installed || invalid {
                ButtonVariant::Secondary
            } else {
                ButtonVariant::Primary
            })
            .label(label)
            .disabled(busy)
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.stop_propagation();
                if installed {
                    cx.emit(LibraryEvent::Uninstall(name.clone()));
                } else {
                    cx.emit(LibraryEvent::Install(name.clone()));
                }
            }))
    });

    // 原版复选框：批量模式或已选中常显，平时随行悬停 140ms 平滑渐显
    let checkbox_alpha = if !selected_batch.is_empty() || is_checked {
        1.0
    } else {
        row_sample.hover_fast
    };
    let checkbox = Toggle::new(
        gpui::SharedString::from(format!("mod-check-{}", item.name)),
        ToggleKind::Checkbox,
        display_name.to_owned(),
    )
    .checked(is_checked)
    .row_reveal(checkbox_alpha)
    .on_change(cx.listener(move |this, &checked, _, cx| {
        if checked {
            this.selected_batch.insert(name_for_check.clone());
        } else {
            this.selected_batch.remove(&name_for_check);
        }
        this.sync_batch_presence(cx.background_executor().now());
        cx.notify();
    }));

    // 原版 `.mod-package-icon`（37×40px 框线包裹／整合包图标，悬停行 240ms --motion-out 上浮 -1px）
    let pkg_icon_shift_y = -row_sample.hover_normal;
    let pkg_icon_path = if indexed.bundle_badge.is_some() {
        "icons/layers.svg"
    } else {
        "icons/package.svg"
    };
    let package_icon = div()
        .relative()
        .top(px(pkg_icon_shift_y))
        .w(px(37.0))
        .h(px(40.0))
        .flex_shrink_0()
        .rounded(d.control_radius)
        .border(d.border)
        .border_color(colors.icon_border)
        .flex()
        .items_center()
        .justify_center()
        .child(svg_icon(pkg_icon_path, 23.0, colors.text));

    let row_el = div()
        .id(gpui::SharedString::from(row_hover_key.clone()))
        .debug_selector(|| format!("mod-row-{}", item.name))
        .relative()
        .top(px(row_offset_y))
        .opacity(row_alpha)
        .w_full()
        .min_h(px(66.0))
        .px(px(9.0))
        .py(d.control_gap)
        .bg(row_bg)
        .cursor_pointer()
        .on_hover(LibraryPage::bind_hover(cx, row_hover_key))
        .flex()
        .items_center()
        .gap(d.inline_gap)
        .when(!is_last, |el| {
            el.border_b(d.border).border_color(colors.rule)
        })
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                if busy {
                    return;
                }
                this.open_context_menu(
                    name_for_ctx.clone(),
                    ev.position.x.into(),
                    ev.position.y.into(),
                    cx.background_executor().now(),
                );
                cx.notify();
            }),
        )
        .on_click(cx.listener(move |this, _, _, cx| {
            let click_now = cx.background_executor().now();
            this.close_context_menu(click_now);
            if !this.selected_batch.is_empty() {
                if !this.selected_batch.remove(&name_for_open) {
                    this.selected_batch.insert(name_for_open.clone());
                }
                this.sync_batch_presence(click_now);
            } else {
                this.open_detail(name_for_open.clone(), click_now, cx);
            }
            cx.notify();
        }))
        .when(is_active, |el| {
            el.child(
                div()
                    .absolute()
                    .left_0()
                    .top_0()
                    .bottom_0()
                    .w(px(3.0))
                    .bg(colors.accent),
            )
        })
        .child(checkbox)
        .child(package_icon)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .ml(px(3.0))
                .flex()
                .flex_col()
                .gap(d.compact_gap)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(d.small_gap)
                        .when(app.modified.contains(&item.name), |title| {
                            title.child(
                                modified_dot(format!("mod-modified-{}", item.name), d.check_size, colors.warning),
                            )
                        })
                        .child(
                            div()
                                .debug_selector(|| format!("mod-name-{}", item.name))
                                .min_w_0()
                                .truncate()
                                .text_size(ty.emphasis)
                                .font_weight(ty.bold)
                                .text_color(colors.text)
                                .child(display_name.to_owned()),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .text_size(ty.badge)
                        .text_color(colors.text_muted)
                        .when_some(indexed.bundle_badge.clone(), |meta, badge| {
                            meta.child(
                                div()
                                    .mr(d.gap)
                                    .font_weight(ty.extrabold)
                                    .text_color(colors.accent)
                                    .child(badge),
                            )
                        })
                        .when_some(app.versions.get(&item.name), |meta, state| {
                            meta.child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_color(match state {
                                        VersionState::Ready(_) | VersionState::Choose => colors.accent,
                                        _ => colors.text_muted,
                                    })
                                    .child(state.label().to_owned()),
                            )
                            .child("  ·  ")
                        })
                        .child(div().min_w_0().truncate().child(indexed.meta_line.clone())),
                ),
        )
        .child(
            div()
                .opacity(status_alpha)
                .flex()
                .items_center()
                .gap(d.compact_gap)
                .flex_shrink_0()
                .text_size(ty.hint)
                .font_weight(ty.semibold)
                .text_color(status_color)
                .child(svg_icon(status_icon, 14.0, status_color))
                .child(status_text),
        )
        .when_some(app.versions.get(&item.name), |row, state| {
            let action = match state {
                VersionState::Ready(_) => UpdateAction::Update(item.name.clone()),
                VersionState::Choose => UpdateAction::Switch(item.name.clone()),
                VersionState::Unknown => UpdateAction::Manage(item.name.clone()),
                _ => return row,
            };
            row.child(
                div().flex().flex_col().flex_shrink_0().w(px(72.)).child(
                    Button::new(gpui::SharedString::from(format!("mod-update-{}", item.name)))
                        .size(ButtonSize::Small)
                        .variant(ButtonVariant::Secondary)
                        .label(if state.available() { "更新" } else { "选择版本" })
                        .disabled(busy || app.checking_updates)
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.stop_propagation();
                            cx.emit(LibraryEvent::Updates(action.clone()));
                        })),
                ),
            )
        })
        .when_some(random_buttons, |row, buttons| row.child(buttons))
        .when_some(install_button, |row, button| {
            row.child(div().flex().flex_col().flex_shrink_0().w(px(72.)).child(button))
        });

    let body = div()
        .w_full()
        .relative()
        .px(px(2.0))
        .when(row.position == 0, |el| el.pt(px(2.0)))
        .when(row.last, |el| el.pb(px(2.0)))
        .child(row_el)
        .child(borders.segment(row.group, group_alpha));

    div()
        .w_full()
        .opacity(group_alpha)
        .flex()
        .flex_col()
        .when(row.heading, |el| {
            let group = &app.index.groups[indexed.group];
            let label = if app.selected_category == ALL_CATEGORY
                && indexed.category != OTHER_CATEGORY
                && app.index.shared_group_names.contains(group)
            {
                format!("{}-{group}", indexed.category)
            } else {
                group.clone()
            };
            let action = random_group.map(|key| {
                let verb = if random_enabled { "关闭" } else { "开启" };
                let hover_key = format!("group-random::{key}");
                GroupHeadingAction {
                    id:            gpui::SharedString::from(format!("group-random-{key}")),
                    icon:          "icons/dices.svg",
                    aria_label:    gpui::SharedString::from(format!(
                        "{verb}分组「{key}」的启动随机切换"
                    )),
                    active:        random_enabled,
                    disabled:      busy,
                    sample:        app.interaction_sample(&hover_key),
                    on_hover:      Box::new(LibraryPage::bind_hover(cx, hover_key.clone())),
                    on_mouse_down: Box::new(LibraryPage::bind_press_down(cx, hover_key.clone())),
                    on_mouse_up:   Box::new(LibraryPage::bind_press_up(cx, hover_key)),
                    on_click:      Box::new(cx.listener(move |_, _, _, cx| {
                        cx.stop_propagation();
                        cx.emit(LibraryEvent::ToggleRandomOnLaunch(
                            RandomSetting::Group(key.clone()),
                            !random_enabled,
                        ));
                    })),
                }
            });
            el.child(trapezoid_group_heading(
                label,
                action,
                ThemeManager::current(cx),
            ))
        })
        .child(body)
        .when(row.last, |el| el.pb(px(ESTIMATED_GROUP_GAP)))
        .into_any_element()
}

fn render_empty_library_state(
    theme: &ResolvedTheme,
    title: &'static str,
    description: &'static str,
    action: Option<Button>,
    enter_progress: f32,
) -> impl IntoElement + use<> {
    let colors = &theme.colors;
    let ty = theme.typography;
    let d = theme.dimensions;
    let opacity = fade(enter_progress);
    let offset_y = content_in_offset_y(enter_progress);
    div()
        .relative()
        .top(px(offset_y))
        .opacity(opacity)
        .w_full()
        .min_h(px(280.0))
        .p(px(24.0))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(d.padding)
        .child(svg_icon("icons/blocks.svg", 42.0, colors.placeholder_icon))
        .child(
            div()
                .text_size(ty.empty_heading)
                .font_weight(ty.bold)
                .text_color(colors.text)
                .child(title),
        )
        .child(
            div()
                .text_size(ty.caption)
                .text_color(colors.text_muted)
                .child(description),
        )
        .when_some(action, |col, btn| col.child(btn))
}

fn status_visual(colors: &Colors, kind: ModStatusKind) -> (&'static str, &'static str, gpui::Hsla) {
    match kind {
        ModStatusKind::Invalid => ("icons/triangle-alert.svg", "已失效", colors.warning),
        ModStatusKind::Installed => ("icons/check.svg", "已安装", colors.success),
        ModStatusKind::Uninstalled => ("icons/circle.svg", "未安装", colors.text_muted),
    }
}
