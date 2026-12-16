use std::collections::{HashMap, HashSet};
use std::f32::consts::FRAC_PI_2;
use std::time::{Duration, Instant};

use super::{LibraryEvent, LibraryPage, format_imported_at};
use crate::app::{Session, modals::ActiveModal};
use crate::assets::{svg_icon, svg_icon_transformed};
use crate::motion::{
    InteractionHost as _, InteractionSample, ScalarTransition, clamp_opacity, content_in_offset_y,
};
use crate::theme;
use gpui::base::motion::MotionReveal;
use gpui::component::StyledExt as _;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    Context, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Transformation, Window, div, px, radians, rgb,
    size,
};
use modstudio_core::cache::format_bytes;
use modstudio_mods::logic::{category_for_mod, normalize_categories};
use modstudio_mods::{Installation, ModFileEntry};

/// 顶层渲染右侧通顶 440px 暗墨详情抽屉（支持 180ms 滑入／150ms 滑出退场与可中断反向过渡）。
pub(crate) fn render_mod_detail_overlay(
    app: &LibraryPage,
    cx: &mut Context<LibraryPage>,
) -> Option<impl IntoElement + use<>> {
    if !app.detail_presence.is_mounted() {
        return None;
    }
    let normalized = if app.cache.valid {
        app.cache.normalized_categories.clone()
    } else {
        normalize_categories(&Session::config(cx).categories)
    };
    render_mod_detail_drawer(app, &normalized, cx)
}

