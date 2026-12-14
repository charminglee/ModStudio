//! 模组库主视图（1:1 复刻原版：墨黑角色侧栏＋4 色发光呼吸框＋大标题朱红条＋斜切黑底分组＋棕色圆角卡＋440px 暗墨滑出详情抽屉＋底部暗墨批量浮条）。

use std::collections::HashSet;
use std::time::{Duration, Instant};

use gpui_kit::component::StyledExt as _;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window, div, px, rgb,
};
use modstudio_core::cache::format_bytes;
use modstudio_core::config::{AppConfigData, set_category_order, set_last_category};
use modstudio_core::logger::AppLogger;
use modstudio_mods::logic::{
    ALL_CATEGORY, OTHER_CATEGORY, category_for_mod, count_by_category, filter_by_category,
    group_by_secondary_name, normalize_categories, ordered_categories,
};
use modstudio_mods::scanner::scan_mod_library;
use modstudio_mods::{BatchModAction, ModFileEntry, ModInfo};

use crate::assets::svg_icon;
use crate::graphics::{CharacterWave, trapezoid_group_heading};
use crate::views::modals::ActiveModal;
use crate::views::sidebar::{SidebarEntry, SidebarIcon, render_sidebar};
use crate::{ModStudioApp, theme};

const WAVE_DURATION: Duration = Duration::from_millis(620);
const DRAWER_ENTER_DURATION: Duration = Duration::from_millis(180);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusFilter {
    All,
    Installed,
    NotInstalled,
    Invalid,
}

#[derive(Debug, Clone)]
pub struct ActiveWave {
    pub category: String,
    pub local_x: f32,
    pub local_y: f32,
    pub started_at: Instant,
}

pub struct ModLibraryState {
    pub selected_category: String,
    pub status_filter: StatusFilter,
    pub search_input: Entity<InputState>,
    pub selected_mod_name: Option<String>,
    pub detail_open: bool,
    pub detail_opened_at: Option<Instant>,
    pub detail_more_open: bool,
    pub expanded_dirs: HashSet<String>,
    pub batch_mode: bool,
    pub selected_batch: HashSet<String>,
    pub mods: Vec<ModInfo>,
    pub backups_unavailable: bool,
    pub active_wave: Option<ActiveWave>,
}

impl ModLibraryState {
    pub fn new(
        config: &AppConfigData,
        window: &mut Window,
        cx: &mut Context<ModStudioApp>,
    ) -> Self {
        let search_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("搜索当前分类的模组"));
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
            detail_opened_at: None,
            detail_more_open: false,
            expanded_dirs: HashSet::new(),
            batch_mode: false,
            selected_batch: HashSet::new(),
            mods: Vec::new(),
            backups_unavailable: false,
            active_wave: None,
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

    /// 供主壳查询当前角色波纹或抽屉滑入是否仍在动画中。
    pub fn has_running_motion(&mut self) -> bool {
        let mut active = false;
        if let Some(wave) = &self.active_wave {
            if wave.started_at.elapsed() >= WAVE_DURATION {
                self.active_wave = None;
            } else {
                active = true;
            }
        }
        if let Some(opened_at) = self.detail_opened_at {
            if opened_at.elapsed() >= DRAWER_ENTER_DURATION {
                self.detail_opened_at = None;
            } else {
                active = true;
            }
        }
        active
    }
}

