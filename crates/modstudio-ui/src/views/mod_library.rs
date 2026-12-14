//! 模组库三栏主视图（Phase 2 全写操作）：分类侧栏 ＋ 批量／筛选／导入打包工具栏 ＋ 交互卡片 ＋ 全功能详情与文件树。

use std::collections::HashSet;

use gpui_kit::component::Sizable as _;
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::{
    AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window, div, img, px,
};
use modstudio_core::cache::format_bytes;
use modstudio_core::config::{AppConfigData, set_category_order, set_last_category};
use modstudio_core::logger::AppLogger;
use modstudio_mods::logic::{
    ALL_CATEGORY, OTHER_CATEGORY, count_by_category, filter_by_category, group_by_secondary_name,
    normalize_categories, ordered_categories,
};
use modstudio_mods::scanner::scan_mod_library;
use modstudio_mods::{BatchModAction, ModFileEntry, ModInfo};

use crate::views::modals::ActiveModal;
use crate::{ModStudioApp, theme};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusFilter {
    All,
    Installed,
    NotInstalled,
    Invalid,
}

pub struct ModLibraryState {
    pub selected_category: String,
    pub status_filter: StatusFilter,
    pub search_input: Entity<InputState>,
    pub selected_mod_name: Option<String>,
    pub detail_open: bool,
    pub expanded_dirs: HashSet<String>,
    pub batch_mode: bool,
    pub selected_batch: HashSet<String>,
    pub mods: Vec<ModInfo>,
    pub backups_unavailable: bool,
}

impl ModLibraryState {
    pub fn new(
        config: &AppConfigData,
        window: &mut Window,
        cx: &mut Context<ModStudioApp>,
    ) -> Self {
        let search_input = cx.new(|cx| InputState::new(window, cx).placeholder("搜索模组名称……"));
        let selected_category = if config.restore_last_category && !config.last_category.is_empty()
        {
            config.last_category.clone()
        } else {
            ALL_CATEGORY.to_string()
        };

        let mut state = Self {
            selected_category,
            status_filter: StatusFilter::All,
            search_input,
            selected_mod_name: None,
            detail_open: false,
            expanded_dirs: HashSet::new(),
            batch_mode: false,
            selected_batch: HashSet::new(),
            mods: Vec::new(),
            backups_unavailable: false,
        };
        state.rescan(config);
        state
    }

    pub fn rescan(&mut self, config: &AppConfigData) {
        let backups = std::path::Path::new(&config.backups_directory);
        let mods_dir = std::path::Path::new(&config.mods_directory);
        match scan_mod_library(backups, mods_dir) {
            Some(list) => {
                let count = list.len();
                self.mods = list;
                self.backups_unavailable = false;
                let existing: HashSet<&str> = self.mods.iter().map(|m| m.name.as_str()).collect();
                self.selected_batch
                    .retain(|name| existing.contains(name.as_str()));
                if let Some(selected) = &self.selected_mod_name
                    && !existing.contains(selected.as_str())
                {
                    self.selected_mod_name = None;
                    self.detail_open = false;
                }
                AppLogger::global().info(format!(
                    "模组库扫描完成：共 {} 个模组（目录：{}）",
                    count, config.backups_directory
                ));
            }
            None => {
                self.mods.clear();
                self.selected_batch.clear();
                self.backups_unavailable = true;
                self.selected_mod_name = None;
                self.detail_open = false;
                AppLogger::global().warning(format!(
                    "无法读取模组备份目录：{}",
                    config.backups_directory
                ));
            }
        }
    }
}

