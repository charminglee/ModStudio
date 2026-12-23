use super::{LibraryEvent, LibraryPage, mod_install_path};
use crate::app::updates::{UpdateAction, VersionState, community_id};
use crate::app::{Session, modals::ActiveModal};
use crate::assets::svg_icon;
use crate::graphics::{popup_menu_separator, popup_menu_surface};
use gpui::prelude::FluentBuilder as _;
use gpui::{
    Anchor, Context, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window, anchored, div, point, px,
};
use modstudio_mods::BatchModAction;
use modstudio_mods::repository::RandomSetting;
use modstudio_ui_kit::dropdown::{ContextMenu, MENU_ICON_SIZE};
use modstudio_ui_kit::motion::{InteractionHost as _, InteractionSample, mix_color};
use modstudio_ui_kit::theme::ThemeManager;

/// 渲染原版 `.menu-item`（140ms 平滑悬停淡入浅桃红高亮或危险红高亮）。
#[allow(clippy::too_many_arguments)]
fn render_menu_item<F>(
    id: &'static str,
    icon_path: &'static str,
    label: &'static str,
    destructive: bool,
    interactive: bool,
    sample: InteractionSample,
    on_click: F,
    cx: &mut Context<LibraryPage>,
) -> gpui::Stateful<gpui::Div>
where
    F: Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
{
    let theme = ThemeManager::current(cx);
    let ty = theme.typography;
    let d = theme.dimensions;
    let colors = theme.colors;
    let t = if interactive { sample.hover_fast } else { 0.0 };
    let (bg, fg) = if destructive {
        (colors.danger.opacity(0.15), colors.danger)
    } else {
        (
            colors.highlight,
            mix_color(colors.text, colors.on_highlight, t),
        )
    };
    div()
        .debug_selector(|| id.to_string())
        .id(id)
        .mx(px(4.0))
        .px(d.gap)
        .py(d.small_gap)
        .rounded(d.control_radius)
        .bg(bg.opacity(t))
        .when(interactive, |b| {
            b.cursor_pointer()
                .on_hover(LibraryPage::bind_hover(cx, id))
                .on_click(on_click)
        })
        .flex()
        .items_center()
        .gap(d.gap)
        .text_size(ty.label)
        .text_color(fg)
        .child(svg_icon(icon_path, MENU_ICON_SIZE, fg))
        .child(label)
}