pub fn render_mod_library_view(
    app: &mut ModStudioApp,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<> {
    let normalized = normalize_categories(&app.config.categories);
    let ordered = ordered_categories(&normalized, &app.config.category_order);
    let counts = count_by_category(&app.mod_lib.mods, &normalized);

    let sidebar = render_character_sidebar(app, &ordered, &counts, cx);
    let library = render_mod_list(app, &normalized, cx);

    div()
        .relative()
        .flex()
        .size_full()
        .min_h_0()
        .child(sidebar)
        .child(library)
}

/// 顶层渲染右侧通顶 440px 暗墨详情抽屉（覆盖顶栏右半侧，窗口 6 键浮于其上，1:1 对齐原版 `step_6.png`）。
pub fn render_mod_detail_overlay(
    app: &ModStudioApp,
    cx: &mut Context<ModStudioApp>,
) -> Option<impl IntoElement + use<>> {
    if !app.mod_lib.detail_open {
        return None;
    }
    let normalized = normalize_categories(&app.config.categories);
    render_mod_detail_drawer(app, &normalized, cx)
}

fn render_character_sidebar(
    app: &mut ModStudioApp,
    ordered: &[String],
    counts: &std::collections::HashMap<String, usize>,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<> {
    let selected = app.mod_lib.selected_category.clone();
    let color_phase = app.character_color_phase();
    let active_wave = app.mod_lib.active_wave.clone();

    let mut items = Vec::with_capacity(ordered.len());
    for (idx, cat) in ordered.iter().enumerate() {
        let count = counts.get(cat).copied().unwrap_or(0);
        let is_active = selected == *cat;
        let palette = theme::character_palette(cat);
        let icon = match app.avatars.get_or_load(cat) {
            Some(img_rc) => SidebarIcon::Avatar(img_rc),
            None => SidebarIcon::Svg("icons/blocks.svg"),
        };
        let wave = active_wave.as_ref().and_then(|w| {
            if w.category == *cat {
                let p = (w.started_at.elapsed().as_secs_f32() / WAVE_DURATION.as_secs_f32())
                    .clamp(0.0, 1.0);
                Some(CharacterWave {
                    local_x: w.local_x,
                    local_y: w.local_y,
                    progress: p,
                })
            } else {
                None
            }
        });

        let target = cat.clone();
        let has_palette = palette.is_some();
        items.push(SidebarEntry {
            id: format!("cat-char-{idx}").into(),
            label: cat.clone().into(),
            icon,
            count: Some(count),
            active: is_active,
            palette,
            wave,
            on_click: Box::new(cx.listener(move |this, _, _, cx| {
                this.mod_lib.selected_category = target.clone();
                this.mod_lib.status_filter = StatusFilter::All;
                this.mod_lib.detail_open = false;
                this.mod_lib.detail_more_open = false;
                this.mod_lib.selected_batch.clear();
                this.mod_lib.batch_mode = false;
                if has_palette && !this.reduced_motion {
                    this.mod_lib.active_wave = Some(ActiveWave {
                        category: target.clone(),
                        local_x: 92.0,
                        local_y: 24.0,
                        started_at: Instant::now(),
                    });
                }
                let _ = set_last_category(&target);
                cx.notify();
            })),
        });
    }

    let other_count = counts.get(OTHER_CATEGORY).copied().unwrap_or(0);
    let all_count = counts.get(ALL_CATEGORY).copied().unwrap_or(0);

    let footer_items = vec![
        SidebarEntry {
            id: "cat-footer-other".into(),
            label: OTHER_CATEGORY.into(),
            icon: SidebarIcon::Svg("icons/blocks.svg"),
            count: Some(other_count),
            active: selected == OTHER_CATEGORY,
            palette: None,
            wave: None,
            on_click: Box::new(cx.listener(|this, _, _, cx| {
                this.mod_lib.selected_category = OTHER_CATEGORY.to_string();
                this.mod_lib.status_filter = StatusFilter::All;
                this.mod_lib.detail_open = false;
                this.mod_lib.selected_batch.clear();
                this.mod_lib.batch_mode = false;
                let _ = set_last_category(OTHER_CATEGORY);
                cx.notify();
            })),
        },
        SidebarEntry {
            id: "cat-footer-all".into(),
            label: "全部模组".into(),
            icon: SidebarIcon::Svg("icons/blocks.svg"),
            count: Some(all_count),
            active: selected == ALL_CATEGORY,
            palette: None,
            wave: None,
            on_click: Box::new(cx.listener(|this, _, _, cx| {
                this.mod_lib.selected_category = ALL_CATEGORY.to_string();
                this.mod_lib.status_filter = StatusFilter::All;
                this.mod_lib.detail_open = false;
                this.mod_lib.selected_batch.clear();
                this.mod_lib.batch_mode = false;
                let _ = set_last_category(ALL_CATEGORY);
                cx.notify();
            })),
        },
    ];

    render_sidebar(
        "mod-category-sidebar-scroll",
        items,
        footer_items,
        Some("暂无角色分类"),
        color_phase,
    )
}

fn render_mod_list(
    app: &ModStudioApp,
    categories: &[String],
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<> {
    let category = app.mod_lib.selected_category.clone();
    let heading_title = if category == ALL_CATEGORY {
        "全部模组".to_string()
    } else {
        category.clone()
    };
    let search = app
        .mod_lib
        .search_input
        .read(cx)
        .value()
        .trim()
        .to_lowercase();
    let status_filter = app.mod_lib.status_filter;
    let selected_mod = app.mod_lib.selected_mod_name.clone();
    let detail_open = app.mod_lib.detail_open;
    let busy = app.busy_activity.is_some();
    let selected_batch = app.mod_lib.selected_batch.clone();
    let selection_mode = !selected_batch.is_empty();

    let in_cat = filter_by_category(&app.mod_lib.mods, &category, categories);
    let searched: Vec<&ModInfo> = in_cat
        .into_iter()
        .filter(|m| search.is_empty() || m.name.to_lowercase().contains(&search))
        .collect();

    let count_all = searched.len();
    let count_installed = searched.iter().filter(|m| m.installed).count();
    let count_not_installed = searched
        .iter()
        .filter(|m| !m.installed && !m.invalid)
        .count();
    let count_invalid = searched.iter().filter(|m| m.invalid).count();

    let visible: Vec<&ModInfo> = searched
        .into_iter()
        .filter(|m| match status_filter {
            StatusFilter::All => true,
            StatusFilter::Installed => m.installed,
            StatusFilter::NotInstalled => !m.installed && !m.invalid,
            StatusFilter::Invalid => m.invalid,
        })
        .collect();

    let visible_names: Vec<String> = visible.iter().map(|m| m.name.clone()).collect();
    let all_visible_selected =
        !visible_names.is_empty() && visible_names.iter().all(|n| selected_batch.contains(n));

    let install_all_btn = div()
        .id("mod-install-all")
        .h(px(36.0))
        .px(px(16.0))
        .rounded(px(6.0))
        .bg(theme::vermilion())
        .border_1()
        .border_color(theme::vermilion())
        .cursor_pointer()
        .hover(|s| s.bg(theme::vermilion_hover()))
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .text_size(px(14.0))
        .font_semibold()
        .text_color(theme::cream())
        .on_click(cx.listener(|this, _, _, cx| {
            this.start_install_or_uninstall_all(true, cx);
        }))
        .child("全部安装");

    let uninstall_all_btn = div()
        .id("mod-uninstall-all")
        .h(px(36.0))
        .px(px(16.0))
        .rounded(px(6.0))
        .bg(theme::cream())
        .border_1()
        .border_color(theme::border_control())
        .cursor_pointer()
        .hover(|s| s.bg(theme::sand_pill()))
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .text_size(px(14.0))
        .font_semibold()
        .text_color(theme::ink())
        .on_click(cx.listener(|this, _, _, cx| {
            this.start_install_or_uninstall_all(false, cx);
        }))
        .child("全部卸载");

    let refresh_btn = div()
        .id("mod-rescan")
        .w(px(36.0))
        .h(px(36.0))
        .rounded(px(6.0))
        .bg(theme::cream())
        .border_1()
        .border_color(theme::border_control())
        .cursor_pointer()
        .hover(|s| s.bg(theme::sand_pill()))
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .on_click(cx.listener(|this, _, _, cx| {
            this.mod_lib.rescan(&this.config);
            cx.notify();
        }))
        .child(svg_icon("icons/refresh-cw.svg", 16.0, theme::ink()));

    // 搜索框（原版：左放大镜图标 + 全宽米白输入框，高 36px）
    let search_row = div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .h(px(36.0))
                .px(px(10.0))
                .rounded(px(6.0))
                .bg(theme::cream())
                .border_1()
                .border_color(theme::border_control())
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(svg_icon("icons/search.svg", 15.0, theme::muted_ink()))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(Input::new(&app.mod_lib.search_input).appearance(false)),
                ),
        )
        .child(install_all_btn)
        .child(uninstall_all_btn)
        .child(refresh_btn);

    let filter_pill = |id: &'static str,
                       label: &'static str,
                       count: usize,
                       target: StatusFilter,
                       cx: &mut Context<ModStudioApp>| {
        let active = status_filter == target;
        div()
            .id(id)
            .h(px(30.0))
            .px(px(13.0))
            .rounded(px(6.0))
            .cursor_pointer()
            .bg(if active {
                theme::vermilion()
            } else {
                theme::sand_pill()
            })
            .text_color(if active { theme::cream() } else { theme::ink() })
            .flex()
            .items_center()
            .gap(px(8.0))
            .text_size(px(12.0))
            .font_bold()
            .on_click(cx.listener(move |this, _, _, cx| {
                this.mod_lib.status_filter = target;
                this.mod_lib.selected_batch.clear();
                cx.notify();
            }))
            .child(label)
            .child(count.to_string())
    };

    let f_all = filter_pill("f-all", "全部", count_all, StatusFilter::All, cx);
    let f_ins = filter_pill(
        "f-ins",
        "已安装",
        count_installed,
        StatusFilter::Installed,
        cx,
    );
    let f_un = filter_pill(
        "f-un",
        "未安装",
        count_not_installed,
        StatusFilter::NotInstalled,
        cx,
    );
    let f_inv = filter_pill("f-inv", "失效", count_invalid, StatusFilter::Invalid, cx);

    let mut scroll = div()
        .id("mod-list-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .pt(px(3.0))
        .pb(if selection_mode { px(110.0) } else { px(20.0) })
        .flex()
        .flex_col()
        .gap(px(10.0));

    if app.mod_lib.backups_unavailable {
        scroll = scroll.child(render_empty_library_state(
            "无法读取模组备份目录",
            "请前往「设置」检查并配置正确的模组备份目录。",
            None,
        ));
    } else if visible.is_empty() {
        let filtered = !search.is_empty() || status_filter != StatusFilter::All;
        let action_btn = if filtered {
            div()
                .id("empty-clear-filter")
                .h(px(36.0))
                .px(px(16.0))
                .rounded(px(6.0))
                .bg(theme::cream())
                .border_1()
                .border_color(theme::border_control())
                .cursor_pointer()
                .hover(|s| s.bg(theme::sand_pill()))
                .flex()
                .items_center()
                .text_size(px(14.0))
                .font_semibold()
                .text_color(theme::ink())
                .on_click(cx.listener(|this, _, window, cx| {
                    this.mod_lib
                        .search_input
                        .update(cx, |s, cx| s.set_value(String::new(), window, cx));
                    this.mod_lib.status_filter = StatusFilter::All;
                    cx.notify();
                }))
                .child("清空筛选")
        } else {
            div()
                .id("empty-import-mod")
                .h(px(36.0))
                .px(px(16.0))
                .rounded(px(6.0))
                .bg(theme::vermilion())
                .cursor_pointer()
                .hover(|s| s.bg(theme::vermilion_hover()))
                .flex()
                .items_center()
                .text_size(px(14.0))
                .font_semibold()
                .text_color(theme::cream())
                .on_click(cx.listener(|this, _, window, cx| {
                    this.pick_and_enqueue_archives(window, cx);
                }))
                .child("导入模组")
        };
        scroll = scroll.child(render_empty_library_state(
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
        ));
    } else {
        let groups = group_by_secondary_name(&visible, categories);
        for (g_idx, group) in groups.into_iter().enumerate() {
            let group_label = if group.secondary.is_empty() {
                "其他模组".to_string()
            } else {
                group.secondary.clone()
            };
            let show_heading = category != OTHER_CATEGORY;
            let row_count = group.mods.len();

            let mut group_rows = div()
                .w_full()
                .rounded(px(8.0))
                .overflow_hidden()
                .border_2()
                .border_color(theme::card_border())
                .flex()
                .flex_col();

            for (m_idx, item) in group.mods.into_iter().enumerate() {
                let is_last = m_idx + 1 == row_count;
                let is_active = detail_open && selected_mod.as_deref() == Some(item.name.as_str());
                let is_checked = selected_batch.contains(&item.name);

                let display_name = if category != ALL_CATEGORY
                    && let Some(stripped) = item.name.strip_prefix(&format!("{category}-"))
                {
                    stripped.to_string()
                } else {
                    item.name.clone()
                };

                let row_bg = if is_active || is_checked {
                    theme::mod_row_active()
                } else {
                    theme::mod_row_bg()
                };

                let (status_icon, status_text, status_color) = if item.invalid {
                    ("icons/triangle-alert.svg", "已失效", theme::warning())
                } else if item.installed {
                    ("icons/check.svg", "已安装", theme::success())
                } else {
                    ("icons/circle.svg", "未安装", theme::muted_ink())
                };

                let name_for_open = item.name.clone();
                let name_for_check = item.name.clone();
                let name_for_action = item.name.clone();
                let installed = item.installed;
                let invalid = item.invalid;

                let install_btn_bg = if installed || invalid {
                    theme::cream()
                } else {
                    theme::vermilion()
                };
                let install_btn_fg = if installed || invalid {
                    theme::ink()
                } else {
                    theme::cream()
                };
                let install_btn_border = if installed || invalid {
                    theme::border_control()
                } else {
                    theme::vermilion()
                };
                let install_btn_hover = if installed || invalid {
                    theme::sand_pill()
                } else {
                    theme::vermilion_hover()
                };
                let install_label = if installed {
                    "卸载"
                } else if invalid {
                    "仍要安装"
                } else {
                    "安装"
                };

                let action_btn = div()
                    .id(("mod-act", g_idx * 10000 + m_idx))
                    .h(px(32.0))
                    .min_w(px(59.0))
                    .px(px(12.0))
                    .rounded(px(6.0))
                    .bg(install_btn_bg)
                    .border_1()
                    .border_color(install_btn_border)
                    .cursor_pointer()
                    .hover(move |s| s.bg(install_btn_hover))
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_shrink_0()
                    .text_size(px(12.0))
                    .font_semibold()
                    .text_color(install_btn_fg)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if busy {
                            return;
                        }
                        if installed {
                            this.start_uninstall_mod(name_for_action.clone(), cx);
                        } else {
                            this.start_install_mod(name_for_action.clone(), cx);
                        }
                    }))
                    .child(install_label);

                let checkbox = div()
                    .id(("mod-chk", g_idx * 10000 + m_idx))
                    .w(px(22.0))
                    .h(px(22.0))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.mod_lib.selected_batch.remove(&name_for_check) {
                            this.mod_lib.selected_batch.insert(name_for_check.clone());
                        }
                        this.mod_lib.batch_mode = !this.mod_lib.selected_batch.is_empty();
                        cx.notify();
                    }))
                    .child(
                        div()
                            .w(px(16.0))
                            .h(px(16.0))
                            .rounded(px(4.0))
                            .border_1()
                            .border_color(if is_checked {
                                theme::vermilion()
                            } else if selection_mode {
                                theme::muted_ink()
                            } else {
                                gpui_kit::transparent_black()
                            })
                            .bg(if is_checked {
                                theme::vermilion()
                            } else {
                                gpui_kit::transparent_black()
                            })
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(is_checked, |c| {
                                c.child(svg_icon("icons/check.svg", 12.0, theme::cream()))
                            }),
                    );

                let meta_size = format_bytes(item.size_bytes);
                let meta_time = format_imported_at(&item.imported_at);
                let bundle_badge = item
                    .sub_mods
                    .as_ref()
                    .filter(|s| !s.is_empty())
                    .map(|subs| format!("整合包  ·  {} 个子模组", subs.len()));

                let mut row_el = div()
                    .id(("mod-row", g_idx * 10000 + m_idx))
                    .relative()
                    .w_full()
                    .min_h(px(66.0))
                    .px(px(9.0))
                    .py(px(10.0))
                    .bg(row_bg)
                    .hover(|s| s.bg(theme::mod_row_hover()))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(px(9.0))
                    .when(!is_last, |el| el.border_b_1().border_color(theme::rule()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.mod_lib.selected_batch.is_empty() {
                            if !this.mod_lib.selected_batch.remove(&name_for_open) {
                                this.mod_lib.selected_batch.insert(name_for_open.clone());
                            }
                            this.mod_lib.batch_mode = !this.mod_lib.selected_batch.is_empty();
                        } else {
                            this.mod_lib.selected_mod_name = Some(name_for_open.clone());
                            this.mod_lib.detail_open = true;
                            this.mod_lib.detail_more_open = false;
                            if !this.reduced_motion {
                                this.mod_lib.detail_opened_at = Some(Instant::now());
                            }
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
                                .bg(theme::vermilion()),
                        )
                    })
                    .child(checkbox)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .text_size(px(15.0))
                                    .font_bold()
                                    .text_color(theme::ink())
                                    .truncate()
                                    .child(display_name),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .text_size(px(10.0))
                                    .text_color(theme::muted_ink())
                                    .when_some(bundle_badge, |meta, badge| {
                                        meta.child(
                                            div()
                                                .font_extrabold()
                                                .text_color(theme::vermilion())
                                                .child(badge),
                                        )
                                    })
                                    .child(format!("{meta_size}  ·  {meta_time}")),
                            ),
                    )
                    .child(
                        div()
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
                    .child(action_btn);

                if is_active {
                    row_el = row_el.bg(theme::mod_row_active());
                }
                group_rows = group_rows.child(row_el);
            }

            let mut group_box = div().flex().flex_col();
            if show_heading {
                group_box = group_box.child(trapezoid_group_heading(group_label));
            }
            group_box = group_box.child(group_rows);
            scroll = scroll.child(group_box);
        }
    }

    // 底部居中悬浮暗墨批量操作胶囊（对齐 `.batch-surface`）
    let batch_bar = selection_mode.then(|| {
        let names: Vec<String> = selected_batch.iter().cloned().collect();
        let count = names.len();
        let visible_for_all = visible_names.clone();

        let make_batch_btn = |id: &'static str,
                              icon: &'static str,
                              label: &'static str,
                              action: BatchModAction,
                              cx: &mut Context<ModStudioApp>| {
            let targets = names.clone();
            div()
                .id(id)
                .h(px(30.0))
                .px(px(10.0))
                .rounded(px(6.0))
                .bg(theme::cream())
                .cursor_pointer()
                .hover(|s| s.bg(theme::sand_pill()))
                .flex()
                .items_center()
                .gap(px(5.0))
                .text_size(px(11.0))
                .font_semibold()
                .text_color(theme::ink())
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.start_batch_action(action, targets.clone(), cx);
                }))
                .child(svg_icon(icon, 13.0, theme::ink()))
                .child(label)
        };

        let b_all = div()
            .id("batch-select-all")
            .h(px(30.0))
            .px(px(10.0))
            .rounded(px(6.0))
            .bg(theme::cream())
            .cursor_pointer()
            .hover(|s| s.bg(theme::sand_pill()))
            .flex()
            .items_center()
            .gap(px(5.0))
            .text_size(px(11.0))
            .font_semibold()
            .text_color(theme::ink())
            .on_click(cx.listener(move |this, _, _, cx| {
                if all_visible_selected {
                    this.mod_lib.selected_batch.clear();
                } else {
                    for n in &visible_for_all {
                        this.mod_lib.selected_batch.insert(n.clone());
                    }
                }
                cx.notify();
            }))
            .child(svg_icon("icons/list-checks.svg", 13.0, theme::ink()))
            .child("全选");

        let b_ins = make_batch_btn(
            "batch-ins",
            "icons/download.svg",
            "安装",
            BatchModAction::Install,
            cx,
        );
        let b_un = make_batch_btn(
            "batch-un",
            "icons/package-open.svg",
            "卸载",
            BatchModAction::Uninstall,
            cx,
        );
        let b_re = make_batch_btn(
            "batch-re",
            "icons/refresh-ccw.svg",
            "重新安装",
            BatchModAction::Reinstall,
            cx,
        );
        let b_inv = make_batch_btn(
            "batch-inv",
            "icons/triangle-alert.svg",
            "标记失效",
            BatchModAction::MarkInvalid,
            cx,
        );
        let b_uninv = make_batch_btn(
            "batch-uninv",
            "icons/check.svg",
            "取消失效",
            BatchModAction::UnmarkInvalid,
            cx,
        );

        let names_for_del = names.clone();
        let b_del = div()
            .id("batch-del")
            .h(px(30.0))
            .px(px(10.0))
            .rounded(px(6.0))
            .bg(theme::destructive())
            .cursor_pointer()
            .hover(|s| s.bg(theme::vermilion_hover()))
            .flex()
            .items_center()
            .gap(px(5.0))
            .text_size(px(11.0))
            .font_semibold()
            .text_color(theme::cream())
            .on_click(cx.listener(move |this, _, _, cx| {
                this.modal.active = Some(ActiveModal::ConfirmBatchDelete {
                    mod_names: names_for_del.clone(),
                });
                this.sync_webview_airspace(cx);
                cx.notify();
            }))
            .child(svg_icon("icons/trash.svg", 13.0, theme::cream()))
            .child("删除");

        let b_cancel = div()
            .id("batch-cancel")
            .h(px(30.0))
            .px(px(10.0))
            .rounded(px(6.0))
            .bg(theme::cream())
            .cursor_pointer()
            .hover(|s| s.bg(theme::sand_pill()))
            .flex()
            .items_center()
            .gap(px(5.0))
            .text_size(px(11.0))
            .font_semibold()
            .text_color(theme::ink())
            .on_click(cx.listener(|this, _, _, cx| {
                this.mod_lib.selected_batch.clear();
                this.mod_lib.batch_mode = false;
                cx.notify();
            }))
            .child(svg_icon("icons/x.svg", 13.0, theme::ink()))
            .child("取消");

        div()
            .absolute()
            .bottom(px(20.0))
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .child(
                div()
                    .p(px(10.0))
                    .rounded(px(12.0))
                    .bg(theme::ink())
                    .border_1()
                    .border_color(rgb(0x8a8377))
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .px(px(8.0))
                            .text_size(px(12.0))
                            .font_semibold()
                            .text_color(theme::paper())
                            .child(format!("已选 {count} 个")),
                    )
                    .child(div().w(px(1.0)).h(px(20.0)).bg(theme::dark_rule()))
                    .child(b_all)
                    .child(b_ins)
                    .child(b_un)
                    .child(b_re)
                    .child(b_inv)
                    .child(b_uninv)
                    .child(b_del)
                    .child(div().w(px(1.0)).h(px(20.0)).bg(theme::dark_rule()))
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
        .bg(theme::surface_paper())
        .child(
            div()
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
                                        .text_color(theme::ink())
                                        .child(heading_title),
                                )
                                .child(
                                    div()
                                        .w(px(38.0))
                                        .h(px(4.0))
                                        .mb(px(8.0))
                                        .bg(theme::vermilion()),
                                ),
                        )
                        .child(
                            div()
                                .mt(px(8.0))
                                .text_size(px(12.0))
                                .text_color(theme::ink())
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
                        .border_color(theme::rule())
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

fn render_empty_library_state(
    title: &'static str,
    description: &'static str,
    action: Option<gpui_kit::Stateful<gpui_kit::Div>>,
) -> impl IntoElement + use<> {
    div()
        .w_full()
        .min_h(px(280.0))
        .p(px(24.0))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(14.0))
        .child(svg_icon("icons/blocks.svg", 42.0, rgb(0x9a8d7a).into()))
        .child(
            div()
                .text_size(px(19.0))
                .font_bold()
                .text_color(theme::ink())
                .child(title),
        )
        .child(
            div()
                .text_size(px(12.0))
                .text_color(rgb(0x766b5e))
                .child(description),
        )
        .when_some(action, |col, btn| col.child(btn))
}