pub fn render_mod_library_view(
    app: &mut ModStudioApp,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<> {
    let normalized = normalize_categories(&app.config.categories);
    let ordered = ordered_categories(&normalized, &app.config.category_order);
    let counts = count_by_category(&app.mod_lib.mods, &normalized);

    let sidebar = render_sidebar(app, &ordered, &counts, cx);
    let middle = render_mod_list(app, &normalized, cx);
    let detail = if app.mod_lib.detail_open {
        render_mod_detail(app, cx)
    } else {
        None
    };

    let mut row = div()
        .flex()
        .size_full()
        .min_h_0()
        .child(sidebar)
        .child(middle);
    if let Some(detail_el) = detail {
        row = row.child(detail_el);
    }
    row
}

fn render_sidebar(
    app: &mut ModStudioApp,
    ordered: &[String],
    counts: &std::collections::HashMap<String, usize>,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<> {
    let selected = app.mod_lib.selected_category.clone();
    let all_count = *counts.get(ALL_CATEGORY).unwrap_or(&0);
    let other_count = *counts.get(OTHER_CATEGORY).unwrap_or(&0);

    let all_row = render_category_row(
        "cat-all".into(),
        ALL_CATEGORY,
        all_count,
        selected == ALL_CATEGORY,
        None,
        None,
        cx,
    );
    let other_row = render_category_row(
        "cat-other".into(),
        OTHER_CATEGORY,
        other_count,
        selected == OTHER_CATEGORY,
        None,
        None,
        cx,
    );

    let mut mid_list = div()
        .id("sidebar-categories")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap_1()
        .py_1();

    for (idx, cat) in ordered.iter().enumerate() {
        let count = *counts.get(cat).unwrap_or(&0);
        let is_selected = selected == *cat;
        let avatar = app.avatars.get_or_load(cat);
        let reorder = if is_selected {
            Some((idx > 0, idx + 1 < ordered.len(), idx))
        } else {
            None
        };
        let row_id = gpui_kit::ElementId::from(format!("cat-item-{idx}"));
        mid_list = mid_list.child(render_category_row(
            row_id,
            cat,
            count,
            is_selected,
            avatar,
            reorder,
            cx,
        ));
    }

    div()
        .w(px(216.0))
        .h_full()
        .flex_shrink_0()
        .bg(theme::surface_ink())
        .text_color(theme::paper())
        .border_r_1()
        .border_color(theme::rule())
        .p_2()
        .flex()
        .flex_col()
        .gap_1()
        .child(all_row)
        .child(div().h(px(1.0)).w_full().bg(theme::surface_ink_hover()))
        .child(mid_list)
        .child(div().h(px(1.0)).w_full().bg(theme::surface_ink_hover()))
        .child(other_row)
}

fn render_category_row(
    id: gpui_kit::ElementId,
    name: &str,
    count: usize,
    active: bool,
    avatar: Option<std::sync::Arc<gpui_kit::RenderImage>>,
    reorder: Option<(bool, bool, usize)>,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<> {
    let cat_name = name.to_string();
    let initial = name.chars().next().unwrap_or('模').to_string();
    let badge_bg = if active {
        theme::vermilion()
    } else {
        theme::surface_ink_hover()
    };

    let avatar_el = match avatar {
        Some(image) => div()
            .w(px(24.0))
            .h(px(24.0))
            .rounded(px(4.0))
            .overflow_hidden()
            .flex_shrink_0()
            .child(img(image).size_full()),
        None => div()
            .w(px(24.0))
            .h(px(24.0))
            .rounded(px(4.0))
            .flex_shrink_0()
            .bg(badge_bg)
            .flex()
            .items_center()
            .justify_center()
            .text_xs()
            .font_semibold()
            .child(initial),
    };

    let mut row = div()
        .id(id)
        .px_2()
        .py_1()
        .rounded(px(6.0))
        .flex()
        .items_center()
        .justify_between()
        .gap_2()
        .cursor_pointer()
        .bg(if active {
            theme::vermilion()
        } else {
            gpui_kit::transparent_black()
        })
        .hover(move |s| {
            if active {
                s
            } else {
                s.bg(theme::surface_ink_hover())
            }
        })
        .on_click(cx.listener(move |this, _, _, cx| {
            this.mod_lib.selected_category = cat_name.clone();
            let _ = set_last_category(&cat_name);
            cx.notify();
        }))
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .min_w_0()
                .flex_1()
                .child(avatar_el)
                .child(
                    div()
                        .text_xs()
                        .font_semibold()
                        .truncate()
                        .child(name.to_string()),
                ),
        );

    let mut right = div().flex().items_center().gap_1().flex_shrink_0();
    if let Some((can_up, can_down, idx)) = reorder {
        if can_up {
            right = right.child(
                div()
                    .id(("cat-up", idx))
                    .px_1()
                    .rounded(px(3.0))
                    .text_xs()
                    .hover(|s| s.bg(theme::surface_ink_hover()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.move_category(idx, idx.saturating_sub(1));
                        cx.notify();
                    }))
                    .child("↑"),
            );
        }
        if can_down {
            right = right.child(
                div()
                    .id(("cat-down", idx))
                    .px_1()
                    .rounded(px(3.0))
                    .text_xs()
                    .hover(|s| s.bg(theme::surface_ink_hover()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.move_category(idx, idx + 1);
                        cx.notify();
                    }))
                    .child("↓"),
            );
        }
    }
    right = right.child(
        div()
            .text_xs()
            .text_color(if active {
                theme::paper()
            } else {
                theme::ink_muted()
            })
            .child(count.to_string()),
    );

    row = row.child(right);
    row
}

