use std::collections::{HashMap, HashSet};
use std::f32::consts::FRAC_PI_2;
use std::time::Instant;

use super::description::render_mod_description_section;
use super::view::modified_dot;
use super::{LibraryEvent, LibraryPage, format_imported_at, mod_install_path};
use crate::app::updates::community_id;
use crate::app::{Session, modals::ActiveModal};
use crate::assets::{svg_icon, svg_icon_transformed};
use gpui::base::motion::MotionReveal;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Transformation, div, px, radians,
};
use modstudio_core::cache::format_bytes;
use modstudio_mods::logic::{category_for_mod, normalize_categories};
use modstudio_mods::{Installation, ModFileEntry};
use modstudio_ui_kit::button::{Button, ButtonVariant};
use modstudio_ui_kit::motion::{ScalarTransition, content_in_offset_y, fade};
use modstudio_ui_kit::theme::{ResolvedTheme, ThemeManager};

const DRAWER_WIDTH: f32 = 440.0;
const GAMEBANANA_DRAWER_WIDTH: f32 = DRAWER_WIDTH + 100.0;

/// 顶层渲染右侧通顶暗墨详情抽屉（未关联 GameBanana 宽 440px，已关联宽 540px，支持 180ms 滑入／150ms 滑出退场与可中断反向过渡）。
pub(crate) fn render_mod_detail_overlay(
    app: &mut LibraryPage,
    cx: &mut Context<LibraryPage>,
) -> Option<impl IntoElement+use<>> {
    if !app.detail_presence.is_mounted() {
        return None;
    }
    let normalized = if app.cache.valid {
        app.index.normalized.clone()
    } else {
        normalize_categories(&Session::config(cx).categories)
    };
    render_mod_detail_drawer(app, &normalized, cx)
}