/// 1:1 复刻原版 `.app-drawer` 440px 暗墨右侧滑出详情抽屉（对齐参考截图 `step_6.png`）。
fn render_mod_detail_drawer(
    app: &ModStudioApp,
    categories: &[String],
    cx: &mut Context<ModStudioApp>,
) -> Option<impl IntoElement + use<>> {
    let selected_name = app.mod_lib.selected_mod_name.as_deref()?;
    let item = app
        .mod_lib
        .mods
        .iter()
        .find(|m| m.name == selected_name)?
        .clone();
    let busy = app.busy_activity.is_some();
    let more_open = app.mod_lib.detail_more_open;

    // 180ms 滑入偏移
    let slide_offset = if let Some(opened_at) = app.mod_lib.detail_opened_at {
        let t = (opened_at.elapsed().as_secs_f32() / DRAWER_ENTER_DURATION.as_secs_f32())
            .clamp(0.0, 1.0);
        let eased = 1.0 - (1.0 - t).powi(3);
        (1.0 - eased) * 160.0
    } else {
        0.0
    };

    let (status_icon, status_text, status_color) = if item.invalid {
        ("icons/triangle-alert.svg", "已失效", theme::warning())
    } else if item.installed {
        ("icons/check.svg", "已安装", theme::success())
    } else {
        ("icons/circle.svg", "未安装", theme::muted_ink())
    };

    let file_count = count_files(&item.files);
    let mod_category = category_for_mod(&item, categories);

    let name_rename = item.name.clone();
    let rename_btn = div()
        .id("drawer-rename-mod")
        .w(px(28.0))
        .h(px(28.0))
        .rounded(px(6.0))
        .cursor_pointer()
        .hover(|s| s.bg(theme::window_control_hover()))
        .flex()
        .items_center()
        .justify_center()
        .on_click(cx.listener(move |this, _, window, cx| {
            this.modal.open_with_text(
                ActiveModal::RenameMod {
                    mod_name: name_rename.clone(),
                },
                name_rename.clone(),
                window,
                cx,
            );
            this.sync_webview_airspace(cx);
            cx.notify();
        }))
        .child(svg_icon("icons/pencil.svg", 17.0, theme::ink_muted()));

    // 整合包子模组区
    let bundle_section = item
        .sub_mods
        .as_ref()
        .filter(|s| !s.is_empty())
        .map(|subs| {
            let mut list = div()
                .p(px(6.0))
                .rounded(px(8.0))
                .border_1()
                .border_color(theme::dark_panel_border())
                .flex()
                .flex_col()
                .gap(px(2.0));
            for (idx, sub) in subs.iter().enumerate() {
                let m_t = item.name.clone();
                let c_t = sub.name.clone();
                let next_en = !sub.enabled;
                let m_r = item.name.clone();
                let c_r = sub.name.clone();
                list = list.child(
                    div()
                        .px(px(8.0))
                        .py(px(6.0))
                        .rounded(px(4.0))
                        .hover(|s| s.bg(theme::rgb_with_alpha(0xffffff, 0.05)))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id(("drawer-sub-toggle", idx))
                                .flex_1()
                                .min_w_0()
                                .cursor_pointer()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.start_toggle_sub_mod(
                                        m_t.clone(),
                                        c_t.clone(),
                                        next_en,
                                        cx,
                                    );
                                }))
                                .child(svg_icon(
                                    if sub.enabled {
                                        "icons/check.svg"
                                    } else {
                                        "icons/circle.svg"
                                    },
                                    14.0,
                                    if sub.enabled {
                                        rgb(0x7ac79b).into()
                                    } else {
                                        theme::ink_muted()
                                    },
                                ))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(px(13.0))
                                        .text_color(theme::paper())
                                        .child(sub.name.clone()),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(theme::ink_muted())
                                .child(format_bytes(sub.size_bytes)),
                        )
                        .child(
                            div()
                                .id(("drawer-sub-ren", idx))
                                .p(px(3.0))
                                .rounded(px(4.0))
                                .cursor_pointer()
                                .hover(|s| s.bg(theme::window_control_hover()))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.modal.open_with_text(
                                        ActiveModal::RenameSubMod {
                                            mod_name: m_r.clone(),
                                            child_name: c_r.clone(),
                                        },
                                        c_r.clone(),
                                        window,
                                        cx,
                                    );
                                    this.sync_webview_airspace(cx);
                                    cx.notify();
                                }))
                                .child(svg_icon("icons/pencil.svg", 13.0, theme::ink_muted())),
                        ),
                );
            }
            div()
                .mb(px(20.0))
                .flex()
                .flex_col()
                .child(drawer_section_heading("子模组"))
                .child(list)
        });

    // 文件树面板
    let mut file_panel = div()
        .p(px(6.0))
        .rounded(px(8.0))
        .border_1()
        .border_color(theme::dark_panel_border())
        .flex()
        .flex_col()
        .gap(px(2.0));
    if item.files.is_empty() {
        file_panel = file_panel.child(
            div()
                .p(px(14.0))
                .text_size(px(13.0))
                .text_color(theme::ink_muted())
                .child("此模组暂无文件"),
        );
    } else {
        let mut idx_counter = 0usize;
        let mut rows_vec = Vec::new();
        append_file_tree_rows(
            &mut rows_vec,
            &item.name,
            &item.files,
            "",
            0,
            &app.mod_lib.expanded_dirs,
            &mut idx_counter,
            cx,
        );
        file_panel = file_panel.children(rows_vec);
    }

    // 元数据面板
    let meta_panel = div()
        .p(px(12.0))
        .rounded(px(8.0))
        .border_1()
        .border_color(theme::dark_panel_border())
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(drawer_meta_row("文件大小", format_bytes(item.size_bytes)))
        .child(drawer_meta_row("文件数量", format!("{file_count} 个")))
        .child(drawer_meta_row(
            "导入时间",
            format_imported_at(&item.imported_at),
        ))
        .child(drawer_meta_row("角色分类", mod_category.to_string()))
        .child(drawer_meta_row("源目录", item.source_path.clone()));

    // 底部 2 列 6 按钮网格 + 底部 43px 主按钮（严格复刻 step_6.png）
    let n_repack = item.name.clone();
    let n_reins = item.name.clone();
    let n_add = item.name.clone();
    let src_open = item.source_path.clone();
    let ins_open = app.config.mods_directory.clone();
    let installed = item.installed;
    let invalid = item.invalid;

    let b_repack = drawer_white_btn(
        "d-act-repack",
        "icons/package.svg",
        "重新打包",
        busy,
        cx.listener(move |this, _, _, cx| this.start_repackage_mod(n_repack.clone(), cx)),
    );
    let b_reins = drawer_white_btn(
        "d-act-reins",
        "icons/refresh-cw.svg",
        "重新安装",
        busy || !installed,
        cx.listener(move |this, _, _, cx| this.start_reinstall_mod(n_reins.clone(), cx)),
    );
    let b_add = drawer_white_btn(
        "d-act-add",
        "icons/folder-input.svg",
        "添加",
        busy,
        cx.listener(move |this, _, _, cx| this.start_add_from_archive(n_add.clone(), cx)),
    );
    let b_open_src = drawer_white_btn(
        "d-act-open-src",
        "icons/folder-open.svg",
        "打开源目录",
        false,
        move |_, _, _| {
            let _ = std::process::Command::new("explorer.exe")
                .arg(&src_open)
                .spawn();
        },
    );
    let b_open_ins = drawer_white_btn(
        "d-act-open-ins",
        "icons/folder-open.svg",
        "打开安装目录",
        !installed,
        move |_, _, _| {
            let _ = std::process::Command::new("explorer.exe")
                .arg(&ins_open)
                .spawn();
        },
    );
    let b_more = drawer_white_btn(
        "d-act-more",
        "icons/ellipsis.svg",
        "更多操作",
        false,
        cx.listener(|this, _, _, cx| {
            this.mod_lib.detail_more_open = !this.mod_lib.detail_more_open;
            cx.notify();
        }),
    );

    let more_panel = more_open.then(|| {
        let n_rep = item.name.clone();
        let n_exp = item.name.clone();
        let n_inv = item.name.clone();
        let n_del = item.name.clone();
        div()
            .mb(px(8.0))
            .p(px(8.0))
            .rounded(px(8.0))
            .bg(theme::dark_header())
            .border_1()
            .border_color(theme::dark_border())
            .flex()
            .flex_wrap()
            .gap(px(6.0))
            .child(drawer_small_action(
                "d-more-replace",
                "替换压缩包",
                false,
                cx.listener(move |this, _, _, cx| {
                    this.mod_lib.detail_more_open = false;
                    this.start_replace_from_archive(n_rep.clone(), cx);
                }),
            ))
            .child(drawer_small_action(
                "d-more-export",
                "导出 ZIP",
                false,
                cx.listener(move |this, _, _, cx| {
                    this.mod_lib.detail_more_open = false;
                    this.start_export_zip(n_exp.clone(), cx);
                }),
            ))
            .child(drawer_small_action(
                "d-more-invalid",
                if invalid {
                    "取消失效标记"
                } else {
                    "标记失效"
                },
                false,
                cx.listener(move |this, _, _, cx| {
                    this.mod_lib.detail_more_open = false;
                    this.start_toggle_invalid(n_inv.clone(), !invalid, cx);
                }),
            ))
            .child(drawer_small_action(
                "d-more-delete",
                "删除模组",
                true,
                cx.listener(move |this, _, _, cx| {
                    this.mod_lib.detail_more_open = false;
                    this.modal.active = Some(ActiveModal::ConfirmDeleteMod {
                        mod_name: n_del.clone(),
                    });
                    this.sync_webview_airspace(cx);
                    cx.notify();
                }),
            ))
    });

    let n_primary = item.name.clone();
    let primary_btn = div()
        .id("d-act-primary")
        .mt(px(8.0))
        .w_full()
        .h(px(43.0))
        .rounded(px(6.0))
        .cursor_pointer()
        .bg(if installed {
            theme::cream()
        } else {
            theme::vermilion()
        })
        .border_1()
        .border_color(if installed {
            theme::border_control()
        } else {
            theme::vermilion()
        })
        .hover(move |s| {
            if installed {
                s.bg(theme::sand_pill())
            } else {
                s.bg(theme::vermilion_hover())
            }
        })
        .flex()
        .items_center()
        .justify_center()
        .gap(px(8.0))
        .text_size(px(15.0))
        .font_semibold()
        .text_color(if installed {
            theme::ink()
        } else {
            theme::cream()
        })
        .on_click(cx.listener(move |this, _, _, cx| {
            if busy {
                return;
            }
            if installed {
                this.start_uninstall_mod(n_primary.clone(), cx);
            } else {
                this.start_install_mod(n_primary.clone(), cx);
            }
        }))
        .child(svg_icon(
            "icons/package-open.svg",
            17.0,
            if installed {
                theme::ink()
            } else {
                theme::cream()
            },
        ))
        .child(if installed { "卸载" } else { "安装" });

    Some(
        div()
            .absolute()
            .inset_0()
            .flex()
            .child(
                // 左侧点击关闭抽屉的轻遮罩
                div()
                    .id("drawer-backdrop")
                    .flex_1()
                    .h_full()
                    .bg(theme::drawer_overlay())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.mod_lib.detail_open = false;
                        this.mod_lib.detail_more_open = false;
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .w(px(440.0))
                    .h_full()
                    .mr(px(-slide_offset))
                    .flex_shrink_0()
                    .bg(theme::dark_panel())
                    .text_color(theme::paper())
                    .border_l(px(3.0))
                    .border_color(theme::dark_border())
                    .flex()
                    .flex_col()
                    .child(
                        // 抽屉顶栏（#302d28，顶部留 60px 避让悬浮于最顶层的 6 键窗口控制栏）
                        div()
                            .flex_shrink_0()
                            .px(px(30.0))
                            .pt(px(60.0))
                            .pb(px(22.0))
                            .bg(theme::dark_header())
                            .border_b_1()
                            .border_color(theme::dark_rule())
                            .flex()
                            .flex_col()
                            .items_start()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .w_full()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(
                                        div()
                                            .text_size(px(28.0))
                                            .font_extrabold()
                                            .line_height(px(34.0))
                                            .text_color(theme::paper())
                                            .child(item.name.clone()),
                                    )
                                    .child(rename_btn),
                            )
                            .child(
                                div()
                                    .px(px(8.0))
                                    .py(px(4.0))
                                    .rounded(px(4.0))
                                    .bg(theme::cream())
                                    .flex()
                                    .items_center()
                                    .gap(px(4.0))
                                    .text_size(px(11.0))
                                    .font_semibold()
                                    .text_color(status_color)
                                    .child(svg_icon(status_icon, 14.0, status_color))
                                    .child(status_text),
                            ),
                    )
                    .child(
                        // 抽屉滚区
                        div()
                            .id("drawer-body-scroll")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .px(px(22.0))
                            .pt(px(18.0))
                            .pb(px(24.0))
                            .flex()
                            .flex_col()
                            .when_some(bundle_section, |body, sec| body.child(sec))
                            .child(drawer_section_heading("文件"))
                            .child(file_panel)
                            .child(div().mt(px(24.0)).child(drawer_section_heading("信息")))
                            .child(meta_panel),
                    )
                    .child(
                        // 抽屉底栏操作区
                        div()
                            .flex_shrink_0()
                            .px(px(22.0))
                            .pt(px(12.0))
                            .pb(px(16.0))
                            .border_t_1()
                            .border_color(theme::dark_rule())
                            .flex()
                            .flex_col()
                            .when_some(more_panel, |f, mp| f.child(mp))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(8.0))
                                    .child(div().flex().gap(px(8.0)).child(b_repack).child(b_reins))
                                    .child(div().flex().gap(px(8.0)).child(b_add).child(b_open_src))
                                    .child(
                                        div().flex().gap(px(8.0)).child(b_open_ins).child(b_more),
                                    ),
                            )
                            .child(primary_btn),
                    ),
            ),
    )
}