fn render_mod_list(
    app: &ModStudioApp,
    normalized_categories: &[String],
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<> {
    let query = app
        .mod_lib
        .search_input
        .read(cx)
        .value()
        .trim()
        .to_lowercase();
    let status_filter = app.mod_lib.status_filter;
    let selected_mod = app.mod_lib.selected_mod_name.clone();
    let batch_mode = app.mod_lib.batch_mode;
    let busy = app.busy_activity.is_some();

    let by_cat = filter_by_category(
        &app.mod_lib.mods,
        &app.mod_lib.selected_category,
        normalized_categories,
    );
    let filtered: Vec<&ModInfo> = by_cat
        .into_iter()
        .filter(|m| match status_filter {
            StatusFilter::All => true,
            StatusFilter::Installed => m.installed,
            StatusFilter::NotInstalled => !m.installed,
            StatusFilter::Invalid => m.invalid,
        })
        .filter(|m| query.is_empty() || m.name.to_lowercase().contains(&query))
        .collect();
    let filtered_names: Vec<String> = filtered.iter().map(|m| m.name.clone()).collect();
    let groups = group_by_secondary_name(&filtered, normalized_categories);

    let filter_btn = |id: &'static str,
                      label: &'static str,
                      target: StatusFilter,
                      cx: &mut Context<ModStudioApp>| {
        let btn = Button::new(id).xsmall().label(label);
        let btn = if status_filter == target {
            btn.primary()
        } else {
            btn.secondary()
        };
        btn.on_click(cx.listener(move |this, _, _, cx| {
            this.mod_lib.status_filter = target;
            cx.notify();
        }))
    };

    let f_all = filter_btn("mod-filter-all", "全部", StatusFilter::All, cx);
    let f_inst = filter_btn("mod-filter-inst", "已安装", StatusFilter::Installed, cx);
    let f_uninst = filter_btn(
        "mod-filter-uninst",
        "未安装",
        StatusFilter::NotInstalled,
        cx,
    );
    let f_invalid = filter_btn("mod-filter-invalid", "已失效", StatusFilter::Invalid, cx);

    let import_btn = Button::new("mod-import-archive")
        .secondary()
        .xsmall()
        .label("导入")
        .on_click(cx.listener(|this, _, window, cx| {
            this.pick_and_enqueue_archives(window, cx);
        }));
    let pack_btn = Button::new("mod-package-import")
        .secondary()
        .xsmall()
        .label("打包")
        .on_click(cx.listener(|this, _, window, cx| {
            this.pick_and_open_package_import(window, cx);
        }));
    let install_all_btn = Button::new("mod-install-all")
        .secondary()
        .xsmall()
        .label("全装")
        .on_click(cx.listener(|this, _, _, cx| {
            this.start_install_or_uninstall_all(true, cx);
        }));
    let uninstall_all_btn = Button::new("mod-uninstall-all")
        .secondary()
        .xsmall()
        .label("全卸")
        .on_click(cx.listener(|this, _, _, cx| {
            this.start_install_or_uninstall_all(false, cx);
        }));
    let batch_toggle = {
        let b = Button::new("mod-batch-toggle")
            .xsmall()
            .label(if batch_mode { "退出多选" } else { "多选" });
        let b = if batch_mode {
            b.primary()
        } else {
            b.secondary()
        };
        b.on_click(cx.listener(|this, _, _, cx| {
            this.mod_lib.batch_mode = !this.mod_lib.batch_mode;
            if !this.mod_lib.batch_mode {
                this.mod_lib.selected_batch.clear();
            }
            cx.notify();
        }))
    };
    let launch_btn = Button::new("mod-launch-game")
        .primary()
        .xsmall()
        .label("启动游戏")
        .on_click(cx.listener(|this, _, window, cx| {
            this.launch_game(window, cx);
        }));

    let has_query = !query.is_empty();
    let clear_search = Button::new("mod-search-clear")
        .secondary()
        .xsmall()
        .label("清空")
        .on_click(cx.listener(|this, _, window, cx| {
            this.mod_lib
                .search_input
                .update(cx, |input, cx| input.set_value("", window, cx));
            cx.notify();
        }));
    let rescan_btn = Button::new("mod-rescan")
        .secondary()
        .xsmall()
        .label("刷新")
        .on_click(cx.listener(|this, _, _, cx| {
            this.mod_lib.rescan(&this.config);
            cx.notify();
        }));

    // 批量操作条（仅多选模式显示）
    let batch_bar = batch_mode.then(|| {
        let selected_count = app.mod_lib.selected_batch.len();
        let selected_list: Vec<String> = app.mod_lib.selected_batch.iter().cloned().collect();
        let all_visible = filtered_names.clone();

        let sel_all = Button::new("batch-sel-all")
            .secondary()
            .xsmall()
            .label("全选当前")
            .on_click(cx.listener(move |this, _, _, cx| {
                for name in &all_visible {
                    this.mod_lib.selected_batch.insert(name.clone());
                }
                cx.notify();
            }));
        let sel_clear = Button::new("batch-sel-clear")
            .secondary()
            .xsmall()
            .label("取消全选")
            .on_click(cx.listener(|this, _, _, cx| {
                this.mod_lib.selected_batch.clear();
                cx.notify();
            }));

        let make_batch = |id: &'static str,
                          label: &'static str,
                          action: BatchModAction,
                          cx: &mut Context<ModStudioApp>| {
            let names = selected_list.clone();
            Button::new(id)
                .secondary()
                .xsmall()
                .label(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.start_batch_action(action, names.clone(), cx);
                }))
        };
        let b_inst = make_batch("batch-inst", "安装", BatchModAction::Install, cx);
        let b_uninst = make_batch("batch-uninst", "卸载", BatchModAction::Uninstall, cx);
        let b_reinst = make_batch("batch-reinst", "重装", BatchModAction::Reinstall, cx);
        let b_inv = make_batch("batch-inv", "标失效", BatchModAction::MarkInvalid, cx);
        let b_uninv = make_batch("batch-uninv", "取消失效", BatchModAction::UnmarkInvalid, cx);
        let del_names = selected_list.clone();
        let b_del = Button::new("batch-del")
            .primary()
            .xsmall()
            .label("删除")
            .on_click(cx.listener(move |this, _, _, cx| {
                if del_names.is_empty() {
                    return;
                }
                this.modal.active = Some(ActiveModal::ConfirmBatchDelete {
                    mod_names: del_names.clone(),
                });
                this.sync_webview_airspace(cx);
                cx.notify();
            }));

        div()
            .px_4()
            .py_2()
            .bg(theme::peach())
            .border_b_1()
            .border_color(theme::rule())
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .font_semibold()
                            .child(format!("已选 {selected_count} 项")),
                    )
                    .child(sel_all)
                    .child(sel_clear),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(b_inst)
                    .child(b_uninst)
                    .child(b_reinst)
                    .child(b_inv)
                    .child(b_uninv)
                    .child(b_del),
            )
    });

    let mut content = div()
        .id("mod-list-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .p_4()
        .flex()
        .flex_col()
        .gap_4();

    if app.mod_lib.backups_unavailable {
        content = content.child(
            div()
                .p_5()
                .rounded(px(8.0))
                .bg(theme::surface_cream())
                .border_1()
                .border_color(theme::rule())
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .text_sm()
                        .font_semibold()
                        .child("无法访问模组备份目录"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme::muted_ink())
                        .child(format!(
                            "当前配置路径：{}。请在「设置 → 路径」中选择有效的模组备份目录。",
                            app.config.backups_directory
                        )),
                ),
        );
    } else if groups.is_empty() {
        content = content.child(
            div()
                .p_5()
                .rounded(px(8.0))
                .bg(theme::surface_cream())
                .border_1()
                .border_color(theme::rule())
                .text_xs()
                .text_color(theme::muted_ink())
                .child(
                    "当前分类或筛选条件下没有匹配的模组（可将压缩包或文件夹直接拖入窗口导入）。",
                ),
        );
    } else {
        for (g_idx, group) in groups.into_iter().enumerate() {
            let mut section = div().flex().flex_col().gap_2().child(
                div().flex().items_center().justify_between().px_1().child(
                    div()
                        .text_xs()
                        .font_semibold()
                        .text_color(theme::ink())
                        .child(format!("{}（{}）", group.secondary, group.mods.len())),
                ),
            );

            for (m_idx, item) in group.mods.into_iter().enumerate() {
                let card_idx = g_idx * 10_000 + m_idx;
                let is_selected = selected_mod.as_deref() == Some(item.name.as_str());
                let is_checked = app.mod_lib.selected_batch.contains(&item.name);
                let name_for_card = item.name.clone();
                let name_for_action = item.name.clone();
                let installed = item.installed;
                let is_bundle = item.sub_mods.as_ref().is_some_and(|s| s.len() >= 2);
                let size_text = format_bytes(item.size_bytes);

                let mut badges = div().flex().items_center().gap_1().flex_shrink_0();
                if item.installed {
                    badges = badges.child(
                        div()
                            .px_2()
                            .py(px(2.0))
                            .rounded(px(4.0))
                            .bg(theme::success_soft())
                            .text_color(theme::success())
                            .text_xs()
                            .child("已安装"),
                    );
                } else {
                    badges = badges.child(
                        div()
                            .px_2()
                            .py(px(2.0))
                            .rounded(px(4.0))
                            .bg(theme::paper())
                            .text_color(theme::muted_ink())
                            .text_xs()
                            .child("未安装"),
                    );
                }
                if is_bundle {
                    badges = badges.child(
                        div()
                            .px_2()
                            .py(px(2.0))
                            .rounded(px(4.0))
                            .bg(theme::warning_soft())
                            .text_color(theme::warning())
                            .text_xs()
                            .child("整合包"),
                    );
                }
                if item.invalid {
                    badges = badges.child(
                        div()
                            .px_2()
                            .py(px(2.0))
                            .rounded(px(4.0))
                            .bg(theme::peach())
                            .text_color(theme::vermilion())
                            .text_xs()
                            .child("已失效"),
                    );
                }

                if !batch_mode {
                    let quick_btn = {
                        let b = Button::new(("mod-quick-act", card_idx))
                            .xsmall()
                            .label(if installed { "卸载" } else { "安装" });
                        let b = if installed {
                            b.secondary()
                        } else {
                            b.primary()
                        };
                        b.on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            if busy {
                                return;
                            }
                            if installed {
                                this.start_uninstall_mod(name_for_action.clone(), cx);
                            } else {
                                this.start_install_mod(name_for_action.clone(), cx);
                            }
                        }))
                    };
                    badges = badges.child(quick_btn);
                }

                let mut left = div().flex().items_center().gap_2().min_w_0().flex_1();
                if batch_mode {
                    left = left.child(
                        div()
                            .w(px(18.0))
                            .h(px(18.0))
                            .rounded(px(4.0))
                            .flex_shrink_0()
                            .border_1()
                            .border_color(if is_checked {
                                theme::vermilion()
                            } else {
                                theme::rule()
                            })
                            .bg(if is_checked {
                                theme::vermilion()
                            } else {
                                theme::paper()
                            })
                            .text_color(theme::paper())
                            .text_xs()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(if is_checked { "✓" } else { "" }),
                    );
                }
                left = left.child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .flex_1()
                        .child(
                            div()
                                .text_sm()
                                .font_semibold()
                                .truncate()
                                .child(item.name.clone()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme::muted_ink())
                                .child(format!("{size_text} ｜ 顶层 {} 项", item.files.len())),
                        ),
                );

                section = section.child(
                    div()
                        .id(("mod-card", card_idx))
                        .px_3()
                        .py_2()
                        .rounded(px(6.0))
                        .cursor_pointer()
                        .bg(if is_selected || (batch_mode && is_checked) {
                            theme::peach()
                        } else {
                            theme::surface_cream()
                        })
                        .border_1()
                        .border_color(if is_selected || (batch_mode && is_checked) {
                            theme::vermilion()
                        } else {
                            theme::card_border()
                        })
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if this.mod_lib.batch_mode {
                                if !this.mod_lib.selected_batch.remove(&name_for_card) {
                                    this.mod_lib.selected_batch.insert(name_for_card.clone());
                                }
                            } else {
                                this.mod_lib.selected_mod_name = Some(name_for_card.clone());
                                this.mod_lib.detail_open = true;
                                this.mod_lib.expanded_dirs.clear();
                            }
                            cx.notify();
                        }))
                        .child(left)
                        .child(badges),
                );
            }
            content = content.child(section);
        }
    }

    let mut search_bar = div()
        .flex()
        .items_center()
        .gap_2()
        .flex_1()
        .min_w(px(160.0))
        .max_w(px(280.0))
        .child(div().flex_1().child(Input::new(&app.mod_lib.search_input)));
    if has_query {
        search_bar = search_bar.child(clear_search);
    }

    let mut root = div()
        .flex_1()
        .min_w_0()
        .h_full()
        .bg(theme::surface_paper())
        .flex()
        .flex_col()
        .child(
            div()
                .px_4()
                .py_2()
                .border_b_1()
                .border_color(theme::rule())
                .bg(theme::surface_cream())
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(f_all)
                                .child(f_inst)
                                .child(f_uninst)
                                .child(f_invalid),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(import_btn)
                                .child(pack_btn)
                                .child(install_all_btn)
                                .child(uninstall_all_btn)
                                .child(batch_toggle)
                                .child(launch_btn),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(search_bar)
                        .child(rescan_btn),
                ),
        );

    if let Some(bar) = batch_bar {
        root = root.child(bar);
    }
    root.child(content)
}

