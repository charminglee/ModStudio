use std::collections::HashSet;

use gpui::component::input::{Editor, GutterStyle, TextDecoration};
use gpui::prelude::FluentBuilder as _;
use gpui::{
    Anchor, Context, FontStyle, FontWeight, HighlightStyle, InteractiveElement as _, IntoElement,
    KeyDownEvent, ParentElement as _, Render, Role, SharedString, StatefulInteractiveElement as _,
    Styled as _, UnderlineStyle, Window, anchored, div, point, px, relative,
};
use modstudio_community::youdao::clear_credentials;
use modstudio_core::config::{AppConfigPatch, SplitLayout};
use modstudio_core::logger::AppLogger;
use modstudio_ui_kit::button::Button;
use modstudio_ui_kit::form::{FormField, TextInput, Toggle, ToggleKind};
use modstudio_ui_kit::motion::mix_color;
use modstudio_ui_kit::navigation::{NavigationIcon, NavigationItem};
use modstudio_ui_kit::theme::ThemeManager;

use super::{PathField, SettingsEvent, SettingsPage, SettingsSection, set_input_if_changed};
use crate::app::Session;
use crate::app::sidebar::render_sidebar;
use crate::assets::svg_icon;
use crate::graphics::{popup_menu_separator, popup_menu_surface};
use modstudio_ui_kit::motion::{InteractionMotionBank, content_in_offset_y, fade};

impl Render for SettingsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = cx.background_executor().now();
        self.frame_now = now;
        let active = self.visible && self.advance_motion(now);
        let body = render_settings_view(self, window, cx);
        if self.visible && (active || self.has_pending_motion(now)) {
            window.request_animation_frame();
        }
        body
    }
}

