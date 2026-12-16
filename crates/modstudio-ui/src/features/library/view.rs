use super::{ESTIMATED_GROUP_GAP, LibraryEvent, LibraryPage, StatusFilter};
use crate::app::{Session, modals::ActiveModal, sidebar::render_sidebar};
use crate::assets::svg_icon;
use crate::graphics::{GroupBorders, trapezoid_group_heading};
use crate::motion::{
    InteractionHost as _, InteractionSample, ModStatusKind, clamp_opacity, content_in_offset_y,
    stagger_delay,
};
use gpui::component::StyledExt as _;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    Context, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _, Pixels, Render,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use modstudio_mods::BatchModAction;
use modstudio_mods::logic::{ALL_CATEGORY, OTHER_CATEGORY};
use modstudio_ui_kit::button::{Button, ButtonSize, ButtonVariant};
use modstudio_ui_kit::category::Ripple;
use modstudio_ui_kit::form::{TextInput, Toggle, ToggleKind};
use modstudio_ui_kit::navigation::{NavigationIcon, NavigationItem};
use modstudio_ui_kit::theme::ThemeManager;
use modstudio_ui_kit::tokens::CategoryPaint;
use modstudio_ui_kit::tokens::Colors;
use std::time::{Duration, Instant};

impl Render for LibraryPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = render_mod_library_view(self, cx);
        if self.visible && self.has_pending_motion(self.frame_now, self.reduced_motion) {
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
    let reduced = app.reduced_motion;
    app.ensure_derived_cache(
        Session::config(cx),
        ThemeManager::current(cx),
        &search_lower,
        now,
        reduced,
    );

    let sidebar = render_category_sidebar(app, cx);
    let library = render_mod_list(app, &search_lower, cx);

    div()
        .relative()
        .flex()
        .size_full()
        .min_h_0()
        .child(sidebar)
        .child(library)
}