fn render_mod_detail(
    app: &ModStudioApp,
    cx: &mut Context<ModStudioApp>,
) -> Option<impl IntoElement + use<>> {
    let selected_name = app.mod_lib.selected_mod_name.as_deref()?;
    let item = app.mod_lib.mods.iter().find(|m| m.name == selected_name)?;
    let mod_name = item.name.clone();
    let installed = item.installed;
    let invalid = item.invalid;

    let source_path = item.source_path.clone();
    let close_btn = Button::new("detail-close")
        .secondary()
        .xsmall()
        .label("关闭")
        .on_click(cx.listener(|this, _, _, cx| {
            this.mod_lib.detail_open = false;
            cx.notify();
        }));
    let open_src_btn = Button::new("detail-open-source")
        .secondary()
        .xsmall()
        .label("目录")
        .on_click(move |_, _, _| {
            let _ = std::process::Command::new("explorer.exe")
                .arg(&source_path)
                .spawn();
        });

    let primary_action = {
        let name = mod_name.clone();
        let b = Button::new("detail-install-toggle")
            .small()
            .label(if installed {
                "卸载模组"
            } else {
                "安装模组"
            });
        let b = if installed {
            b.secondary()
        } else {
            b.primary()
        };
        b.on_click(cx.listener(move |this, _, _, cx| {
            if installed {
                this.start_uninstall_mod(name.clone(), cx);
            } else {
                this.start_install_mod(name.clone(), cx);
            }
        }))
    };

    let mut action_grid = div().flex().flex_wrap().gap_1().child(primary_action);

    if installed {
        let name = mod_name.clone();
        action_grid = action_grid.child(
            Button::new("detail-reinstall")
                .secondary()
                .xsmall()
                .label("重新安装")
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.start_reinstall_mod(name.clone(), cx);
                })),
        );
    }

    {
        let name = mod_name.clone();
        action_grid = action_grid.child(
            Button::new("detail-repackage")
                .secondary()
                .xsmall()
                .label("重新打包")
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.start_repackage_mod(name.clone(), cx);
                })),
        );
    }
    {
        let name = mod_name.clone();
        action_grid = action_grid.child(
            Button::new("detail-rename")
                .secondary()
                .xsmall()
                .label("重命名")
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.modal.open_with_text(
                        ActiveModal::RenameMod {
                            mod_name: name.clone(),
                        },
                        name.clone(),
                        window,
                        cx,
                    );
                    this.sync_webview_airspace(cx);
                    cx.notify();
                })),
        );
    }
    {
        let name = mod_name.clone();
        action_grid = action_grid.child(
            Button::new("detail-replace-archive")
                .secondary()
                .xsmall()
                .label("更新源文件")
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.start_replace_from_archive(name.clone(), cx);
                })),
        );
    }
    {
        let name = mod_name.clone();
        action_grid = action_grid.child(
            Button::new("detail-add-archive")
                .secondary()
                .xsmall()
                .label("添加文件")
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.start_add_from_archive(name.clone(), cx);
                })),
        );
    }
    {
        let name = mod_name.clone();
        action_grid = action_grid.child(
            Button::new("detail-export-zip")
                .secondary()
                .xsmall()
                .label("导出 ZIP")
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.start_export_zip(name.clone(), cx);
                })),
        );
    }
    {
        let name = mod_name.clone();
        action_grid = action_grid.child(
            Button::new("detail-toggle-invalid")
                .secondary()
                .xsmall()
                .label(if invalid {
                    "取消失效"
                } else {
                    "标记失效"
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.start_toggle_invalid(name.clone(), !invalid, cx);
                })),
        );
    }
    {
        let name = mod_name.clone();
        action_grid = action_grid.child(
            Button::new("detail-delete")
                .secondary()
                .xsmall()
                .label("删除模组")
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.modal.active = Some(ActiveModal::ConfirmDeleteMod {
                        mod_name: name.clone(),
                    });
                    this.sync_webview_airspace(cx);
                    cx.notify();
                })),
        );
    }

    let mut body = div()
        .id("mod-detail-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .p_4()
        .flex()
        .flex_col()
        .gap_3()
        .child(action_grid)
        .child(
            div()
                .p_3()
                .rounded(px(6.0))
                .bg(theme::paper())
                .border_1()
                .border_color(theme::rule())
                .flex()
                .flex_col()
                .gap_1()
                .text_xs()
                .child(format!(
                    "状态：{}{}",
                    if installed { "已安装" } else { "未安装" },
                    if invalid { "（已失效）" } else { "" }
                ))
                .child(format!("总大小：{}", format_bytes(item.size_bytes)))
                .child(format!("导入时间：{}", item.imported_at))
                .child(
                    div()
                        .text_color(theme::muted_ink())
                        .child(format!("备份路径：{}", item.source_path)),
                ),
        );

    if let Some(subs) = &item.sub_mods {
        let mut bundle_box = div()
            .p_3()
            .rounded(px(6.0))
            .bg(theme::paper())
            .border_1()
            .border_color(theme::rule())
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .text_xs()
                    .font_semibold()
                    .child(format!("整合包子模组（{} 项）", subs.len())),
            );
        for (sub_idx, sub) in subs.iter().enumerate() {
            let m_toggle = mod_name.clone();
            let c_toggle = sub.name.clone();
            let next_enabled = !sub.enabled;
            let toggle_btn = {
                let b = Button::new(("sub-toggle", sub_idx))
                    .xsmall()
                    .label(if sub.enabled {
                        "已启用"
                    } else {
                        "已停用"
                    });
                let b = if sub.enabled {
                    b.primary()
                } else {
                    b.secondary()
                };
                b.on_click(cx.listener(move |this, _, _, cx| {
                    this.start_toggle_sub_mod(m_toggle.clone(), c_toggle.clone(), next_enabled, cx);
                }))
            };

            let m_rename = mod_name.clone();
            let c_rename = sub.name.clone();
            let rename_btn = Button::new(("sub-rename", sub_idx))
                .secondary()
                .xsmall()
                .label("改名")
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.modal.open_with_text(
                        ActiveModal::RenameSubMod {
                            mod_name: m_rename.clone(),
                            child_name: c_rename.clone(),
                        },
                        c_rename.clone(),
                        window,
                        cx,
                    );
                    this.sync_webview_airspace(cx);
                    cx.notify();
                }));

            bundle_box = bundle_box.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .text_xs()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .flex_1()
                            .child(div().font_semibold().truncate().child(sub.name.clone()))
                            .child(
                                div()
                                    .text_color(theme::muted_ink())
                                    .child(format_bytes(sub.size_bytes)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .flex_shrink_0()
                            .child(toggle_btn)
                            .child(rename_btn),
                    ),
            );
        }
        body = body.child(bundle_box);
    }

    let mut tree_box = div()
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
                .text_xs()
                .font_semibold()
                .child("文件树（支持 _P 三件套联动改名）"),
        );

    let mut flat_rows = Vec::new();
    flatten_file_tree(
        &item.files,
        "",
        0,
        &app.mod_lib.expanded_dirs,
        &mut flat_rows,
    );
    for (row_idx, row) in flat_rows.into_iter().enumerate() {
        let indent = px((row.depth * 14) as f32);
        let size_label = format_bytes(row.size_bytes);
        if row.is_dir {
            let dir_key = row.rel_path.clone();
            let marker = if row.expanded { "▾ " } else { "▸ " };
            tree_box = tree_box.child(
                div()
                    .id(("ft-dir", row_idx))
                    .pl(indent)
                    .py(px(2.0))
                    .rounded(px(4.0))
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::peach()))
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_xs()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.mod_lib.expanded_dirs.remove(&dir_key) {
                            this.mod_lib.expanded_dirs.insert(dir_key.clone());
                        }
                        cx.notify();
                    }))
                    .child(
                        div()
                            .font_semibold()
                            .truncate()
                            .child(format!("{marker}{}", row.name)),
                    )
                    .child(div().text_color(theme::muted_ink()).child(size_label)),
            );
        } else {
            let m_file = mod_name.clone();
            let rel_for_rename = row.rel_path.clone();
            let orig_name = row.name.clone();
            let is_pkg = orig_name.to_ascii_lowercase().ends_with(".pak")
                || orig_name.to_ascii_lowercase().ends_with(".ucas")
                || orig_name.to_ascii_lowercase().ends_with(".utoc");

            let rename_file_btn = div()
                .id(("ft-rename", row_idx))
                .px_1()
                .rounded(px(3.0))
                .cursor_pointer()
                .text_color(theme::vermilion())
                .hover(|s| s.bg(theme::peach()))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.modal.open_with_text(
                        ActiveModal::RenameFile {
                            mod_name: m_file.clone(),
                            rel_path: rel_for_rename.clone(),
                            is_package_file: is_pkg,
                        },
                        orig_name.clone(),
                        window,
                        cx,
                    );
                    this.sync_webview_airspace(cx);
                    cx.notify();
                }))
                .child("改名");

            tree_box = tree_box.child(
                div()
                    .pl(indent + px(12.0))
                    .py(px(1.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .text_xs()
                    .child(div().min_w_0().flex_1().truncate().child(row.name))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .flex_shrink_0()
                            .child(div().text_color(theme::muted_ink()).child(size_label))
                            .child(rename_file_btn),
                    ),
            );
        }
    }
    body = body.child(tree_box);

    Some(
        div()
            .w(px(360.0))
            .h_full()
            .flex_shrink_0()
            .bg(theme::surface_panel())
            .border_l_1()
            .border_color(theme::rule())
            .flex()
            .flex_col()
            .child(
                div()
                    .px_4()
                    .py_2()
                    .border_b_1()
                    .border_color(theme::rule())
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .text_sm()
                            .font_semibold()
                            .truncate()
                            .flex_1()
                            .child(item.name.clone()),
                    )
                    .child(div().flex().gap_1().child(open_src_btn).child(close_btn)),
            )
            .child(body),
    )
}