/// 1:1 复刻原版 `.app-drawer` 暗墨右侧滑出详情抽屉（关联 GameBanana 时加宽 100px 并展示模组介绍）。
fn render_mod_detail_drawer(
    app: &mut LibraryPage,
    categories: &[String],
    cx: &mut Context<LibraryPage>,
) -> Option<impl IntoElement+use<>> {
    let theme = &ThemeManager::snapshot(cx);
    let ty = theme.typography;
    let d = theme.dimensions;
    let colors = theme.colors;
    let now = app.frame_now;
    let frame = app.detail_presence.sample(now)?;
    let item = frame.value;
    let linked_id = community_id(item);
    let drawer_width = if linked_id.is_some() {
        GAMEBANANA_DRAWER_WIDTH
    } else {
        DRAWER_WIDTH
    };
    let interactive = !frame.exiting;
    let busy = cx.global::<Session>().busy_activity.is_some();

    let drawer_progress = fade(frame.progress);
    let slide_offset = (1.0 - drawer_progress) * drawer_width;
    let overlay_bg = colors.drawer_overlay.opacity(drawer_progress);

    let content_p = app.detail_content_enter.sample(now);
    let content_alpha = fade(content_p);
    let content_offset_y = content_in_offset_y(content_p);

    let (status_icon, status_text, status_color) = if item.invalid {
        ("icons/triangle-alert.svg", "已失效", colors.warning)
    } else if item.installed {
        ("icons/check.svg", "已安装", colors.success)
    } else {
        ("icons/circle.svg", "未安装", colors.text_muted)
    };

    let file_count = count_files(&item.files);
    let mod_category = category_for_mod(item, categories);

    let header_button = |id: &'static str, icon: &'static str| {
        div()
            .debug_selector(|| id.to_string())
            .id(id)
            .flex_none()
            .w(px(28.0))
            .h(px(28.0))
            .rounded(d.control_radius)
            .when(interactive, |b| {
                b.cursor_pointer().hover(|s| s.bg(colors.inverse_control_hover))
            })
            .flex()
            .items_center()
            .justify_center()
            .child(svg_icon(icon, 17.0, colors.inverse_text_muted))
    };
    let name_rename = item.name.clone();
    let rename_btn = header_button("drawer-rename-mod", "icons/pencil.svg").when(interactive, |b| {
        b.on_click(cx.listener(move |_, _, _, cx| {
            cx.emit(LibraryEvent::Modal(
                Box::new(ActiveModal::RenameMod {
                    mod_name: name_rename.clone(),
                }),
                Some(name_rename.clone()),
            ));
        }))
    });
    let source_btn = item.source_url.clone().map(|url| {
        header_button("drawer-mod-source", "icons/external-link.svg")
            .when(interactive, |b| b.on_click(move |_, _, _| crate::open_external_url(&url)))
    });

    // 整合包子模组区
    let bundle_section = item
        .sub_mods
        .as_ref()
        .filter(|s| !s.is_empty())
        .map(|subs| {
            let mut list = div()
                .p(d.small_gap)
                .rounded(d.panel_radius)
                .border(d.border)
                .border_color(colors.inverse_panel_border)
                .flex()
                .flex_col()
                .gap(d.compact_gap * 0.5);
            for (idx, sub) in subs.iter().enumerate() {
                let m_t = item.name.clone();
                let c_t = sub.name.clone();
                let next_en = !sub.enabled;
                let m_r = item.name.clone();
                let c_r = sub.name.clone();
                list = list.child(
                    div()
                        .px(d.gap)
                        .py(d.small_gap)
                        .rounded(d.badge_radius)
                        .hover(|s| s.bg(colors.inverse_subtle_hover))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(d.gap)
                        .child(
                            div()
                                .id(("drawer-sub-toggle", idx))
                                .flex_1()
                                .min_w_0()
                                .when(interactive, |b| {
                                    b.cursor_pointer().on_click(cx.listener(move |_, _, _, cx| {
                                        cx.emit(LibraryEvent::ToggleSubMod(
                                            m_t.clone(),
                                            c_t.clone(),
                                            next_en,
                                        ));
                                    }))
                                })
                                .flex()
                                .items_center()
                                .gap(d.gap)
                                .child(svg_icon(
                                    if sub.enabled {
                                        "icons/check.svg"
                                    } else {
                                        "icons/circle.svg"
                                    },
                                    14.0,
                                    if sub.enabled {
                                        colors.inverse_success
                                    } else {
                                        colors.inverse_text_muted
                                    },
                                ))
                                .when(app.modified.contains_child(&item.name, &sub.name), |row| {
                                    row.child(
                                        modified_dot(
                                            format!("drawer-modified-{}", sub.name),
                                            d.check_size,
                                            colors.inverse_warning,
                                        ),
                                    )
                                })
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(ty.label)
                                        .text_color(colors.canvas)
                                        .child(sub.name.clone()),
                                ),
                        )
                        .child(
                            div()
                                .text_size(ty.hint)
                                .text_color(colors.inverse_text_muted)
                                .child(format_bytes(sub.size_bytes)),
                        )
                        .child(
                            div()
                                .id(("drawer-sub-ren", idx))
                                .p(px(3.0))
                                .rounded(d.badge_radius)
                                .when(interactive, |b| {
                                    b.cursor_pointer()
                                        .hover(|s| s.bg(colors.inverse_control_hover))
                                        .on_click(cx.listener(move |_, _, _, cx| {
                                            cx.emit(LibraryEvent::Modal(
                                                Box::new(ActiveModal::RenameSubMod {
                                                    mod_name: m_r.clone(),
                                                    child_name: c_r.clone(),
                                                }),
                                                Some(c_r.clone()),
                                            ));
                                        }))
                                })
                                .child(svg_icon(
                                    "icons/pencil.svg",
                                    13.0,
                                    colors.inverse_text_muted,
                                )),
                        ),
                );
            }
            div()
                .mb(px(20.0))
                .flex()
                .flex_col()
                .child(drawer_section_heading(theme, "子模组"))
                .child(list)
        });

    // 文件树面板（360ms 入场＋文件夹 240ms MotionReveal 展开收起与箭头 90° 旋转）
    let mut file_panel = div()
        .relative()
        .top(px(content_offset_y))
        .opacity(content_alpha)
        .p(d.small_gap)
        .rounded(d.panel_radius)
        .border(d.border)
        .border_color(colors.inverse_panel_border)
        .flex()
        .flex_col()
        .gap(d.compact_gap * 0.5);
    if item.files.is_empty() {
        file_panel = file_panel.child(
            div()
                .p(d.padding)
                .text_size(ty.label)
                .text_color(colors.inverse_text_muted)
                .child("此模组暂无文件"),
        );
    } else {
        let mut idx_counter = 0usize;
        let tree_rows = build_file_tree_elements(
            &item.name,
            &item.files,
            "",
            0,
            &app.expanded_dirs,
            &app.dir_reveal,
            now,
            interactive,
            &mut idx_counter,
            cx,
        );
        file_panel = file_panel.children(tree_rows);
    }

    // 元数据面板（360ms 入场）
    let meta_panel = div()
        .relative()
        .top(px(content_offset_y))
        .opacity(content_alpha)
        .p(d.block_gap)
        .rounded(d.panel_radius)
        .border(d.border)
        .border_color(colors.inverse_panel_border)
        .flex()
        .flex_col()
        .gap(d.control_gap)
        .when_some(item.installation, |panel, method| {
            let label = match method {
                Installation::HardLink => "硬链接",
                Installation::Copy => "复制安装",
                Installation::NeedsRepair => "需要修复，请检查源文件后重新安装",
            };
            panel.child(drawer_meta_row(theme, "安装方式", label.to_string()))
        })
        .child(drawer_meta_row(
            theme,
            "文件大小",
            format_bytes(item.size_bytes),
        ))
        .child(drawer_meta_row(
            theme,
            "文件数量",
            format!("{file_count} 个"),
        ))
        .child(drawer_meta_row(
            theme,
            "导入时间",
            format_imported_at(&item.imported_at),
        ))
        .child(drawer_meta_row(theme, "角色分类", mod_category.to_string()))
        .child(drawer_meta_row(theme, "源目录", item.source_path.clone()));

    let n_repack = item.name.clone();
    let n_add = item.name.clone();
    let src_open = item.source_path.clone();
    let ins_open = mod_install_path(&Session::config(cx).mods_directory, &item.name);
    let installed = item.installed;

    let (_, random_enabled) = app.random_group_state(&item.name, cx);

    let b_repack = Button::new("d-act-repack")
        .icon("icons/package.svg")
        .label("重新打包")
        .disabled(busy || !interactive)
        .on_click(
            cx.listener(move |_, _, _, cx| cx.emit(LibraryEvent::Repackage(n_repack.clone()))),
        );

    let b_reins = (!random_enabled).then(|| {

        let name = item.name.clone();

        Button::new("d-act-reins")
            .icon("icons/refresh-cw.svg")
            .label(
                if item.installation == Some(Installation::NeedsRepair) {

                    "修复安装"
                } else {

                    "重新安装"
                },
            )
            .disabled(busy || !installed || !interactive)
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(LibraryEvent::Reinstall(name.clone()))))
    });
    let b_add = Button::new("d-act-add")
        .icon("icons/folder-input.svg")
        .label("添加")
        .disabled(busy || !interactive)
        .on_click(cx.listener(move |_, _, _, cx| cx.emit(LibraryEvent::AddArchive(n_add.clone()))));
    let b_open_src = Button::new("d-act-open-src")
        .icon("icons/folder-open.svg")
        .label("打开源目录")
        .disabled(!interactive)
        .on_click(move |_, _, _| {
            crate::open_path_detached(src_open.clone());
        });
    let b_open_ins = Button::new("d-act-open-ins")
        .icon("icons/folder-open.svg")
        .label("打开安装目录")
        .disabled(!installed || !interactive)
        .on_click(move |_, _, _| {
            crate::open_path_detached(ins_open.clone());
        });
    let b_more = Button::new("d-act-more")
        .icon("icons/ellipsis.svg")
        .label("更多操作")
        .disabled(!interactive)
        .on_click(cx.listener(|this, _, _, cx| {
            this.toggle_detail_more(cx.background_executor().now());
            cx.notify();
        }));

    let more_anchor = app.more_anchor.clone();

    let primary_btn = (!random_enabled).then(|| {

        let name = item.name.clone();

        Button::new("d-act-primary")
            .icon("icons/package-open.svg")
            .label(if installed { "卸载" } else { "安装" })
            .variant(
                if installed {

                    ButtonVariant::Secondary
                } else {

                    ButtonVariant::Primary
                },
            )
            .disabled(busy || !interactive)
            .on_click(cx.listener(move |_, _, _, cx| {
                if installed {

                    cx.emit(LibraryEvent::Uninstall(name.clone()));
                } else {

                    cx.emit(LibraryEvent::Install(name.clone()));
                }
            }))
    });
    let cell = |button| div().flex_1().min_w_0().flex().flex_col().child(button);
    let mod_name = item.name.clone();
    let is_modified = app.modified.contains(&mod_name);
    let detail_scroll = app.detail_scroll.clone();
    let description_section = linked_id.map(|id| {
        render_mod_description_section(app, id, interactive, content_offset_y, content_alpha, cx)
    });

    Some(
        div()
            .id("mod-detail-drawer-overlay")
            .absolute()
            .inset_0()
            .overflow_hidden()
            .flex()
            .child(
                // 左侧点击关闭抽屉的模态遮罩（随抽屉进退场同步淡入淡出，阻断底层全部鼠标交互）
                div()
                    .id("drawer-backdrop")
                    .flex_1()
                    .h_full()
                    .bg(overlay_bg)
                    .when(interactive, |b| {
                        b.on_click(cx.listener(|this, _, _, cx| {
                            this.close_detail(cx.background_executor().now(), cx);
                            cx.notify();
                        }))
                    }),
            )
            .child(
                div()
                    .debug_selector(|| "mod-detail-drawer-panel".to_string())
                    .id("mod-detail-drawer-panel")
                    .w(px(drawer_width))
                    .h_full()
                    .mr(px(-slide_offset))
                    .flex_shrink_0()
                    .bg(colors.inverse_panel)
                    .text_color(colors.canvas)
                    .border_l(d.border * 3.)
                    .border_color(colors.inverse_border)
                    .flex()
                    .flex_col()
                    .child(
                        // 抽屉顶栏
                        div()
                            .flex_shrink_0()
                            .px(px(30.0))
                            .py(px(22.0))
                            .bg(colors.inverse_header)
                            .border_b(d.border)
                            .border_color(colors.inverse_rule)
                            .flex()
                            .flex_col()
                            .items_start()
                            .gap(d.block_gap)
                            .child(
                                div()
                                    .w_full()
                                    .flex()
                                    .items_center()
                                    .gap(d.gap)
                                    .when(is_modified, |header| {
                                        header.child(
                                            modified_dot("drawer-modified".into(), d.check_size, colors.inverse_warning),
                                        )
                                    })
                                    .child(
                                        div()
                                            .min_w_0()
                                            .text_size(ty.heading)
                                            .font_weight(ty.extrabold)
                                            .line_height(ty.heading_line)
                                            .text_color(colors.canvas)
                                            .child(mod_name),
                                    )
                                    .child(rename_btn)
                                    .children(source_btn),
                            )
                            .child(
                                div()
                                    .px(d.gap)
                                    .py(d.compact_gap)
                                    .rounded(d.badge_radius)
                                    .bg(colors.surface)
                                    .flex()
                                    .items_center()
                                    .gap(d.compact_gap)
                                    .text_size(ty.hint)
                                    .font_weight(ty.semibold)
                                    .text_color(status_color)
                                    .child(svg_icon(status_icon, 14.0, status_color))
                                    .child(status_text),
                            ),
                    )
                    .child(
                        // 抽屉滚区
                        div()
                            .id("drawer-body-scroll")
                            .track_scroll(&detail_scroll)
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .px(px(22.0))
                            .pt(px(18.0))
                            .pb(px(24.0))
                            .flex()
                            .flex_col()
                            .when_some(bundle_section, |body, sec| body.child(sec))
                            .child(drawer_section_heading(theme, "文件"))
                            .child(file_panel)
                            .child(
                                div()
                                    .mt(px(24.0))
                                    .child(drawer_section_heading(theme, "信息")),
                            )
                            .child(meta_panel)
                            .when_some(description_section, |body, sec| body.child(sec)),
                    )
                    .child(
                        // 抽屉底栏操作区
                        div()
                            .flex_shrink_0()
                            .px(px(22.0))
                            .pt(px(12.0))
                            .pb(px(16.0))
                            .border_t(d.border)
                            .border_color(colors.inverse_rule)
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(d.gap)
                                    .child(
                                        div()
                                            .flex()
                                            .gap(d.gap)
                                            .child(cell(b_repack))
                                            .children(b_reins.map(cell)),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .gap(d.gap)
                                            .child(cell(b_add))
                                            .child(cell(b_open_src)),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .gap(d.gap)
                                            .on_children_prepainted(move |bounds, _, _| {
                                                more_anchor.set(bounds[1])
                                            })
                                            .child(cell(b_open_ins))
                                            .child(cell(b_more)),
                                    ),
                            )
                            .gap(d.gap)
                            .children(primary_btn),
                    ),
            ),
    )
}

