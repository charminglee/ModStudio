use super::{AssetBrowserState, AssetJob, WorkbenchPage, entry_key, render_preview_pane};
use crate::app::Session;
use crate::assets::svg_icon;
use crate::features::workbench::WorkbenchEvent;
use crate::motion::{clamp_opacity, content_in_offset_y};
use gpui::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, div, px,
};
use gpui_kit::component::StyledExt as _;
use modstudio_core::cache::format_bytes;
use modstudio_core::config::{LayoutChange, SplitLayout};
use modstudio_ui_kit::button::{Button, ButtonSize, ButtonVariant};
use modstudio_ui_kit::form::{TextInput, Toggle, ToggleKind};
use modstudio_ui_kit::split::SplitPane;
use modstudio_ui_kit::theme::ThemeManager;
use modstudio_workbench::assets::AssetMode;
use std::time::Duration;

pub(crate) fn render_assets_toolbar(
    app: &WorkbenchPage,
    cx: &mut Context<WorkbenchPage>,
) -> impl IntoElement + use<> {
    let st = &app.assets;
    let next_mode = match st.mode {
        AssetMode::Effective => AssetMode::All,
        AssetMode::All => AssetMode::New,
        AssetMode::New => AssetMode::Modified,
        AssetMode::Modified => AssetMode::Effective,
    };
    let mut row = div()
        .flex()
        .items_center()
        .justify_end()
        .w_full()
        .min_w_0()
        .gap(px(8.0))
        .child(
            div()
                .flex_1()
                .max_w(px(290.0))
                .min_w_0()
                .child(TextInput::new(&st.search_input).leading_icon("icons/search.svg")),
        )
        .child(
            Button::new("wb-mode-cycle")
                .label(st.mode.label())
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.assets.mode = next_mode;
                    this.refresh_query(cx);
                    cx.notify();
                })),
        )
        .child(
            Button::new("wb-idx-rebuild")
                .label("加载")
                .loading(st.job == Some(AssetJob::Rebuild))
                .disabled(st.job.is_some())
                .on_click(cx.listener(|this, _, _, cx| this.rebuild_index(cx))),
        )
        .child(
            Button::new("wb-idx-snap")
                .label("保存快照")
                .loading(st.job == Some(AssetJob::Snapshot))
                .disabled(st.job.is_some() || st.effective_count == 0)
                .on_click(cx.listener(|this, _, _, cx| this.save_snapshot(cx))),
        )
        .child(
            Button::new("wb-only-ht")
                .icon_only(
                    "icons/funnel.svg",
                    if st.only_ht_content {
                        "显示全部目录"
                    } else {
                        "只显示 HT 内容"
                    },
                )
                .variant(if st.only_ht_content {
                    ButtonVariant::Secondary
                } else {
                    ButtonVariant::Primary
                })
                .on_click(cx.listener(|this, _, _, cx| {
                    this.assets.only_ht_content = !this.assets.only_ht_content;
                    this.refresh_query(cx);
                    cx.notify();
                })),
        );
    if !st.selected.is_empty() {
        row = row.child(
            Button::new("wb-idx-export")
                .label(format!("导出（{}）", st.selected.len()))
                .variant(ButtonVariant::Primary)
                .loading(st.job == Some(AssetJob::Export))
                .disabled(st.job.is_some())
                .on_click(cx.listener(|this, _, window, cx| this.export_selected(window, cx))),
        );
    }
    row
}

fn render_asset_row(
    st: &AssetBrowserState,
    row: usize,
    cx: &mut Context<WorkbenchPage>,
) -> impl IntoElement + use<> {
    let colors = ThemeManager::current(cx).colors;
    let dir = &st.directory_view;
    let base = div()
        .debug_selector(move || format!("wb-tree-row-{row}"))
        .w_full()
        .h(px(32.))
        .px_2()
        .flex()
        .items_center()
        .gap_2()
        .rounded(px(5.))
        .cursor_pointer()
        .text_xs()
        .text_color(colors.text)
        .hover(move |s| s.bg(colors.highlight));
    if let Some(folder) = dir.folders.get(row) {
        let target = folder.clone();
        let name = folder.rsplit('/').next().unwrap_or(folder).to_string();
        return base
            .id(("wb-folder", row))
            .font_semibold()
            .child(svg_icon("icons/folder.svg", 16.0, colors.text_muted))
            .child(div().flex_1().truncate().child(name))
            .on_click(cx.listener(move |page, _, _, cx| {
                page.assets.current_dir = target.clone();
                page.refresh_query(cx);
            }));
    }

    let entry = &dir.rows[row - dir.folders.len()];
    let key = entry_key(entry);
    let name = entry
        .path
        .rsplit('/')
        .next()
        .unwrap_or(&entry.path)
        .to_string();
    let toggle = entry.clone();
    let preview = entry.clone();
    let checked = st.selected.contains_key(&key);
    let metadata = match &entry.asset_class {
        Some(class) if !class.is_empty() => format!("{class} · {}", format_bytes(entry.size)),
        _ => format_bytes(entry.size),
    };
    base.id(gpui::SharedString::from(format!("wb-row-{key}")))
        .bg(if st.active_entry.as_ref() == Some(entry) {
            colors.highlight
        } else {
            gpui::transparent_black()
        })
        .on_click(cx.listener(move |page, _, _, cx| {
            page.preview_entry(preview.clone(), page.assets.preview_mode, cx);
        }))
        .child(
            Toggle::new(
                gpui::SharedString::from(format!("wb-chk-{key}")),
                ToggleKind::Checkbox,
                name.clone(),
            )
            .checked(checked)
            .on_change(cx.listener(move |page, &checked, _, cx| {
                if checked {
                    page.assets.selected.insert(key.clone(), toggle.clone());
                } else {
                    page.assets.selected.remove(&key);
                }
                cx.notify();
            })),
        )
        .child(div().flex_1().min_w_0().truncate().child(name))
        .child(
            div()
                .max_w(gpui::relative(0.45))
                .truncate()
                .text_color(colors.text_muted)
                .child(metadata),
        )
}