/// 1:1 复刻原版 `.app-drawer` 440px 暗墨右侧滑出详情抽屉（支持 180ms 滑入／150ms 滑出退场＋内部 360ms 内容过渡＋文件树平滑展开旋转）。
fn render_mod_detail_drawer(
    app: &LibraryPage,
    categories: &[String],
    cx: &mut Context<LibraryPage>,
) -> Option<impl IntoElement + use<>> {
    let now = app.frame_now;
    let reduced = app.reduced_motion;
    let frame = app.detail_presence.sample(now, reduced)?;
    let item = frame.value.clone();
    let interactive = !frame.exiting;
    let busy = cx.global::<Session>().busy_activity.is_some();

    let drawer_progress = clamp_opacity(frame.progress);
    let slide_offset = if reduced {
        0.0
    } else {
        (1.0 - drawer_progress) * 440.0
    };
    let overlay_bg = theme::rgb_with_alpha(0x000000, 0.28 * drawer_progress);

    let content_p = app
        .detail_content_enter
        .sample(now, Duration::ZERO, reduced)
        .0;
    let content_alpha = clamp_opacity(content_p);
    let content_offset_y = if reduced {
        0.0
    } else {
        content_in_offset_y(content_p)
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
        .when(interactive, |b| {
            b.cursor_pointer()
                .hover(|s| s.bg(theme::window_control_hover()))
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.emit(LibraryEvent::Modal(
                        Box::new(ActiveModal::RenameMod {
                            mod_name: name_rename.clone(),
                        }),
                        Some(name_rename.clone()),
                    ));
                }))
        })
        .flex()
        .items_center()
        .justify_center()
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
                                .gap(px(8.0))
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
                                .when(interactive, |b| {
                                    b.cursor_pointer()
                                        .hover(|s| s.bg(theme::window_control_hover()))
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

    // 文件树面板（360ms 入场＋文件夹 240ms MotionReveal 展开收起与箭头 90° 旋转）
    let mut file_panel = div()
        .relative()
        .top(px(content_offset_y))
        .opacity(content_alpha)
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
        let tree_rows = build_file_tree_elements(
            &item.name,
            &item.files,
            "",
            0,
            &app.expanded_dirs,
            &app.dir_reveal,
            now,
            reduced,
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
        .p(px(12.0))
        .rounded(px(8.0))
        .border_1()
        .border_color(theme::dark_panel_border())
        .flex()
        .flex_col()
        .gap(px(10.0))
        .when_some(item.installation, |panel, method| {
            let label = match method {
                Installation::HardLink => "硬链接",
                Installation::Copy => "复制安装",
                Installation::NeedsRepair => "需要修复，请检查源文件后重新安装",
            };
            panel.child(drawer_meta_row("安装方式", label.to_string()))
        })
        .child(drawer_meta_row("文件大小", format_bytes(item.size_bytes)))
        .child(drawer_meta_row("文件数量", format!("{file_count} 个")))
        .child(drawer_meta_row(
            "导入时间",
            format_imported_at(&item.imported_at),
        ))
        .child(drawer_meta_row("角色分类", mod_category.to_string()))
        .child(drawer_meta_row("源目录", item.source_path.clone()));

    // 底部 2 列 6 按钮网格 + 底部 43px 主按钮
    let n_repack = item.name.clone();
    let n_reins = item.name.clone();
    let n_add = item.name.clone();
    let src_open = item.source_path.clone();
    let ins_open = Session::config(cx).mods_directory.clone();
    let installed = item.installed;

    let b_repack = drawer_white_btn(
        "d-act-repack",
        "icons/package.svg",
        "重新打包",
        busy || !interactive,
        app.interaction_sample("d-act-repack"),
        reduced,
        cx.listener(move |_, _, _, cx| cx.emit(LibraryEvent::Repackage(n_repack.clone()))),
        cx,
    );
    let b_reins = drawer_white_btn(
        "d-act-reins",
        "icons/refresh-cw.svg",
        if item.installation == Some(Installation::NeedsRepair) {
            "修复安装"
        } else {
            "重新安装"
        },
        busy || !installed || !interactive,
        app.interaction_sample("d-act-reins"),
        reduced,
        cx.listener(move |_, _, _, cx| cx.emit(LibraryEvent::Reinstall(n_reins.clone()))),
        cx,
    );
    let b_add = drawer_white_btn(
        "d-act-add",
        "icons/folder-input.svg",
        "添加",
        busy || !interactive,
        app.interaction_sample("d-act-add"),
        reduced,
        cx.listener(move |_, _, _, cx| cx.emit(LibraryEvent::AddArchive(n_add.clone()))),
        cx,
    );
    let b_open_src = drawer_white_btn(
        "d-act-open-src",
        "icons/folder-open.svg",
        "打开源目录",
        !interactive,
        app.interaction_sample("d-act-open-src"),
        reduced,
        move |_, _, _| {
            crate::open_path_detached(src_open.clone());
        },
        cx,
    );
    let b_open_ins = drawer_white_btn(
        "d-act-open-ins",
        "icons/folder-open.svg",
        "打开安装目录",
        !installed || !interactive,
        app.interaction_sample("d-act-open-ins"),
        reduced,
        move |_, _, _| {
            crate::open_path_detached(ins_open.clone());
        },
        cx,
    );
    let b_more = drawer_white_btn(
        "d-act-more",
        "icons/ellipsis.svg",
        "更多操作",
        !interactive,
        app.interaction_sample("d-act-more"),
        reduced,
        cx.listener(|this, _, _, cx| {
            this.toggle_detail_more(Instant::now(), this.reduced_motion);
            cx.notify();
        }),
        cx,
    );

    let more_anchor = app.more_anchor.clone();
    let n_primary = item.name.clone();
    let primary_s = app.interaction_sample("d-act-primary");
    let primary_bg = if installed {
        theme::lerp_hsla(
            theme::cream(),
            theme::sand_pill(),
            if interactive {
                primary_s.hover_fast
            } else {
                0.0
            },
        )
    } else {
        theme::lerp_hsla(
            theme::vermilion(),
            theme::vermilion_hover(),
            if interactive {
                primary_s.hover_fast
            } else {
                0.0
            },
        )
    };
    let primary_inset = if interactive {
        primary_s.press_inset(reduced)
    } else {
        0.0
    };
    let primary_scale = if interactive {
        primary_s.press_scale(reduced)
    } else {
        1.0
    };
    let primary_btn = div()
        .id("d-act-primary")
        .relative()
        .mt(px(8.0))
        .w_full()
        .h(px(43.0))
        .when(interactive, |b| {
            b.cursor_pointer()
                .on_hover(LibraryPage::bind_hover(cx, "d-act-primary"))
                .on_mouse_down(
                    MouseButton::Left,
                    LibraryPage::bind_press_down(cx, "d-act-primary"),
                )
                .on_mouse_up(
                    MouseButton::Left,
                    LibraryPage::bind_press_up(cx, "d-act-primary"),
                )
                .on_click(cx.listener(move |_, _, _, cx| {
                    if busy {
                        return;
                    }
                    if installed {
                        cx.emit(LibraryEvent::Uninstall(n_primary.clone()));
                    } else {
                        cx.emit(LibraryEvent::Install(n_primary.clone()));
                    }
                }))
        })
        .child(
            div()
                .absolute()
                .inset(px(primary_inset))
                .rounded(px(6.0))
                .bg(primary_bg)
                .border_1()
                .border_color(if installed {
                    theme::border_control()
                } else {
                    theme::vermilion()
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
                .child(svg_icon_transformed(
                    "icons/package-open.svg",
                    17.0,
                    if installed {
                        theme::ink()
                    } else {
                        theme::cream()
                    },
                    Transformation::scale(size(primary_scale, primary_scale)),
                ))
                .child(if installed { "卸载" } else { "安装" }),
        );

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
                            this.close_detail(Instant::now(), this.reduced_motion);
                            cx.notify();
                        }))
                    }),
            )
            .child(
                div()
                    .id("mod-detail-drawer-panel")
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
                        // 抽屉顶栏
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
                            .on_children_prepainted(move |bounds, _, _| more_anchor.set(bounds[0]))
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

#[allow(clippy::too_many_arguments)]
fn drawer_white_btn<F>(
    id: &'static str,
    icon_path: &'static str,
    label: &'static str,
    disabled: bool,
    sample: InteractionSample,
    reduced_motion: bool,
    on_click: F,
    cx: &mut Context<LibraryPage>,
) -> impl IntoElement + use<F>
where
    F: Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
{
    let bg = theme::lerp_hsla(
        theme::cream(),
        theme::sand_pill(),
        if disabled { 0.0 } else { sample.hover_fast },
    );
    let inset = if disabled {
        0.0
    } else {
        sample.press_inset(reduced_motion)
    };
    let icon_scale = if disabled {
        1.0
    } else {
        sample.press_scale(reduced_motion)
    };

    div()
        .id(id)
        .relative()
        .flex_1()
        .min_w_0()
        .h(px(36.0))
        .opacity(if disabled { 0.45 } else { 1.0 })
        .when(!disabled, |b| {
            b.cursor_pointer()
                .on_hover(LibraryPage::bind_hover(cx, id))
                .on_mouse_down(MouseButton::Left, LibraryPage::bind_press_down(cx, id))
                .on_mouse_up(MouseButton::Left, LibraryPage::bind_press_up(cx, id))
                .on_click(on_click)
        })
        .child(
            div()
                .absolute()
                .inset(px(inset))
                .px(px(8.0))
                .rounded(px(6.0))
                .bg(bg)
                .border_1()
                .border_color(theme::border_control())
                .flex()
                .items_center()
                .justify_center()
                .gap(px(6.0))
                .text_size(px(12.0))
                .font_semibold()
                .text_color(theme::ink())
                .child(svg_icon_transformed(
                    icon_path,
                    15.0,
                    theme::ink(),
                    Transformation::scale(size(icon_scale, icon_scale)),
                ))
                .child(label),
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
    reduced_motion: bool,
    interactive: bool,
    counter: &mut usize,
    cx: &mut Context<LibraryPage>,
) -> Vec<gpui::AnyElement> {
    let mut out = Vec::with_capacity(entries.len());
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
            let reveal_progress = dir_reveal
                .get(&key)
                .map(|anim| anim.value(now, reduced_motion).clamp(0.0, 1.0))
                .unwrap_or(if is_open { 1.0 } else { 0.0 });
            let k_click = key.clone();

            let chevron = svg_icon_transformed(
                "icons/chevron-right.svg",
                13.0,
                theme::ink_muted(),
                Transformation::rotate(radians(FRAC_PI_2 * reveal_progress)),
            );

            let header = div()
                .id(("ft-dir", idx))
                .pl(px(8.0 + depth as f32 * 14.0))
                .pr(px(8.0))
                .py(px(5.0))
                .rounded(px(4.0))
                .when(interactive, |b| {
                    b.cursor_pointer()
                        .hover(|s| s.bg(theme::rgb_with_alpha(0xffffff, 0.05)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.toggle_dir_expanded(
                                k_click.clone(),
                                Instant::now(),
                                this.reduced_motion,
                            );
                            cx.notify();
                        }))
                })
                .flex()
                .items_center()
                .gap(px(6.0))
                .text_size(px(13.0))
                .text_color(theme::paper())
                .child(chevron)
                .child(svg_icon("icons/folder.svg", 14.0, theme::ink_muted()))
                .child(div().flex_1().truncate().child(entry.name.clone()));

            let mut node = div().w_full().flex().flex_col().child(header);
            if reveal_progress > 0.005 {
                let child_el = if entry.children.is_empty() {
                    div()
                        .pl(px(26.0 + (depth + 1) as f32 * 14.0))
                        .py(px(4.0))
                        .text_size(px(11.0))
                        .text_color(theme::ink_muted())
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
                        reduced_motion,
                        interactive && is_open,
                        counter,
                        cx,
                    );
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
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
                        .when(interactive, |b| {
                            b.cursor_pointer()
                                .hover(|s| s.bg(theme::window_control_hover()))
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
                        .child(svg_icon("icons/pencil.svg", 12.0, theme::ink_muted())),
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