struct FileTreeRow {
    rel_path: String,
    name: String,
    size_bytes: u64,
    depth: usize,
    is_dir: bool,
    expanded: bool,
}

fn flatten_file_tree(
    entries: &[ModFileEntry],
    prefix: &str,
    depth: usize,
    expanded_dirs: &HashSet<String>,
    out: &mut Vec<FileTreeRow>,
) {
    for entry in entries {
        let rel_path = if prefix.is_empty() {
            entry.name.clone()
        } else {
            format!("{prefix}/{}", entry.name)
        };
        let expanded = entry.directory && expanded_dirs.contains(&rel_path);
        out.push(FileTreeRow {
            rel_path: rel_path.clone(),
            name: entry.name.clone(),
            size_bytes: entry.size_bytes,
            depth,
            is_dir: entry.directory,
            expanded,
        });
        if expanded {
            flatten_file_tree(&entry.children, &rel_path, depth + 1, expanded_dirs, out);
        }
    }
}

/// 辅助在 ModStudioApp 上更新持久化分类排序。
pub fn swap_category_order(config: &mut AppConfigData, from_idx: usize, to_idx: usize) {
    let normalized = normalize_categories(&config.categories);
    let mut ordered = ordered_categories(&normalized, &config.category_order);
    if from_idx < ordered.len() && to_idx < ordered.len() && from_idx != to_idx {
        ordered.swap(from_idx, to_idx);
        config.category_order = ordered.clone();
        if let Err(error) = set_category_order(&ordered) {
            AppLogger::global().error(format!("保存分类排序失败：{error:#}"));
        }
    }
}