fn drawer_section_heading(title: &'static str) -> impl IntoElement + use<> {
    div()
        .mb(px(14.0))
        .flex()
        .items_center()
        .gap(px(10.0))
        .child(div().w(px(3.0)).h(px(17.0)).bg(theme::section_accent()))
        .child(
            div()
                .text_size(px(17.0))
                .font_semibold()
                .text_color(rgb(0xf3e9dc))
                .child(title),
        )
}

fn drawer_meta_row(label: &'static str, value: String) -> impl IntoElement + use<> {
    div()
        .flex()
        .items_start()
        .gap(px(10.0))
        .text_size(px(12.0))
        .child(
            div()
                .w(px(64.0))
                .flex_shrink_0()
                .text_color(theme::ink_muted())
                .child(label),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_color(theme::paper())
                .child(value),
        )
}

fn drawer_white_btn<F>(
    id: &'static str,
    icon_path: &'static str,
    label: &'static str,
    disabled: bool,
    on_click: F,
) -> impl IntoElement + use<F>
where
    F: Fn(&gpui_kit::ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
{
    div()
        .id(id)
        .flex_1()
        .min_w_0()
        .h(px(36.0))
        .px(px(8.0))
        .rounded(px(6.0))
        .bg(theme::cream())
        .border_1()
        .border_color(theme::border_control())
        .opacity(if disabled { 0.45 } else { 1.0 })
        .when(!disabled, |b| {
            b.cursor_pointer()
                .hover(|s| s.bg(theme::sand_pill()))
                .on_click(on_click)
        })
        .flex()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .text_size(px(12.0))
        .font_semibold()
        .text_color(theme::ink())
        .child(svg_icon(icon_path, 15.0, theme::ink()))
        .child(label)
}

fn drawer_small_action<F>(
    id: &'static str,
    label: &'static str,
    destructive: bool,
    on_click: F,
) -> impl IntoElement + use<F>
where
    F: Fn(&gpui_kit::ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
{
    let bg = if destructive {
        theme::destructive()
    } else {
        theme::cream()
    };
    let fg = if destructive {
        theme::cream()
    } else {
        theme::ink()
    };
    div()
        .id(id)
        .h(px(30.0))
        .px(px(10.0))
        .rounded(px(6.0))
        .bg(bg)
        .cursor_pointer()
        .hover(move |s| {
            if destructive {
                s.bg(theme::vermilion_hover())
            } else {
                s.bg(theme::sand_pill())
            }
        })
        .flex()
        .items_center()
        .text_size(px(12.0))
        .font_semibold()
        .text_color(fg)
        .on_click(on_click)
        .child(label)
}

#[allow(clippy::too_many_arguments)]
fn append_file_tree_rows(
    out: &mut Vec<gpui_kit::AnyElement>,
    mod_name: &str,
    entries: &[ModFileEntry],
    base_rel: &str,
    depth: usize,
    expanded: &HashSet<String>,
    counter: &mut usize,
    cx: &mut Context<ModStudioApp>,
) {
    for entry in entries {
        let rel = if base_rel.is_empty() {
            entry.name.clone()
        } else {
            format!("{base_rel}/{}", entry.name)
        };
        let key = format!("{mod_name}::{rel}");
        let idx = *counter;
        *counter += 1;

        if entry.directory {
            let is_open = expanded.contains(&key);
            let k_click = key.clone();
            let row = div()
                .id(("ft-dir", idx))
                .pl(px(8.0 + depth as f32 * 14.0))
                .pr(px(8.0))
                .py(px(5.0))
                .rounded(px(4.0))
                .cursor_pointer()
                .hover(|s| s.bg(theme::rgb_with_alpha(0xffffff, 0.05)))
                .flex()
                .items_center()
                .gap(px(6.0))
                .text_size(px(13.0))
                .text_color(theme::paper())
                .on_click(cx.listener(move |this, _, _, cx| {
                    if !this.mod_lib.expanded_dirs.remove(&k_click) {
                        this.mod_lib.expanded_dirs.insert(k_click.clone());
                    }
                    cx.notify();
                }))
                .child(svg_icon(
                    if is_open {
                        "icons/chevron-down.svg"
                    } else {
                        "icons/chevron-right.svg"
                    },
                    13.0,
                    theme::ink_muted(),
                ))
                .child(svg_icon("icons/folder.svg", 14.0, theme::ink_muted()))
                .child(div().flex_1().truncate().child(entry.name.clone()));
            out.push(row.into_any_element());
            if is_open {
                append_file_tree_rows(
                    out,
                    mod_name,
                    &entry.children,
                    &rel,
                    depth + 1,
                    expanded,
                    counter,
                    cx,
                );
            }
        } else {
            let lower = entry.name.to_ascii_lowercase();
            let is_pkg =
                lower.ends_with(".pak") || lower.ends_with(".ucas") || lower.ends_with(".utoc");
            let m_ren = mod_name.to_string();
            let r_ren = rel.clone();
            let f_name = entry.name.clone();
            let row = div()
                .id(("ft-file", idx))
                .pl(px(10.0 + depth as f32 * 14.0))
                .pr(px(8.0))
                .py(px(5.0))
                .rounded(px(4.0))
                .hover(|s| s.bg(theme::rgb_with_alpha(0xffffff, 0.05)))
                .flex()
                .items_center()
                .gap(px(8.0))
                .text_size(px(13.0))
                .text_color(theme::paper())
                .child(svg_icon("icons/file.svg", 14.0, theme::ink_muted()))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(entry.name.clone()),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(theme::ink_muted())
                        .child(format_bytes(entry.size_bytes)),
                )
                .child(
                    div()
                        .id(("ft-ren", idx))
                        .p(px(2.0))
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .hover(|s| s.bg(theme::window_control_hover()))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.modal.open_with_text(
                                ActiveModal::RenameFile {
                                    mod_name: m_ren.clone(),
                                    rel_path: r_ren.clone(),
                                    is_package_file: is_pkg,
                                },
                                f_name.clone(),
                                window,
                                cx,
                            );
                            this.sync_webview_airspace(cx);
                            cx.notify();
                        }))
                        .child(svg_icon("icons/pencil.svg", 12.0, theme::ink_muted())),
                );
            out.push(row.into_any_element());
        }
    }
}

fn count_files(entries: &[ModFileEntry]) -> usize {
    entries
        .iter()
        .map(|e| {
            if e.directory {
                count_files(&e.children)
            } else {
                1
            }
        })
        .sum()
}

fn format_imported_at(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() >= 16 {
        trimmed[..16].replace('T', " ")
    } else if trimmed.is_empty() {
        "未知时间".to_string()
    } else {
        trimmed.to_string()
    }
}

/// 调整配置文件中的分类显示顺序并立即持久化。
pub fn swap_category_order(config: &mut AppConfigData, from_idx: usize, to_idx: usize) {
    let normalized = normalize_categories(&config.categories);
    let mut ordered = ordered_categories(&normalized, &config.category_order);
    if from_idx >= ordered.len() || to_idx >= ordered.len() || from_idx == to_idx {
        return;
    }
    ordered.swap(from_idx, to_idx);
    config.category_order = ordered.clone();
    let _ = set_category_order(&ordered);
}