fn render_category_sidebar(
    app: &mut LibraryPage,
    cx: &mut Context<LibraryPage>,
) -> impl IntoElement + use<> {
    let now = app.frame_now;
    let reduced = app.reduced_motion;
    let enter_progress = app.sidebar_enter.sample(now, Duration::ZERO, reduced).0;
    let selected = app.selected_category.as_str();
    let cache = &app.cache;
    if app.visible {
        app.avatars.preload(
            cache
                .ordered_categories
                .iter()
                .map(|(name, _)| name.as_str()),
            cx,
        );
    }
    let ripple = app.ripple.as_ref();
    let entry = |id, name: &str, label: &str, icon, paint: Option<CategoryPaint>| {
        let target = name.to_owned();
        let on_select = cx.listener(move |this, &origin: &gpui::Point<Pixels>, _, cx| {
            let now = Instant::now();
            let changed = this.selected_category != target;
            this.selected_category.clone_from(&target);
            this.status_filter = StatusFilter::All;
            this.close_detail(now, this.reduced_motion);
            this.clear_batch_selection(this.reduced_motion);
            this.mark_filter_changed();
            if changed {
                this.trigger_entry_motion(now, this.reduced_motion);
            }
            this.ripple = paint.map(|_| (target.clone(), Ripple { origin, start: now }));
            cx.emit(LibraryEvent::SelectCategory(target.clone()));
            cx.notify();
        });
        NavigationItem::new(id, label.to_owned())
            .icon(icon)
            .count(cache.category_counts.get(name).copied().unwrap_or(0))
            .selected(selected == name)
            .when_some(paint, |item, paint| {
                let ripple = ripple
                    .filter(|(key, _)| key == name)
                    .map(|(_, ripple)| *ripple);
                item.category(paint, ripple)
            })
            .on_select(on_select)
    };
    let mut items = Vec::with_capacity(cache.ordered_categories.len());
    for (name, paint) in &cache.ordered_categories {
        let icon = match app.avatars.get(name) {
            Some(img) => NavigationIcon::Avatar(img),
            None => NavigationIcon::Svg("icons/blocks.svg"),
        };
        items.push(entry(format!("cat-item-{name}"), name, name, icon, *paint));
    }

    let footer_items = vec![
        entry(
            "cat-footer-other".to_owned(),
            OTHER_CATEGORY,
            OTHER_CATEGORY,
            NavigationIcon::Svg("icons/blocks.svg"),
            cache.footer_paints[0],
        ),
        entry(
            "cat-footer-all".to_owned(),
            ALL_CATEGORY,
            "全部模组",
            NavigationIcon::Svg("icons/blocks.svg"),
            cache.footer_paints[1],
        ),
    ];

    render_sidebar(
        "mod-category-sidebar-scroll",
        items,
        footer_items,
        Some("暂无角色分类"),
        enter_progress,
        reduced,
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
    let now = app.frame_now;
    let reduced = app.reduced_motion;
    let colors = ThemeManager::current(cx).colors;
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
    let visible_names = &cache.visible_names;
    let all_visible_selected =
        !visible_names.is_empty() && visible_names.iter().all(|n| selected_batch.contains(n));

    let header_p = app.header_enter.sample(now, Duration::ZERO, reduced).0;
    let header_opacity = clamp_opacity(header_p);
    let header_offset_y = if reduced {
        0.0
    } else {
        content_in_offset_y(header_p)
    };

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
        .spin_icon(app.is_rescan_spinning(now, reduced))
        .on_click(cx.listener(|this, _, _, cx| {
            this.trigger_rescan_spin(Instant::now(), this.reduced_motion);
            this.refresh_mod_library(None, cx);
            cx.notify();
        }));
    let search_row = div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(TextInput::new(&app.search_input).leading_icon("icons/search.svg"))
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
        let press_inset = sample.press_inset(reduced);
        div()
            .id(id)
            .relative()
            .h(px(30.0))
            .px(px(13.0))
            .rounded(px(6.0))
            .cursor_pointer()
            .on_hover(LibraryPage::bind_hover(cx, id))
            .on_mouse_down(MouseButton::Left, LibraryPage::bind_press_down(cx, id))
            .on_mouse_up(MouseButton::Left, LibraryPage::bind_press_up(cx, id))
            .on_click(cx.listener(move |this, _, _, cx| {
                if this.status_filter == target {
                    return;
                }
                this.status_filter = target;
                this.clear_batch_selection(this.reduced_motion);
                this.mark_filter_changed();
                cx.notify();
            }))
            .flex()
            .items_center()
            .child(
                div()
                    .absolute()
                    .inset(px(press_inset))
                    .rounded(px(6.0))
                    .bg(bg),
            )
            .child(
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .text_size(px(12.0))
                    .font_bold()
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

    let empty_p = app.empty_enter.sample(now, Duration::ZERO, reduced).0;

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
            &colors,
            "正在扫描模组库……",
            "",
            None,
            empty_p,
            reduced,
        ));
    } else if app.backups_unavailable {
        scroll = scroll.child(render_empty_library_state(
            &colors,
            "无法读取模组库",
            "请检查备份路径、访问权限及状态清单后重新扫描。",
            None,
            empty_p,
            reduced,
        ));
    } else if app.mods.is_empty() && app.scan_warning.is_some() {
        scroll = scroll.child(render_empty_library_state(
            &colors,
            "扫描未完成",
            "请查看上方的读取错误。",
            None,
            empty_p,
            reduced,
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
            &colors,
            if filtered {
                "没有匹配的模组"
            } else {
                "该分类还没有模组"
            },
            if filtered {
                "试试其他搜索词，或清空筛选条件。"
            } else {
                "导入压缩包，开始整理你的异环模组。"
            },
            Some(action_btn),
            empty_p,
            reduced,
        ));
    } else {
        let state = app.row_list.clone();
        let view = cx.weak_entity();
        let borders = GroupBorders::default();
        let segments = borders.clone();
        scroll = scroll.child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .child(
                    gpui::list(state, move |index, _, cx| {
                        view.update(cx, |view, cx| {
                            render_mod_row(view, index, segments.clone(), cx)
                        })
                        .unwrap_or_else(|_| div().into_any_element())
                    })
                    .size_full(),
                )
                .child(borders.overlay(colors.card_border)),
        );
    }

    // 底部居中悬浮暗墨批量操作胶囊（对齐 `.batch-surface`＋`MotionPresence` 300ms 回弹入场／160ms 淡出退场＋「标记失效」下拉菜单）
    let batch_bar = app.batch_bar_presence.sample(now, reduced).map(|frame| {
        let names = frame.value.clone();
        let count = names.len();
        let interactive = !frame.exiting;
        let bar_alpha = clamp_opacity(frame.progress);
        let bar_offset_y = if reduced || frame.exiting {
            0.0
        } else {
            content_in_offset_y(frame.progress)
        };
        let visible_for_all = visible_names.clone();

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
                this.close_batch_invalid_menu(Instant::now(), this.reduced_motion);
                cx.emit(LibraryEvent::Batch(action, targets.to_vec()));
            }))
        };
        let b_all = button("batch-select-all", "icons/list-checks.svg", "全选")
            .disabled(!interactive)
            .on_click(cx.listener(move |this, _, _, cx| {
                if all_visible_selected {
                    this.selected_batch.clear();
                } else {
                    this.selected_batch.extend(visible_for_all.iter().cloned());
                }
                this.sync_batch_presence(Instant::now(), this.reduced_motion);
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
                        this.toggle_batch_invalid_menu(Instant::now(), this.reduced_motion);
                        cx.notify();
                    })),
            )
            .on_children_prepainted(move |bounds, _, _| batch_anchor.set(bounds[0]));
        let b_del = button("batch-del", "icons/trash.svg", "删除")
            .variant(ButtonVariant::Danger)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.close_batch_invalid_menu(Instant::now(), this.reduced_motion);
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
                this.clear_batch_selection(this.reduced_motion);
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
                    .p(px(10.0))
                    .rounded(px(12.0))
                    .bg(colors.text)
                    .border_1()
                    .border_color(colors.inverse_border)
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .px(px(8.0))
                            .text_size(px(12.0))
                            .font_semibold()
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
                                .gap(px(12.0))
                                .child(
                                    div()
                                        .text_size(px(40.0))
                                        .font_black()
                                        .line_height(px(44.0))
                                        .text_color(colors.text)
                                        .child(heading_title),
                                )
                                .child(div().w(px(38.0)).h(px(4.0)).mb(px(8.0)).bg(colors.accent)),
                        )
                        .child(
                            div()
                                .mt(px(8.0))
                                .text_size(px(12.0))
                                .text_color(colors.text)
                                .child(format!(
                                    "{count_all} 个模组  ·  {count_installed} 个已安装"
                                )),
                        ),
                )
                .child(search_row)
                .child(
                    div()
                        .py(px(12.0))
                        .pb(px(10.0))
                        .mb(px(6.0))
                        .border_b_1()
                        .border_color(colors.rule)
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(f_all)
                        .child(f_ins)
                        .child(f_un)
                        .child(f_inv),
                ),
        )
        .child(scroll)
        .when_some(batch_bar, |root, bar| root.child(bar))
}