/// 顶层渲染模组行右键上下文菜单（1:1 复刻原版 `ModCardMenu` 与 `.menu-surface` 200ms 弹出／120ms 退场动效）。
pub(crate) fn render_mod_context_menu_overlay(
    app: &LibraryPage,
    cx: &mut Context<LibraryPage>,
) -> Option<impl IntoElement + use<>> {
    let now = app.frame_now;
    let theme = ThemeManager::current(cx);
    let colors = theme.colors;
    let disabled_opacity = theme.elevation.disabled_opacity;
    let frame = app.context_menu.sample(now)?;
    let ctx = frame.value.clone();
    let item = app.mods.iter().find(|m| m.name == ctx.mod_name)?;
    let interactive = !frame.exiting;
    let is_selected = app.selected_batch.contains(&item.name);
    let installed = item.installed;
    let invalid = item.invalid;

    let (random_group, random_enabled) = app.random_group_state(&item.name, cx);

    let n_detail = item.name.clone();
    let n_select = item.name.clone();
    let n_rename = item.name.clone();
    let n_repack = item.name.clone();
    let n_add = item.name.clone();
    let n_rep = item.name.clone();
    let n_exp = item.name.clone();
    let src_open = item.source_path.clone();
    let ins_open = mod_install_path(&Session::config(cx).mods_directory, &item.name);
    let n_inv = item.name.clone();
    let n_copy_name = item.name.clone();
    let p_copy_path = item.source_path.clone();
    let n_del = item.name.clone();

    let mut menu_items = div()
        .flex()
        .flex_col()
        .child(render_menu_item(
            "ctx-detail",
            "icons/info.svg",
            "查看详情",
            false,
            interactive,
            app.interaction_sample("ctx-detail"),
            cx.listener(move |this, _, _, cx| {
                let t = cx.background_executor().now();
                this.close_context_menu(t);
                this.open_detail(n_detail.clone(), t, cx);
                cx.notify();
            }),
            cx,
        ))
        .when_some(item.source_url.clone(), |menu, url| {
            menu.child(render_menu_item(
                "ctx-source",
                "icons/external-link.svg",
                "查看原页面",
                false,
                interactive,
                app.interaction_sample("ctx-source"),
                cx.listener(move |this, _, _, cx| {
                    this.close_context_menu(cx.background_executor().now());
                    crate::open_external_url(&url);
                    cx.notify();
                }),
                cx,
            ))
        })
        .child(render_menu_item(
            "ctx-select",
            "icons/list-checks.svg",
            if is_selected {
                "取消选中"
            } else {
                "选中"
            },
            false,
            interactive,
            app.interaction_sample("ctx-select"),
            cx.listener(move |this, _, _, cx| {
                let t = cx.background_executor().now();
                this.close_context_menu(t);
                if !this.selected_batch.remove(&n_select) {
                    this.selected_batch.insert(n_select.clone());
                }
                this.sync_batch_presence(t);
                cx.notify();
            }),
            cx,
        ))
        .child(render_menu_item(
            "ctx-rename",
            "icons/pencil.svg",
            "重命名",
            false,
            interactive,
            app.interaction_sample("ctx-rename"),
            cx.listener(move |this, _, _, cx| {
                this.close_context_menu(cx.background_executor().now());
                cx.emit(LibraryEvent::Modal(
                    Box::new(ActiveModal::RenameMod {
                        mod_name: n_rename.clone(),
                    }),
                    Some(n_rename.clone()),
                ));
            }),
            cx,
        ))
        .when(Session::config(cx).game.gamebanana_id.is_some(), |mut menu| {
            let linked = community_id(item).is_some();
            let mut actions = Vec::new();
            let name = &item.name;
            if linked {
                actions.push((
                    "ctx-check-updates",
                    "icons/refresh-cw.svg",
                    "检查更新",
                    UpdateAction::Check(name.clone()),
                ));
                let state = app.versions.get(name);
                if state.is_some_and(VersionState::available) {
                    actions.push((
                        "ctx-update",
                        "icons/download.svg",
                        "更新模组",
                        UpdateAction::Update(name.clone()),
                    ));
                }
                actions.push((
                    "ctx-switch",
                    "icons/arrow-right-left.svg",
                    "切换版本",
                    UpdateAction::Switch(name.clone()),
                ));
                actions.push((
                    "ctx-changes",
                    "icons/file-clock.svg",
                    "查看更新日志",
                    UpdateAction::Changes(name.clone()),
                ));
                if matches!(state, Some(VersionState::Ready(_) | VersionState::Ignored)) {
                    let label = if state == Some(&VersionState::Ignored) {
                        "取消忽略"
                    } else {
                        "忽略此版本"
                    };
                    actions.push((
                        "ctx-ignore",
                        "icons/triangle-alert.svg",
                        label,
                        UpdateAction::Ignore(name.clone()),
                    ));
                }
            }
            if linked || item.source_url.is_none() {
                let label = if linked {
                    "管理社区关联"
                } else {
                    "关联社区模组"
                };
                actions.push((
                    "ctx-link",
                    "icons/link.svg",
                    label,
                    UpdateAction::Manage(name.clone()),
                ));
            }
            if !actions.is_empty() {
                menu = menu.child(popup_menu_separator(&colors));
            }
            for (id, icon, label, action) in actions {
                menu = menu.child(render_menu_item(
                    id,
                    icon,
                    label,
                    false,
                    interactive,
                    app.interaction_sample(id),
                    cx.listener(move |this, _, _, cx| {
                        this.close_context_menu(cx.background_executor().now());
                        cx.emit(LibraryEvent::Updates(action.clone()));
                        cx.notify();
                    }),
                    cx,
                ));
            }
            menu
        });

    if !random_enabled {

        let name = item.name.clone();

        menu_items = menu_items.child(popup_menu_separator(&colors)).child(render_menu_item(
            "ctx-install",
            "icons/package-open.svg",
            if installed {

                "卸载"
            } else if invalid {

                "仍要安装"
            } else {

                "安装"
            },
            false,
            interactive,
            app.interaction_sample("ctx-install"),
            cx.listener(move |this, _, _, cx| {

                this.close_context_menu(cx.background_executor().now());

                if installed {

                    cx.emit(LibraryEvent::Uninstall(name.clone()));
                } else {

                    cx.emit(LibraryEvent::Install(name.clone()));
                }
            }),
            cx,
        ));

        if installed {

            let name = item.name.clone();

            menu_items = menu_items.child(render_menu_item(
                "ctx-reinstall",
                "icons/refresh-cw.svg",
                "重新安装",
                false,
                interactive,
                app.interaction_sample("ctx-reinstall"),
                cx.listener(move |this, _, _, cx| {

                    this.close_context_menu(cx.background_executor().now());

                    cx.emit(LibraryEvent::Reinstall(name.clone()));
                }),
                cx,
            ));
        }
    } else if !invalid && let Some(group) = random_group {
        let pinned = app.is_random_next_launch(&group, &item.name);
        let excluded = item.random_excluded;
        let pin_name = item.name.clone();
        let exclude_name = item.name.clone();

        menu_items = menu_items
            .child(popup_menu_separator(&colors))
            .child(render_menu_item(
                "ctx-random-pin",
                if pinned { "icons/pin-off.svg" } else { "icons/pin.svg" },
                if pinned { "取消下次启用" } else { "下次启用" },
                false,
                interactive,
                app.interaction_sample("ctx-random-pin"),
                cx.listener(move |this, _, _, cx| {
                    this.close_context_menu(cx.background_executor().now());
                    cx.emit(LibraryEvent::ToggleRandomOnLaunch(
                        RandomSetting::NextLaunch {
                            group:    group.clone(),
                            mod_name: pin_name.clone(),
                        },
                        !pinned,
                    ));
                }),
                cx,
            ))
            .child(
                render_menu_item(
                    "ctx-random-exclude",
                    "custom/dices-off.svg",
                    if excluded { "恢复启动随机" } else { "禁用启动随机" },
                    false,
                    interactive && !pinned,
                    app.interaction_sample("ctx-random-exclude"),
                    cx.listener(move |this, _, _, cx| {
                        this.close_context_menu(cx.background_executor().now());
                        cx.emit(LibraryEvent::ToggleRandomOnLaunch(
                            RandomSetting::ExcludeMod(exclude_name.clone()),
                            !excluded,
                        ));
                    }),
                    cx,
                )
                .when(pinned, |item| {
                    item.opacity(disabled_opacity)
                        .on_click(|_, _, cx| cx.stop_propagation())
                }),
            );
    }

    menu_items = menu_items
        .child(popup_menu_separator(&colors))
        .child(render_menu_item(
            "ctx-repack",
            "icons/package.svg",
            "重新打包",
            false,
            interactive,
            app.interaction_sample("ctx-repack"),
            cx.listener(move |this, _, _, cx| {
                this.close_context_menu(cx.background_executor().now());
                cx.emit(LibraryEvent::Repackage(n_repack.clone()));
            }),
            cx,
        ))
        .child(render_menu_item(
            "ctx-add",
            "icons/folder-input.svg",
            "添加",
            false,
            interactive,
            app.interaction_sample("ctx-add"),
            cx.listener(move |this, _, _, cx| {
                this.close_context_menu(cx.background_executor().now());
                cx.emit(LibraryEvent::AddArchive(n_add.clone()));
            }),
            cx,
        ))
        .child(render_menu_item(
            "ctx-replace",
            "icons/circle-arrow-up.svg",
            "更新／替换",
            false,
            interactive,
            app.interaction_sample("ctx-replace"),
            cx.listener(move |this, _, _, cx| {
                this.close_context_menu(cx.background_executor().now());
                cx.emit(LibraryEvent::ReplaceArchive(n_rep.clone()));
            }),
            cx,
        ))
        .child(render_menu_item(
            "ctx-export",
            "icons/download.svg",
            "导出",
            false,
            interactive,
            app.interaction_sample("ctx-export"),
            cx.listener(move |this, _, _, cx| {
                this.close_context_menu(cx.background_executor().now());
                cx.emit(LibraryEvent::ExportZip(n_exp.clone()));
            }),
            cx,
        ))
        .child(popup_menu_separator(&colors))
        .child(render_menu_item(
            "ctx-open-src",
            "icons/folder-open.svg",
            "打开源目录",
            false,
            interactive,
            app.interaction_sample("ctx-open-src"),
            cx.listener(move |this, _, _, cx| {
                this.close_context_menu(cx.background_executor().now());
                crate::open_path_detached(src_open.clone());
                cx.notify();
            }),
            cx,
        ));

    if installed {
        menu_items = menu_items.child(render_menu_item(
            "ctx-open-ins",
            "icons/folder-open.svg",
            "打开安装目录",
            false,
            interactive,
            app.interaction_sample("ctx-open-ins"),
            cx.listener(move |this, _, _, cx| {
                this.close_context_menu(cx.background_executor().now());
                crate::open_path_detached(ins_open.clone());
                cx.notify();
            }),
            cx,
        ));
    }

    menu_items = menu_items
        .child(popup_menu_separator(&colors))
        .child(render_menu_item(
            "ctx-invalid",
            "icons/triangle-alert.svg",
            if invalid {
                "取消失效标记"
            } else {
                "标记为失效"
            },
            false,
            interactive,
            app.interaction_sample("ctx-invalid"),
            cx.listener(move |this, _, _, cx| {
                this.close_context_menu(cx.background_executor().now());
                cx.emit(LibraryEvent::ToggleInvalid(n_inv.clone(), !invalid));
            }),
            cx,
        ))
        .child(popup_menu_separator(&colors))
        .child(render_menu_item(
            "ctx-copy-name",
            "icons/copy.svg",
            "复制名称",
            false,
            interactive,
            app.interaction_sample("ctx-copy-name"),
            cx.listener(move |this, _, _, cx| {
                this.close_context_menu(cx.background_executor().now());
                cx.emit(LibraryEvent::CopyToClipboard(
                    n_copy_name.clone(),
                    "已复制模组名称。",
                ));
                cx.notify();
            }),
            cx,
        ))
        .child(render_menu_item(
            "ctx-copy-path",
            "icons/copy.svg",
            "复制路径",
            false,
            interactive,
            app.interaction_sample("ctx-copy-path"),
            cx.listener(move |this, _, _, cx| {
                this.close_context_menu(cx.background_executor().now());
                cx.emit(LibraryEvent::CopyToClipboard(
                    p_copy_path.clone(),
                    "已复制模组路径。",
                ));
                cx.notify();
            }),
            cx,
        ))
        .child(popup_menu_separator(&colors))
        .child(render_menu_item(
            "ctx-delete",
            "icons/trash.svg",
            "删除模组",
            true,
            interactive,
            app.interaction_sample("ctx-delete"),
            cx.listener(move |this, _, _, cx| {
                this.close_context_menu(cx.background_executor().now());
                cx.emit(LibraryEvent::Modal(
                    Box::new(ActiveModal::ConfirmDeleteMod {
                        mod_name: n_del.clone(),
                    }),
                    None,
                ));
            }),
            cx,
        ));

    Some(ContextMenu::new("mod-context-scroll", point(px(ctx.x), px(ctx.y)), 196., menu_items).transition(&frame))
}