fn render_settings_view(
    app: &mut SettingsPage,
    window: &mut Window,
    cx: &mut Context<SettingsPage>,
) -> impl IntoElement + use<> {
    let theme = ThemeManager::current(cx);
    let ty = theme.typography;
    let d = theme.dimensions;
    let colors = theme.colors;
    let active_section = app.section;
    let now = app.frame_now;
    let sidebar_enter = app.sidebar_enter.sample(now);
    let heading_p = app.heading_enter.sample(now);
    let heading_alpha = fade(heading_p);
    let heading_offset_y = content_in_offset_y(heading_p);

    let defs = [
        (
            "set-nav-general",
            "通用",
            "icons/sliders-horizontal.svg",
            SettingsSection::General,
        ),
        (
            "set-nav-workbench",
            "工作台",
            "icons/wrench.svg",
            SettingsSection::Workbench,
        ),
        (
            "set-nav-preferences",
            "操作偏好",
            "icons/settings.svg",
            SettingsSection::Preferences,
        ),
        (
            "set-nav-translation",
            "有道翻译",
            "icons/globe.svg",
            SettingsSection::Translation,
        ),
        (
            "set-nav-advanced",
            "高级",
            "icons/wrench.svg",
            SettingsSection::Advanced,
        ),
    ];

    let sidebar_items: Vec<NavigationItem> = defs
        .into_iter()
        .map(|(id, label, icon_path, target)| {
            let on_select = cx.listener(move |this, _, window, cx| {
                if this.section != target {
                    this.commit_section(window, cx);
                    this.cache_query = None;
                    this.section = target;
                    this.trigger_entry_motion(cx);
                }
                this.refresh_section(window, cx);
                cx.notify();
            });
            NavigationItem::new(id, label)
                .icon(NavigationIcon::Svg(icon_path))
                .selected(active_section == target)
                .on_select(on_select)
        })
        .collect();

    let sidebar = render_sidebar(
        "settings-sidebar-scroll",
        sidebar_items,
        Vec::new(),
        None,
        sidebar_enter,
        now,
        &mut app.sidebar_motion,
        cx,
    );

    let body = match active_section {
        SettingsSection::General => render_general_section(app, cx).into_any_element(),
        SettingsSection::Workbench => render_workbench_section(app, cx).into_any_element(),
        SettingsSection::Preferences => render_preferences_section(app, cx).into_any_element(),
        SettingsSection::Translation => render_translation_section(app, cx).into_any_element(),
        SettingsSection::Advanced => render_advanced_section(app, window, cx).into_any_element(),
    };

    div().flex().size_full().min_h_0().child(sidebar).child(
        div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .bg(colors.page)
            .child(
                div()
                    .relative()
                    .top(px(heading_offset_y))
                    .opacity(heading_alpha)
                    .flex_shrink_0()
                    .px(px(28.0))
                    .pt(px(25.0))
                    .pb(px(20.0))
                    .border_b(d.border)
                    .border_color(colors.rule)
                    .child(
                        div()
                            .text_size(ty.heading)
                            .font_weight(ty.black)
                            .text_color(colors.text)
                            .child(active_section.title()),
                    ),
            )
            .child(
                div()
                    .id("settings-content-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(28.0))
                    .py(px(32.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(
                        div()
                            .w_full()
                            .max_w(px(950.0))
                            .flex()
                            .flex_col()
                            .gap(d.field_gap)
                            .child(body),
                    ),
            ),
    )
}

fn browse_button(id: &'static str, field: PathField, cx: &Context<SettingsPage>) -> Button {
    Button::new(id)
        .icon("icons/folder-open.svg")
        .label("浏览")
        .on_click(cx.listener(move |_, _, _, cx| cx.emit(SettingsEvent::Browse(field))))
}

fn render_general_section(
    app: &SettingsPage,
    cx: &mut Context<SettingsPage>,
) -> impl IntoElement + use<> {
    let theme = ThemeManager::current(cx);
    let ty = theme.typography;
    let d = theme.dimensions;
    let colors = theme.colors;
    let total_cache = app.cache_sizes.format_total();
    let bg_configured = !Session::config(cx).bg_service_exe.trim().is_empty();
    let bg_help = if !bg_configured {
        "当前状态：未配置路径（纯底色降级中）。配置 .exe 路径后，启动管理器时自动启动背景服务；留空则使用暖白纸面底色。"
    } else if cx.global::<Session>().bg_connected {
        "当前状态：已连接 SmartBackground 服务。启动管理器时自动启动此程序；留空则使用暖白纸面底色。"
    } else {
        "当前状态：等待 SmartBackground 上线（纯底色降级中）。启动管理器时自动启动此程序；留空则使用暖白纸面底色。"
    };

    let browse_game = browse_button("set-browse-game", PathField::Game, cx);
    let browse_backups = browse_button("set-browse-backups", PathField::Backups, cx);
    let browse_bg_exe = browse_button("set-browse-bg-exe", PathField::Background, cx);
    let clear_cache_btn = Button::new("set-clear-cache")
        .icon("icons/trash.svg")
        .label("清除缓存")
        .on_click(cx.listener(|_, _, _, cx| cx.emit(SettingsEvent::ClearCache)));

    div()
        .flex()
        .flex_col()
        .gap(d.field_gap)
        .child(stagger_settings_item(
            app,
            0,
            settings_field_row(
                "游戏安装目录",
                "选择包含 Client 目录的游戏根目录。",
                div()
                    .flex()
                    .items_center()
                    .gap(d.control_gap)
                    .w_full()
                    .child(TextInput::new(&app.game_dir_input))
                    .child(browse_game),
            ),
        ))
        .child(stagger_settings_item(
            app,
            1,
            settings_field_row(
                "模组备份目录",
                "导入的模组保存在此，安装时复制到游戏目录。",
                div()
                    .flex()
                    .items_center()
                    .gap(d.control_gap)
                    .w_full()
                    .child(TextInput::new(&app.backups_dir_input))
                    .child(browse_backups),
            ),
        ))
        .child(stagger_settings_item(
            app,
            2,
            settings_field_row(
                "SmartBackground 背景服务程序",
                bg_help,
                div()
                    .flex()
                    .items_center()
                    .gap(d.control_gap)
                    .w_full()
                    .child(TextInput::new(&app.bg_service_exe_input))
                    .child(browse_bg_exe),
            ),
        ))
        .child(stagger_settings_item(
            app,
            3,
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(d.dialog_padding)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(d.small_gap)
                        .child(
                            div()
                                .text_size(ty.emphasis)
                                .font_weight(ty.bold)
                                .text_color(colors.text)
                                .child("应用缓存"),
                        )
                        .child(
                            div()
                                .text_size(ty.hint)
                                .text_color(colors.help)
                                .child(format!("当前缓存大小：{total_cache}")),
                        ),
                )
                .child(clear_cache_btn),
        ))
}

fn render_workbench_section(
    app: &SettingsPage,
    cx: &mut Context<SettingsPage>,
) -> impl IntoElement + use<> {
    let theme = ThemeManager::current(cx);
    let d = theme.dimensions;
    let browse_mapping = browse_button("set-browse-mapping", PathField::Mapping, cx);
    div()
        .flex()
        .flex_col()
        .gap(d.field_gap)
        .child(stagger_settings_item(
            app,
            0,
            settings_field_row(
                "AES 密钥",
                "用于读取游戏的加密容器。",
                TextInput::new(&app.aes_key_input),
            ),
        ))
        .child(stagger_settings_item(
            app,
            1,
            settings_field_row(
                "属性映射文件",
                "用于解析游戏资源的属性，请选择与游戏版本匹配的 .usmap 文件。",
                div()
                    .flex()
                    .items_center()
                    .gap(d.control_gap)
                    .w_full()
                    .child(TextInput::new(&app.mapping_input))
                    .child(browse_mapping),
            ),
        ))
        .child(stagger_settings_item(
            app,
            2,
            FormField::new(
                "工作台分栏",
                Button::new("reset-workbench-layout")
                    .label("恢复默认布局")
                    .disabled(Session::config(cx).split_layout == SplitLayout::default())
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(SettingsEvent::ResetLayout))),
            )
            .help("还原原生资源目录和 Spine 骨骼列表的默认宽度。"),
        ))
}