fn drawer_section_heading(theme: &ResolvedTheme, title: &'static str) -> impl IntoElement + use<> {
    let colors = &theme.colors;
    let ty = theme.typography;
    let d = theme.dimensions;
    div()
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
                .child(title),
        )
}

fn drawer_meta_row(
    theme: &ResolvedTheme,
    label: &'static str,
    value: String,
) -> impl IntoElement + use<> {
    let colors = &theme.colors;
    let ty = theme.typography;
    let d = theme.dimensions;
    div()
        .flex()
        .items_start()
        .gap(d.control_gap)
        .text_size(ty.caption)
        .child(
            div()
                .w(px(64.0))
                .flex_shrink_0()
                .text_color(colors.inverse_text_muted)
                .child(label),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_color(colors.canvas)
                .child(value),
        )
}

#[allow(clippy::too_many_arguments)]
fn build_file_tree_elements(
    mod_name: &str,
    entries: &[ModFileEntry],
    base_rel: &str,
    depth: usize,
    expanded: &HashSet<String>,
    dir_reveal: &HashMap<String, ScalarTransition>,
    now: Instant,
    interactive: bool,
    counter: &mut usize,
    cx: &mut Context<LibraryPage>,
) -> Vec<gpui::AnyElement> {
    let theme = ThemeManager::current(cx);
    let ty = theme.typography;
    let d = theme.dimensions;
    let colors = theme.colors;
    let mut out = Vec::with_capacity(entries.len());
    for entry in entries {
        let rel = if base_rel.is_empty() {
            entry.name.clone()
        } else {
            format!(r"{base_rel}\{}", entry.name)
        };
        let key = format!("{mod_name}::{rel}");
        let idx = *counter;
        *counter += 1;

        if entry.directory {
            let is_open = expanded.contains(&key);
            let reveal_progress = dir_reveal
                .get(&key)
                .map(|anim| anim.value(now).clamp(0.0, 1.0))
                .unwrap_or(if is_open { 1.0 } else { 0.0 });
            let k_click = key.clone();

            let chevron = svg_icon_transformed(
                "icons/chevron-right.svg",
                13.0,
                colors.inverse_text_muted,
                Transformation::rotate(radians(FRAC_PI_2 * reveal_progress)),
            );

            let header = div()
                .id(("ft-dir", idx))
                .pl(px(8.0 + depth as f32 * 14.0))
                .pr(px(8.0))
                .py(px(5.0))
                .rounded(d.badge_radius)
                .when(interactive, |b| {
                    b.cursor_pointer()
                        .hover(|s| s.bg(colors.inverse_subtle_hover))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.toggle_dir_expanded(k_click.clone(), cx);
                            cx.notify();
                        }))
                })
                .flex()
                .items_center()
                .gap(d.small_gap)
                .text_size(ty.label)
                .text_color(colors.canvas)
                .child(chevron)
                .child(svg_icon(
                    "icons/folder.svg",
                    14.0,
                    colors.inverse_text_muted,
                ))
                .child(div().flex_1().truncate().child(entry.name.clone()));

            let mut node = div().w_full().flex().flex_col().child(header);
            if reveal_progress > 0.005 {
                let child_el = if entry.children.is_empty() {
                    div()
                        .pl(px(26.0 + (depth + 1) as f32 * 14.0))
                        .py(d.compact_gap)
                        .text_size(ty.hint)
                        .text_color(colors.inverse_text_muted)
                        .child("空文件夹")
                        .into_any_element()
                } else {
                    let sub_rows = build_file_tree_elements(
                        mod_name,
                        &entry.children,
                        &rel,
                        depth + 1,
                        expanded,
                        dir_reveal,
                        now,
                        interactive && is_open,
                        counter,
                        cx,
                    );
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .gap(d.compact_gap * 0.5)
                        .children(sub_rows)
                        .into_any_element()
                };
                node = node.child(MotionReveal::new(
                    ("ft-reveal", idx),
                    reveal_progress,
                    child_el,
                ));
            }
            out.push(node.into_any_element());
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
                .rounded(d.badge_radius)
                .hover(|s| s.bg(colors.inverse_subtle_hover))
                .flex()
                .items_center()
                .gap(d.gap)
                .text_size(ty.label)
                .text_color(colors.canvas)
                .child(svg_icon("icons/file.svg", 14.0, colors.inverse_text_muted))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(entry.name.clone()),
                )
                .child(
                    div()
                        .text_size(ty.hint)
                        .text_color(colors.inverse_text_muted)
                        .child(format_bytes(entry.size_bytes)),
                )
                .child(
                    div()
                        .id(("ft-ren", idx))
                        .p(px(2.0))
                        .rounded(d.badge_radius)
                        .when(interactive, |b| {
                            b.cursor_pointer()
                                .hover(|s| s.bg(colors.inverse_control_hover))
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    cx.emit(LibraryEvent::Modal(
                                        Box::new(ActiveModal::RenameFile {
                                            mod_name: m_ren.clone(),
                                            rel_path: r_ren.clone(),
                                            is_package_file: is_pkg,
                                        }),
                                        Some(f_name.clone()),
                                    ));
                                }))
                        })
                        .child(svg_icon(
                            "icons/pencil.svg",
                            12.0,
                            colors.inverse_text_muted,
                        )),
                );
            out.push(row.into_any_element());
        }
    }
    out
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