pub(crate) fn render_batch_menu_overlay(
    app: &LibraryPage,
    cx: &mut Context<LibraryPage>,
) -> Option<impl IntoElement + use<>> {
    let frame = app.batch_invalid_menu.sample(app.frame_now)?;
    let names = app.batch_bar_presence.value()?;
    let names_mark_inv = names.clone();
    let names_unmark_inv = names.clone();
    let interactive = !frame.exiting && app.batch_bar_presence.is_open();
    let item_mark = render_menu_item(
        "batch-menu-mark-inv",
        "icons/triangle-alert.svg",
        "标记为失效",
        false,
        interactive,
        app.interaction_sample("batch-menu-mark-inv"),
        cx.listener(move |this, _, _, cx| {
            this.close_batch_invalid_menu(cx.background_executor().now());
            cx.emit(LibraryEvent::Batch(
                BatchModAction::MarkInvalid,
                names_mark_inv.to_vec(),
            ));
        }),
        cx,
    );
    let item_unmark = render_menu_item(
        "batch-menu-unmark-inv",
        "icons/check.svg",
        "取消失效标记",
        false,
        interactive,
        app.interaction_sample("batch-menu-unmark-inv"),
        cx.listener(move |this, _, _, cx| {
            this.close_batch_invalid_menu(cx.background_executor().now());
            cx.emit(LibraryEvent::Batch(
                BatchModAction::UnmarkInvalid,
                names_unmark_inv.to_vec(),
            ));
        }),
        cx,
    );
    Some(
        anchored()
            .anchor(Anchor::BottomRight)
            .attach(app.batch_anchor.get(), Anchor::TopRight)
            .offset(point(px(0.), px(-8.)))
            .snap_to_window()
            .child(popup_menu_surface(
                ThemeManager::current(cx),
                150.0,
                frame.progress,
                frame.exiting,
                div().flex().flex_col().child(item_mark).child(item_unmark),
            )),
    )
}