fn render_preferences_section(
    app: &SettingsPage,
    cx: &mut Context<SettingsPage>,
) -> impl IntoElement + use<> {
    let theme = ThemeManager::current(cx);
    let d = theme.dimensions;
    let auto_pack = Session::config(cx).auto_use_last_packaging_path;
    let restore_cat = Session::config(cx).restore_last_category;
    let auto_install_gb = Session::config(cx).gamebanana_install_after_download;
    let selected_count = Session::config(cx)
        .exclusive_install_exempt_groups
        .iter()
        .filter(|group| {
            app.groups
                .as_ref()
                .is_none_or(|groups| groups.contains(group))
        })
        .collect::<HashSet<_>>()
        .len();
    let groups_available = app.groups.is_some();
    let anchor = app.group_anchor.clone();
    let label = format!("已选 {selected_count} 个分组");
    let group_picker = Button::new("set-exempt-groups-trigger")
        .disclosure(
            format!("独占安装豁免分组，{label}"),
            app.group_picker.is_open(),
        )
        .label(label)
        .icon("icons/chevron-down.svg")
        .disabled(!groups_available)
        .on_click(cx.listener(|this, _, _, cx| {
            this.group_picker.open(
                InteractionMotionBank::default(),
                cx.background_executor().now(),
            );
            cx.notify();
        }));
    div()
        .flex()
        .flex_col()
        .gap(d.field_gap)
        .child(stagger_settings_item(
            app,
            0,
            settings_toggle_row(
                "set-toggle-pack",
                "重新打包时使用上次的源文件夹",
                "关闭后，每次重新打包都会选择源文件夹。",
                auto_pack,
                cx.listener(|_, &next: &bool, _, cx| {
                    cx.emit(SettingsEvent::Update(Box::new(AppConfigPatch {
                        auto_use_last_packaging_path: Some(next),
                        ..Default::default()
                    })));
                }),
            ),
        ))
        .child(stagger_settings_item(
            app,
            1,
            settings_toggle_row(
                "set-toggle-restore",
                "启动时恢复上次打开的分类",
                "关闭后，启动时显示全部模组。",
                restore_cat,
                cx.listener(|_, &next: &bool, _, cx| {
                    cx.emit(SettingsEvent::Update(Box::new(AppConfigPatch {
                        restore_last_category: Some(next),
                        ..Default::default()
                    })));
                }),
            ),
        ))
        .child(stagger_settings_item(
            app,
            2,
            settings_toggle_row(
                "set-toggle-gb-install",
                "社区模组下载完成后自动安装",
                "开启后，从 GameBanana 或 AyakaMods 下载的模组导入完毕将直接安装。",
                auto_install_gb,
                cx.listener(|_, &next: &bool, _, cx| {
                    cx.emit(SettingsEvent::Update(Box::new(AppConfigPatch {
                        gamebanana_install_after_download: Some(next),
                        ..Default::default()
                    })));
                }),
            ),
        ))
        .child(stagger_settings_item(
            app,
            3,
            settings_field_row(
                "独占安装豁免分组",
                if groups_available {
                    "选中的分组允许同时安装多个模组。"
                } else {
                    "无法读取模组分组。"
                },
                div()
                    .flex()
                    .justify_end()
                    .child(group_picker)
                    .on_children_prepainted(move |bounds, _, _| anchor.set(bounds[0])),
            ),
        ))
}