fn render_mod_row(
    app: &LibraryPage,
    index: usize,
    borders: GroupBorders,
    cx: &mut Context<LibraryPage>,
) -> gpui::AnyElement {
    let colors = ThemeManager::current(cx).colors;
    let Some(item) = app.cache.rows.get(index) else {
        return div().into_any_element();
    };
    let now = app.frame_now;
    let reduced = app.reduced_motion;
    let selected_batch = &app.selected_batch;
    let selected_mod = app.selected_mod_name.clone();
    let detail_open = app.is_detail_open();
    let busy = cx.global::<Session>().busy_activity.is_some();
    let group_alpha = stagger_delay(item.group)
        .map(|delay| clamp_opacity(app.list_enter.sample(now, delay, reduced).0))
        .unwrap_or(1.0);
    let is_last = item.last;
    let is_active = detail_open && selected_mod.as_deref() == Some(item.name.as_str());
    let is_checked = selected_batch.contains(&item.name);

    let row_hover_key = format!("mod-row::{}", item.name);
    let row_sample = app.interaction_sample(&row_hover_key);

    // 列表错峰入场与同分类 FLIP 位移补间（FLIP 优先，避免叠加跳动）
    let (row_offset_y, row_alpha) =
        if let Some((flip_dy, flip_op)) = app.flip_tracker.sample(&item.name, now, reduced) {
            (flip_dy, flip_op)
        } else if let Some(delay) = stagger_delay(item.position) {
            let p = app.list_enter.sample(now, delay, reduced).0;
            let dy = if reduced { 0.0 } else { content_in_offset_y(p) };
            (dy, clamp_opacity(p))
        } else {
            (0.0, 1.0)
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
        app.status_tracker.sample(&item.name, now, reduced)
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
    let name_for_action = item.name.clone();
    let name_for_ctx = item.name.clone();
    let installed = item.installed;
    let invalid = item.invalid;

    let install_label = if installed {
        "卸载"
    } else if invalid {
        "仍要安装"
    } else {
        "安装"
    };

    let action_btn = Button::new(gpui::SharedString::from(format!("mod-act-{}", item.name)))
        .size(ButtonSize::Small)
        .variant(if installed || invalid {
            ButtonVariant::Secondary
        } else {
            ButtonVariant::Primary
        })
        .label(install_label)
        .disabled(busy)
        .on_click(cx.listener(move |_, _, _, cx| {
            cx.stop_propagation();
            if installed {
                cx.emit(LibraryEvent::Uninstall(name_for_action.clone()));
            } else {
                cx.emit(LibraryEvent::Install(name_for_action.clone()));
            }
        }));

    // 原版复选框：批量模式或已选中常显，平时随行悬停 140ms 平滑渐显
    let checkbox_alpha = if !selected_batch.is_empty() || is_checked {
        1.0
    } else {
        row_sample.hover_fast
    };
    let checkbox = Toggle::new(
        gpui::SharedString::from(format!("mod-check-{}", item.name)),
        ToggleKind::Checkbox,
        item.display_name.clone(),
    )
    .checked(is_checked)
    .row_reveal(checkbox_alpha)
    .on_change(cx.listener(move |this, &checked, _, cx| {
        if checked {
            this.selected_batch.insert(name_for_check.clone());
        } else {
            this.selected_batch.remove(&name_for_check);
        }
        this.sync_batch_presence(Instant::now(), this.reduced_motion);
        cx.notify();
    }));

    // 原版 `.mod-package-icon`（37×40px 框线包裹／整合包图标，悬停行 240ms --motion-out 上浮 -1px）
    let pkg_icon_shift_y = if reduced {
        0.0
    } else {
        -row_sample.hover_normal
    };
    let pkg_icon_path = if item.bundle_badge.is_some() {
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
        .rounded(px(6.0))
        .border_1()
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
        .py(px(10.0))
        .bg(row_bg)
        .cursor_pointer()
        .on_hover(LibraryPage::bind_hover(cx, row_hover_key))
        .flex()
        .items_center()
        .gap(px(9.0))
        .when(!is_last, |el| el.border_b_1().border_color(colors.rule))
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, ev: &gpui::MouseDownEvent, window, cx| {
                if busy {
                    return;
                }
                let vp = window.viewport_size();
                let max_x = (f32::from(vp.width) - 210.0).max(8.0);
                let max_y = (f32::from(vp.height) - 390.0).max(40.0);
                let x = f32::from(ev.position.x).clamp(8.0, max_x);
                let y = f32::from(ev.position.y).clamp(40.0, max_y);
                this.open_context_menu(
                    name_for_ctx.clone(),
                    x,
                    y,
                    Instant::now(),
                    this.reduced_motion,
                );
                cx.notify();
            }),
        )
        .on_click(cx.listener(move |this, _, _, cx| {
            let click_now = Instant::now();
            this.close_context_menu(click_now, this.reduced_motion);
            if !this.selected_batch.is_empty() {
                if !this.selected_batch.remove(&name_for_open) {
                    this.selected_batch.insert(name_for_open.clone());
                }
                this.sync_batch_presence(click_now, this.reduced_motion);
            } else {
                this.open_detail(name_for_open.clone(), click_now, this.reduced_motion);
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
                .gap(px(4.0))
                .child(
                    div()
                        .text_size(px(15.0))
                        .font_bold()
                        .text_color(colors.text)
                        .truncate()
                        .child(item.display_name.clone()),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .text_size(px(10.0))
                        .text_color(colors.text_muted)
                        .when_some(item.bundle_badge.clone(), |meta, badge| {
                            meta.child(
                                div()
                                    .font_extrabold()
                                    .text_color(colors.accent)
                                    .child(badge),
                            )
                        })
                        .child(item.meta_line.clone()),
                ),
        )
        .child(
            div()
                .opacity(status_alpha)
                .flex()
                .items_center()
                .gap(px(4.0))
                .flex_shrink_0()
                .text_size(px(11.0))
                .font_semibold()
                .text_color(status_color)
                .child(svg_icon(status_icon, 14.0, status_color))
                .child(status_text),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_shrink_0()
                .w(px(72.))
                .child(action_btn),
        );

    let body = div()
        .w_full()
        .relative()
        .px(px(2.0))
        .when(item.position == 0, |el| el.pt(px(2.0)))
        .when(item.last, |el| el.pb(px(2.0)))
        .child(row_el)
        .child(borders.segment(item.group, group_alpha));

    div()
        .w_full()
        .opacity(group_alpha)
        .flex()
        .flex_col()
        .when_some(item.heading.clone(), |el, label| {
            el.child(trapezoid_group_heading(label, &colors))
        })
        .child(body)
        .when(item.last, |el| el.pb(px(ESTIMATED_GROUP_GAP)))
        .into_any_element()
}

fn render_empty_library_state(
    colors: &Colors,
    title: &'static str,
    description: &'static str,
    action: Option<Button>,
    enter_progress: f32,
    reduced_motion: bool,
) -> impl IntoElement + use<> {
    let opacity = clamp_opacity(enter_progress);
    let offset_y = if reduced_motion {
        0.0
    } else {
        content_in_offset_y(enter_progress)
    };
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
        .gap(px(14.0))
        .child(svg_icon("icons/blocks.svg", 42.0, colors.placeholder_icon))
        .child(
            div()
                .text_size(px(19.0))
                .font_bold()
                .text_color(colors.text)
                .child(title),
        )
        .child(
            div()
                .text_size(px(12.0))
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