pub(crate) fn render_assets_view(
    app: &WorkbenchPage,
    cx: &mut Context<WorkbenchPage>,
) -> impl IntoElement + use<> {
    let colors = ThemeManager::current(cx).colors;
    let st = &app.assets;
    let cur_dir = st.current_dir.clone();
    let up_btn = (!cur_dir.is_empty()).then(|| {
        let parent = cur_dir
            .rsplit_once('/')
            .map(|(p, _)| p.to_string())
            .unwrap_or_default();
        Button::new("wb-dir-up")
            .size(ButtonSize::Small)
            .label("↑ 返回上级")
            .on_click(cx.listener(move |this, _, _, cx| {
                this.assets.current_dir = parent.clone();
                this.refresh_query(cx);
            }))
    });

    let list_p = st
        .list_enter
        .sample(app.frame_now, Duration::ZERO, app.reduced_motion)
        .0;
    let list_dy = if app.reduced_motion {
        0.0
    } else {
        content_in_offset_y(list_p)
    };
    let count = st.directory_view.folders.len() + st.directory_view.rows.len();
    let mut tree_list = div()
        .relative()
        .top(px(list_dy))
        .opacity(clamp_opacity(list_p))
        .flex_1()
        .min_h_0()
        .p(px(8.0));

    if count == 0 {
        let message = if st.query_dirty {
            "正在检索资源……"
        } else if st.total_count == 0 {
            "点击「加载」读取游戏资源。"
        } else {
            "当前目录没有匹配的资源。"
        };
        tree_list = tree_list.child(
            div()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(10.0))
                .p(px(16.0))
                .child(svg_icon("icons/folder.svg", 24.0, colors.text_muted))
                .child(
                    div()
                        .text_size(px(13.0))
                        .text_color(colors.text_muted)
                        .child(message),
                ),
        );
    } else {
        tree_list = tree_list.child(
            gpui::uniform_list(
                "wb-asset-tree-scroll",
                count,
                cx.processor(|page, range: std::ops::Range<usize>, _, cx| {
                    range
                        .map(|row| render_asset_row(&page.assets, row, cx))
                        .collect()
                }),
            )
            .track_scroll(&st.tree_scroll)
            .size_full(),
        );
    }

    let mut left_col = div()
        .debug_selector(|| "asset-tree-pane".into())
        .w_full()
        .h_full()
        .flex_shrink_0()
        .rounded(px(8.0))
        .overflow_hidden()
        .bg(colors.surface)
        .border_1()
        .border_color(colors.rule)
        .flex()
        .flex_col();

    if st.total_count > 0 {
        let mut left_header =
            div()
                .px_3()
                .py_2()
                .border_b_1()
                .border_color(colors.rule)
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .text_xs()
                .child(div().truncate().text_color(colors.text_muted).child(
                    if cur_dir.is_empty() {
                        format!("根目录（匹配 {} 项）", st.directory_view.total_matches)
                    } else {
                        format!("{cur_dir}（匹配 {} 项）", st.directory_view.total_matches)
                    },
                ));
        if let Some(btn) = up_btn {
            left_header = left_header.child(btn);
        }
        left_col = left_col.child(left_header);
    }
    if matches!(st.mode, AssetMode::New | AssetMode::Modified) {
        let current = st.snapshots.get(st.selected_snapshot_idx);
        let label = current
            .map(|snapshot| format!("对比快照：{}", snapshot.trim_end_matches(".snapshot.json")))
            .unwrap_or_else(|| "请先保存快照".to_string());
        let switch = Button::new("wb-next-snapshot")
            .label("切换")
            .size(ButtonSize::Small)
            .disabled(st.snapshots.len() < 2)
            .on_click(cx.listener(|page, _, _, cx| {
                let st = &mut page.assets;
                if st.snapshots.len() > 1 {
                    st.selected_snapshot_idx = (st.selected_snapshot_idx + 1) % st.snapshots.len();
                    page.refresh_query(cx);
                }
            }));
        left_col = left_col.child(
            div()
                .flex()
                .items_center()
                .px_3()
                .py_1()
                .gap_2()
                .text_xs()
                .border_b_1()
                .border_color(colors.rule)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(colors.text_muted)
                        .child(label),
                )
                .child(switch),
        );
    }
    left_col = left_col.child(tree_list);

    let right_col = render_preview_pane(app, cx);

    let mut root = div().flex().flex_col().size_full().gap(px(12.0));

    if let Some(notice) = st
        .query_error
        .as_ref()
        .or(st.status_notice.as_ref())
        .cloned()
    {
        root = root.child(
            div()
                .px(px(14.0))
                .py(px(8.0))
                .rounded(px(6.0))
                .bg(colors.highlight)
                .border_1()
                .border_color(colors.rule)
                .text_xs()
                .text_color(colors.text)
                .child(notice),
        );
    }

    let split = SplitPane::horizontal("workbench-assets", left_col, right_col)
        .first_size(px(f32::from(
            Session::config(cx).split_layout.assets_tree_width,
        )))
        .minimums(px(f32::from(SplitLayout::TREE_MIN)), px(300.0))
        .on_resize(cx.listener(|_, &width, _, cx| {
            cx.emit(WorkbenchEvent::Layout(LayoutChange::AssetsTree(
                f32::from(width).round() as u16,
            )));
        }));
    root.child(div().flex_1().min_h_0().child(split))
}