pub(crate) fn render_group_picker(
    app: &SettingsPage,
    window: &Window,
    cx: &mut Context<SettingsPage>,
) -> Option<impl IntoElement + use<>> {
    let theme = &ThemeManager::snapshot(cx);
    let ty = theme.typography;
    let d = theme.dimensions;
    let colors = theme.colors;
    let now = cx.background_executor().now();
    let frame = app.group_picker.sample(now)?;
    let anchor = app.group_anchor.get();
    let gap = px(4.0);
    let margin = px(8.0);
    let space = anchor
        .top()
        .max(window.viewport_size().height - anchor.bottom());
    let groups = app.groups.as_deref().unwrap_or_default();
    let menu_item = |id: String, checked: Option<bool>, cx: &mut Context<SettingsPage>| {
        let t = frame.value.sample(&id, now).hover_fast;
        let fg = mix_color(colors.text, colors.on_highlight, t);
        div()
            .id(SharedString::from(id.clone()))
            .debug_selector(|| id.clone())
            .role(Role::MenuItem)
            .relative()
            .flex_shrink_0()
            .mx(px(4.0))
            .px(d.gap)
            .py(d.small_gap)
            .rounded(d.control_radius)
            .text_size(ty.body)
            .line_height(ty.line_height)
            .text_color(fg)
            .bg(colors.highlight.opacity(t))
            .when(!frame.exiting, |el| {
                el.tab_index(0)
                    .on_hover(cx.listener(move |this, &hovered: &bool, _, cx| {
                        if let Some(items) = this.group_picker.active_mut() {
                            let motion = &ThemeManager::current(cx).motion;
                            items.set_hover(
                                &id,
                                hovered,
                                motion.hover,
                                motion.slide,
                                cx.background_executor().now(),
                            );
                            cx.notify();
                        }
                    }))
            })
            .when_some(checked, |el, checked| {
                el.role(Role::MenuItemCheckBox)
                    .aria_toggled(checked.into())
                    .pl(px(32.0))
                    .when(checked, |el| {
                        el.child(
                            div()
                                .absolute()
                                .left(px(7.0))
                                .top_0()
                                .bottom_0()
                                .flex()
                                .items_center()
                                .child(svg_icon("icons/check.svg", 16.0, fg)),
                        )
                    })
            })
    };
    let clear = menu_item("set-exempt-groups-clear".into(), None, cx)
        .child("清除")
        .on_click(cx.listener(|this, _, _, cx| {
            cx.stop_propagation();
            this.group_picker.close(cx.background_executor().now());
            this.save_exempt_groups(Vec::new(), cx);
            cx.notify();
        }));
    let options = div()
        .id("set-exempt-groups-options")
        .debug_selector(|| "set-exempt-groups-options".into())
        .role(Role::Menu)
        // 扣除菜单外壳的双侧描边及上下各 4px 的内边距。
        .max_w(px(320.0 - 2.0))
        .max_h((space - margin - gap - px(10.0)).max(px(0.0)))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .on_click(|_, _, cx| cx.stop_propagation())
        .child(clear)
        .child(div().flex_shrink_0().child(popup_menu_separator(&colors)))
        .children(groups.iter().map(|group| {
            let group = group.to_owned();
            let checked = Session::config(cx)
                .exclusive_install_exempt_groups
                .contains(&group);
            menu_item(format!("set-exempt-group::{group}"), Some(checked), cx)
                .child(group.clone())
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    let mut groups = Session::config(cx).exclusive_install_exempt_groups.clone();
                    if checked {
                        groups.retain(|saved| saved != &group);
                    } else {
                        groups.push(group.clone());
                    }
                    this.save_exempt_groups(groups, cx);
                }))
        }));
    Some(
        anchored()
            .anchor(Anchor::TopLeft)
            .attach(anchor, Anchor::BottomLeft)
            .offset(point(px(0.), gap))
            .snap_to_window_with_margin(margin)
            .child(popup_menu_surface(
                theme,
                128.0,
                frame.progress,
                frame.exiting,
                options,
            )),
    )
}