pub(crate) fn render_more_menu_overlay(
    app: &LibraryPage,
    cx: &mut Context<LibraryPage>,
) -> Option<impl IntoElement + use<>> {
    let theme = ThemeManager::current(cx);
    let colors = theme.colors;
    let disabled_opacity = theme.elevation.disabled_opacity;
    let frame = app.detail_more_presence.sample(app.frame_now)?;
    let item = app.detail_presence.value()?;
    let invalid = item.invalid;
    let (random_group, random_enabled) = app.random_group_state(&item.name, cx);
    let random_more = (random_enabled && !invalid)
        .then_some(random_group)
        .flatten()
        .map(|group| {
            let pinned = app.is_random_next_launch(&group, &item.name);
            let excluded = item.random_excluded;
            (group, pinned, excluded, item.name.clone())
        });
    let interactive = !frame.exiting && app.is_detail_open();
    let n_rep = item.name.clone();
    let n_exp = item.name.clone();
    let n_inv = item.name.clone();
    let n_copy_name = item.name.clone();
    let p_copy_path = item.source_path.clone();
    let n_del = item.name.clone();
    let menu_list = div()
        .flex()
        .flex_col()
        .when_some(item.source_url.clone(), |menu, url| {
            menu.child(render_menu_item(
                "d-more-source",
                "icons/external-link.svg",
                "查看原页面",
                false,
                interactive,
                app.interaction_sample("d-more-source"),
                cx.listener(move |this, _, _, cx| {
                    this.close_detail_more(cx.background_executor().now());
                    crate::open_external_url(&url);
                    cx.notify();
                }),
                cx,
            ))
            .child(popup_menu_separator(&colors))
        })
        .when_some(random_more, |menu, (group, pinned, excluded, name)| {
            let exclude_name = name.clone();
            menu.child(render_menu_item(
                "d-more-random-pin",
                if pinned { "icons/pin-off.svg" } else { "icons/pin.svg" },
                if pinned { "取消下次启用" } else { "下次启用" },
                false,
                interactive,
                app.interaction_sample("d-more-random-pin"),
                cx.listener(move |this, _, _, cx| {
                    this.close_detail_more(cx.background_executor().now());
                    cx.emit(LibraryEvent::ToggleRandomOnLaunch(
                        RandomSetting::NextLaunch {
                            group:    group.clone(),
                            mod_name: name.clone(),
                        },
                        !pinned,
                    ));
                }),
                cx,
            ))
            .child(
                render_menu_item(
                    "d-more-random-exclude",
                    "custom/dices-off.svg",
                    if excluded { "恢复启动随机" } else { "禁用启动随机" },
                    false,
                    interactive && !pinned,
                    app.interaction_sample("d-more-random-exclude"),
                    cx.listener(move |this, _, _, cx| {
                        this.close_detail_more(cx.background_executor().now());
                        cx.emit(LibraryEvent::ToggleRandomOnLaunch(
                            RandomSetting::ExcludeMod(exclude_name.clone()),
                            !excluded,
                        ));
                    }),
                    cx,
                )
                .when(pinned, |item| {
                    item.opacity(disabled_opacity)
                        .on_click(|_, _, cx| cx.stop_propagation())
                }),
            )
            .child(popup_menu_separator(&colors))
        })
        .child(render_menu_item(
            "d-more-replace",
            "icons/circle-arrow-up.svg",
            "更新／替换",
            false,
            interactive,
            app.interaction_sample("d-more-replace"),
            cx.listener(move |this, _, _, cx| {
                this.close_detail_more(cx.background_executor().now());
                cx.emit(LibraryEvent::ReplaceArchive(n_rep.clone()));
            }),
            cx,
        ))
        .child(render_menu_item(
            "d-more-export",
            "icons/download.svg",
            "导出",
            false,
            interactive,
            app.interaction_sample("d-more-export"),
            cx.listener(move |this, _, _, cx| {
                this.close_detail_more(cx.background_executor().now());
                cx.emit(LibraryEvent::ExportZip(n_exp.clone()));
            }),
            cx,
        ))
        .child(popup_menu_separator(&colors))
        .child(render_menu_item(
            "d-more-invalid",
            "icons/triangle-alert.svg",
            if invalid {
                "取消失效标记"
            } else {
                "标记为失效"
            },
            false,
            interactive,
            app.interaction_sample("d-more-invalid"),
            cx.listener(move |this, _, _, cx| {
                this.close_detail_more(cx.background_executor().now());
                cx.emit(LibraryEvent::ToggleInvalid(n_inv.clone(), !invalid));
            }),
            cx,
        ))
        .child(popup_menu_separator(&colors))
        .child(render_menu_item(
            "d-more-copy-name",
            "icons/copy.svg",
            "复制名称",
            false,
            interactive,
            app.interaction_sample("d-more-copy-name"),
            cx.listener(move |this, _, _, cx| {
                this.close_detail_more(cx.background_executor().now());
                cx.emit(LibraryEvent::CopyToClipboard(
                    n_copy_name.clone(),
                    "已复制模组名称。",
                ));
                cx.notify();
            }),
            cx,
        ))
        .child(render_menu_item(
            "d-more-copy-path",
            "icons/copy.svg",
            "复制路径",
            false,
            interactive,
            app.interaction_sample("d-more-copy-path"),
            cx.listener(move |this, _, _, cx| {
                this.close_detail_more(cx.background_executor().now());
                cx.emit(LibraryEvent::CopyToClipboard(
                    p_copy_path.clone(),
                    "已复制模组路径。",
                ));
                cx.notify();
            }),
            cx,
        ))
        .child(popup_menu_separator(&colors))
        .child(render_menu_item(
            "d-more-delete",
            "icons/trash.svg",
            "删除模组",
            true,
            interactive,
            app.interaction_sample("d-more-delete"),
            cx.listener(move |this, _, _, cx| {
                this.close_detail_more(cx.background_executor().now());
                cx.emit(LibraryEvent::Modal(
                    Box::new(ActiveModal::ConfirmDeleteMod {
                        mod_name: n_del.clone(),
                    }),
                    None,
                ));
            }),
            cx,
        ));
    Some(
        anchored()
            .anchor(Anchor::BottomRight)
            .attach(app.more_anchor.get(), Anchor::TopRight)
            .offset(point(px(0.), px(-10.)))
            .snap_to_window()
            .child(popup_menu_surface(
                ThemeManager::current(cx),
                188.0,
                frame.progress,
                frame.exiting,
                menu_list,
            )),
    )
}