fn render_translation_section(
    app: &SettingsPage,
    cx: &mut Context<SettingsPage>,
) -> impl IntoElement + use<> {
    let theme = ThemeManager::current(cx);
    let ty = theme.typography;
    let d = theme.dimensions;
    let colors = theme.colors;
    let clear_btn = Button::new("set-youdao-clear")
        .icon("icons/trash.svg")
        .label("清除凭据")
        .on_click(cx.listener(|this, _, window, cx| {
            match clear_credentials() {
                Ok(status) => {
                    this.youdao_status = status;
                    set_input_if_changed(&this.youdao_id_input, "", window, cx);
                    set_input_if_changed(&this.youdao_secret_input, "", window, cx);
                }
                Err(error) => {
                    AppLogger::global().error(format!("清除有道凭据失败：{error:#}"));
                }
            }
            cx.notify();
        }));

    div()
        .flex()
        .flex_col()
        .gap(d.field_gap)
        .children((!app.youdao_status.configured).then(|| {
            stagger_settings_item(
                app,
                0,
                div()
                    .text_size(ty.caption)
                    .text_color(colors.help)
                    .child(
                        "尚未配置凭据。请填写有道智云大模型翻译应用 ID 与应用密钥（使用独立 DPAPI 文件加密保存）。",
                    ),
            )
        }))
        .child(stagger_settings_item(
            app,
            1,
            settings_field_row(
                "应用 ID",
                "有道智云控制台创建的大模型翻译应用 ID。",
                TextInput::new(&app.youdao_id_input),
            ),
        ))
        .child(stagger_settings_item(
            app,
            2,
            settings_field_row(
                "应用密钥",
                "更新应用 ID 时可留空。密钥由 DPAPI 加密，仅当前 Windows 用户可读。",
                TextInput::new(&app.youdao_secret_input),
            ),
        ))
        .child(stagger_settings_item(
            app,
            3,
            div().flex().justify_end().gap(d.control_gap).child(clear_btn),
        ))
}

fn render_advanced_section(
    app: &SettingsPage,
    window: &Window,
    cx: &mut Context<SettingsPage>,
) -> impl IntoElement + use<> {
    let theme = ThemeManager::current(cx);
    let ty = theme.typography;
    let d = theme.dimensions;
    let colors = theme.colors;
    let fps_enabled = Session::config(cx).fps_counter_enabled;
    let config_path = Session::config(cx).config_path.display().to_string();

    let loaded = app.ini_original.is_some();
    let dirty = app.ini_dirty(cx);
    let conflict = app.ini_conflict;
    let editor_height = (f32::from(window.viewport_size().height) * 0.48).clamp(220.0, 460.0);
    let reload_ini = Button::new("set-ini-reload")
        .label(if conflict && dirty {
            "放弃修改并重新加载"
        } else {
            "重新加载"
        })
        .on_click(cx.listener(|this, _, window, cx| {
            this.reload_ini_text(window, cx);
            cx.notify();
        }));

    let ini_panel_progress = app.items_enter.item(app.frame_now, 1);
    let ini_panel_opacity = fade(ini_panel_progress);

    div()
        .flex()
        .flex_col()
        .gap(d.field_gap)
        .child(stagger_settings_item(
            app,
            0,
            settings_toggle_row(
                "set-toggle-fps",
                "显示帧率",
                "仅用于性能诊断，开启后在窗口左上角显示实时帧率角标。",
                fps_enabled,
                cx.listener(|this, &next: &bool, _, cx| {
                    this.commit_ini_file(cx);
                    cx.emit(SettingsEvent::Update(Box::new(AppConfigPatch {
                        fps_counter_enabled: Some(next),
                        ..Default::default()
                    })));
                }),
            ),
        ))
        .child(
            div()
                .id("set-ini-panel")
                // 编辑器底板、行号栏和当前行分别绘制，父层淡入会让背景重复叠加。
                .relative()
                .top(px(content_in_offset_y(ini_panel_progress)))
                .w_full()
                .flex()
                .flex_col()
                .gap(d.block_gap)
                .pb(px(24.0))
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                    let key = &event.keystroke;
                    if key.key.eq_ignore_ascii_case("s")
                        && (key.modifiers.control || key.modifiers.platform)
                    {
                        cx.stop_propagation();
                        this.commit_ini_file(cx);
                    }
                }))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(d.compact_gap)
                        .opacity(ini_panel_opacity)
                        .child(
                            div()
                                .text_size(ty.emphasis)
                                .font_weight(ty.bold)
                                .text_color(colors.text)
                                .child("配置文件"),
                        )
                        .child(
                            div()
                                .text_size(ty.caption)
                                .text_color(colors.help)
                                .child(config_path),
                        ),
                )
                .children(loaded.then(|| {
                    div()
                        .rounded(d.panel_radius)
                        .overflow_hidden()
                        .bg(colors.surface)
                        .border(d.border)
                        .border_color(colors.rule)
                        // 留出行号边距，避免矩形裁剪超出圆角。
                        .p(d.compact_gap)
                        .child(
                            Editor::new(&app.ini_editor)
                                .h(px(editor_height))
                                .w_full()
                                .appearance(false)
                                .text_size(ty.label)
                                .line_height(relative(1.65))
                                .gutter_style(
                                    GutterStyle::default()
                                        .with_line_number_color(colors.syntax_comment),
                                )
                                .aria_label("NteModManager.ini 配置文件"),
                        )
                }))
                .children(app.ini_error.iter().map(|error| {
                    div()
                        .text_size(ty.caption)
                        .text_color(colors.accent)
                        .opacity(ini_panel_opacity)
                        .child(error.clone())
                }))
                .children((conflict || !loaded).then(|| {
                    div()
                        .flex()
                        .justify_end()
                        .opacity(ini_panel_opacity)
                        .child(reload_ini)
                })),
        )
}

pub(super) fn ini_decorations(
    text: &str,
    colors: modstudio_ui_kit::tokens::Colors,
) -> Vec<TextDecoration> {
    let mut offset = 0;
    let mut decorations = Vec::new();
    for raw in text.split_inclusive('\n') {
        let line = raw.trim();
        let start = offset + raw.len() - raw.trim_start().len();
        offset += raw.len();
        if line.is_empty() {
            continue;
        }
        let end = start + line.len();
        let style = if line.starts_with([';', '#']) {
            HighlightStyle {
                color: Some(colors.syntax_comment),
                font_style: Some(FontStyle::Italic),
                ..Default::default()
            }
        } else if line.starts_with('[')
            && line.ends_with(']')
            && !line[1..line.len() - 1].trim().is_empty()
        {
            HighlightStyle {
                color: Some(colors.syntax_keyword),
                font_weight: Some(FontWeight::BOLD),
                ..Default::default()
            }
        } else if let Some((key, _)) = line.split_once('=')
            && !key.trim_end().is_empty()
        {
            let separator = start + key.len();
            decorations.push(TextDecoration::new(
                start..separator,
                HighlightStyle {
                    color: Some(colors.syntax_property),
                    ..Default::default()
                },
            ));
            if separator + 1 < end {
                decorations.push(TextDecoration::new(
                    separator + 1..end,
                    HighlightStyle {
                        color: Some(colors.syntax_string),
                        ..Default::default()
                    },
                ));
            }
            continue;
        } else {
            HighlightStyle {
                color: Some(colors.accent),
                underline: Some(UnderlineStyle {
                    thickness: px(1.0),
                    wavy: true,
                    color: Some(colors.accent),
                }),
                ..Default::default()
            }
        };
        decorations.push(TextDecoration::new(start..end, style));
    }
    decorations
}

/// 原版 `.settings-field` 两列对齐表单行。
fn settings_field_row(
    label: &'static str,
    help: &'static str,
    control: impl IntoElement,
) -> impl IntoElement {
    FormField::new(label, control)
        .help(help)
        .label_width(px(320.0))
}

/// 原版 `.settings-content > *` 300ms 错峰入场包装器（延迟 `0 / 24 / 48 / 72ms`）。
fn stagger_settings_item(
    app: &SettingsPage,
    index: usize,
    child: impl IntoElement,
) -> impl IntoElement {
    let p = app.items_enter.item(app.frame_now, index);
    let offset_y = content_in_offset_y(p);
    div()
        .relative()
        .top(px(offset_y))
        .opacity(fade(p))
        .w_full()
        .child(child)
}

fn settings_toggle_row(
    id: &'static str,
    title: &'static str,
    help: &'static str,
    checked: bool,
    on_change: impl Fn(&bool, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    let toggle = Toggle::new(id, ToggleKind::Switch, title)
        .checked(checked)
        .on_change(on_change);
    FormField::new(title, toggle).help(help)
}
