use std::collections::HashSet;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Anchor, Context, InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _,
    Render, StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use modstudio_community::youdao::clear_credentials;
use modstudio_core::config::AppConfigPatch;
use modstudio_core::logger::AppLogger;
use modstudio_ui_kit::button::Button;
use modstudio_ui_kit::dropdown::{Dropdown, DropdownMenu};
use modstudio_ui_kit::editor::{CodeEditor, Syntax};
use modstudio_ui_kit::form::{FormField, TextInput, Toggle, ToggleKind};
use modstudio_ui_kit::navigation::{NavigationIcon, NavigationItem};
use modstudio_ui_kit::theme::ThemeManager;

use super::{
    IniTarget, PathField, SettingsEvent, SettingsPage, SettingsSection, set_input_if_changed,
};
use crate::app::Session;
use crate::app::sidebar::{render_sidebar, sidebar_layout};
use crate::integrations::webview::GameBananaAction;
use modstudio_ui_kit::motion::{content_in_offset_y, fade};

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
) -> impl IntoElement+use<> {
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
            "icons/sliders-horizontal.svg",
            SettingsSection::General,
        ),
        (
            "set-nav-preferences",
            "icons/package.svg",
            SettingsSection::Preferences,
        ),
        ("set-nav-workbench", "icons/wrench.svg", SettingsSection::Workbench),
        ("set-nav-community", "icons/users.svg", SettingsSection::Community),
        ("set-nav-translation", "icons/globe.svg", SettingsSection::Translation),
        ("set-nav-advanced", "icons/wrench.svg", SettingsSection::Advanced),
    ];

    let sidebar_items: Vec<NavigationItem> = defs
        .into_iter()
        .map(|(id, icon_path, target)| {
            let on_select = cx.listener(move |_, _, _, cx| cx.emit(SettingsEvent::SelectSection(target)));
            NavigationItem::new(id, target.title())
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
        SettingsSection::Preferences => render_preferences_section(app, cx).into_any_element(),
        SettingsSection::Workbench => render_workbench_section(app, cx).into_any_element(),
        SettingsSection::Community => render_community_section(app, cx).into_any_element(),
        SettingsSection::Translation => render_translation_section(app, cx).into_any_element(),
        SettingsSection::Advanced => render_advanced_section(app, window, cx).into_any_element(),
    };

    sidebar_layout(
        "settings-layout",
        sidebar,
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
        cx,
    )
}

fn browse_button(id: &'static str, field: PathField, cx: &Context<SettingsPage>) -> Button {
    Button::new(id)
        .icon("icons/folder-open.svg")
        .label("浏览")
        .on_click(cx.listener(move |_, _, _, cx| cx.emit(SettingsEvent::Browse(field))))
}

fn render_path_rows(
    app: &SettingsPage,
    offset: usize,
    cx: &Context<SettingsPage>,
) -> Vec<gpui::AnyElement> {
    let d = ThemeManager::current(cx).dimensions;
    let bg_configured = !Session::config(cx).bg_service_exe.trim().is_empty();
    let bg_help = if !bg_configured {
        "当前状态：未配置路径（纯底色降级中）。配置 .exe 路径后，启动管理器时自动启动背景服务；留空则使用暖白纸面底色。"
    } else if cx.global::<Session>().bg_connected {
        "当前状态：已连接 SmartBackground 服务。启动管理器时自动启动此程序；留空则使用暖白纸面底色。"
    } else {
        "当前状态：等待 SmartBackground 上线（纯底色降级中）。启动管理器时自动启动此程序；留空则使用暖白纸面底色。"
    };

    app.section_paths()
        .enumerate()
        .map(|(index, &(field, ref input))| {
            let (id, help) = match field {
                PathField::Game => (
                    "set-browse-game",
                    "当前游戏的安装根目录。修改后不会联动其他路径。",
                ),
                PathField::Launcher => (
                    "set-browse-launcher",
                    "启动游戏时运行的可执行文件（.exe）。",
                ),
                PathField::Mods => ("set-browse-mods", "安装模组时，文件会复制到此目录。"),
                PathField::Paks => ("set-browse-paks", "工作台从此目录读取游戏资源包。"),
                PathField::Backups => ("set-browse-backups", "导入的模组保存在此目录。"),
                PathField::Mapping => (
                    "set-browse-mapping",
                    "选择与游戏版本匹配的 .usmap 文件，留空使用默认映射。",
                ),
                PathField::Exports => (
                    "set-browse-exports",
                    "Spine 导出默认使用此目录。资源导出优先打开上次使用的目录。",
                ),
                PathField::Background => ("set-browse-bg-exe", bg_help),
            };
            stagger_settings_item(
                app,
                offset + index,
                settings_field_row(
                    field.label(),
                    help,
                    div()
                        .flex()
                        .items_center()
                        .gap(d.control_gap)
                        .w_full()
                        .child(TextInput::new(input))
                        .child(browse_button(id, field, cx)),
                ),
            )
            .into_any_element()
        })
        .collect()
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
    let paths = render_path_rows(app, 0, cx);
    let path_count = paths.len();
    let clear_cache_btn = Button::new("set-clear-cache")
        .icon("icons/trash.svg")
        .label("清除缓存")
        .on_click(cx.listener(|_, _, _, cx| cx.emit(SettingsEvent::ClearCache)));

    div()
        .flex()
        .flex_col()
        .gap(d.field_gap)
        .children(paths)
        .child(stagger_settings_item(
            app,
            path_count,
            settings_toggle_row(
                "set-toggle-background-follow-mouse",
                "背景跟随",
                "背景随鼠标移动，移出窗口后停在当前位置。关闭后恢复默认焦点。",
                Session::config(cx).background_follow_mouse,
                cx.listener(|_, &next: &bool, _, cx| {
                    cx.emit(SettingsEvent::Update(Box::new(AppConfigPatch {
                        background_follow_mouse: Some(next),
                        ..Default::default()
                    })));
                }),
            ),
        ))
        .child(stagger_settings_item(
            app,
            path_count + 1,
            settings_toggle_row(
                "set-toggle-verify-mods-on-launch",
                "启动游戏时校验已安装模组",
                "以备份目录为准，自动同步文件不一致的模组，包括本次随机选中的模组。",
                Session::config(cx).verify_mods_on_launch,
                cx.listener(|_, &next: &bool, _, cx| {
                    cx.emit(SettingsEvent::Update(Box::new(AppConfigPatch {
                        verify_mods_on_launch: Some(next),
                        ..Default::default()
                    })));
                }),
            ),
        ))
        .child(stagger_settings_item(
            app,
            path_count + 2,
            settings_toggle_row(
                "set-toggle-minimize-after-launch",
                "成功启动游戏后最小化 Mod Studio",
                "关闭后，启动游戏时保持主窗口打开。",
                Session::config(cx).minimize_after_game_launch,
                cx.listener(|_, &next: &bool, _, cx| {
                    cx.emit(SettingsEvent::Update(Box::new(AppConfigPatch {
                        minimize_after_game_launch: Some(next),
                        ..Default::default()
                    })));
                }),
            ),
        ))
        .child(stagger_settings_item(
            app,
            path_count + 3,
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
        .children(render_path_rows(app, 1, cx))
}

fn render_community_section(app: &SettingsPage, cx: &Context<SettingsPage>) -> impl IntoElement+use<> {
    let theme = ThemeManager::current(cx);
    let d = theme.dimensions;
    let config = Session::config(cx);
    let account = &cx.global::<Session>().gamebanana_account;
    let signed_in = account.member_id.is_some();
    let account_button = match account.pending {
        Some(GameBananaAction::Login | GameBananaAction::Restore) => Button::new("set-gb-login").label("登录中…"),
        Some(GameBananaAction::Logout) => Button::new("set-gb-logout").label("退出中…"),
        _ if signed_in => Button::new("set-gb-logout").icon("icons/log-out.svg").label("退出登录"),
        _ => Button::new("set-gb-login").icon("icons/log-in.svg").label("登录"),
    }
    .disabled(account.pending.is_some())
    .on_click(cx.listener(|_, _, _, cx| cx.emit(SettingsEvent::GameBananaAccount)));
    div()
        .flex()
        .flex_col()
        .gap(d.field_gap)
        .child(stagger_settings_item(
            app,
            0,
            settings_toggle_row(
                "set-toggle-gb-install",
                "社区模组下载完成后自动安装",
                "开启后，从 GameBanana 或 AyakaMods 下载的模组导入完毕将直接安装。",
                config.gamebanana_install_after_download,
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
            1,
            div()
                .debug_selector(|| "set-community-divider".into())
                .w_full()
                .h(d.border)
                .bg(theme.colors.rule),
        ))
        .child(stagger_settings_item(
            app,
            2,
            settings_field_row(
                "GameBanana 账号",
                "登录后可点赞，并标记你发布的模组和评论。",
                div()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(d.block_gap)
                    .when(signed_in, |row| {
                        row.child(
                            div()
                                .debug_selector(|| "set-gb-member".into())
                                .min_w_0()
                                .truncate()
                                .text_size(theme.typography.body)
                                .text_color(theme.colors.text)
                                .child(account.username.clone()),
                        )
                    })
                    .child(account_button),
            ),
        ))
        .child(stagger_settings_item(
            app,
            3,
            settings_toggle_row(
                "set-toggle-gb-new",
                "显示“新”标签",
                "在 GameBanana 中标记尚未浏览的新模组和更新。",
                config.gamebanana_show_new,
                cx.listener(|_, &next: &bool, _, cx| {
                    cx.emit(SettingsEvent::Update(Box::new(AppConfigPatch {
                        gamebanana_show_new: Some(next),
                        ..Default::default()
                    })));
                }),
            ),
        ))
        .child(stagger_settings_item(
            app,
            4,
            settings_toggle_row(
                "set-toggle-mod-updates",
                "自动检查模组更新",
                "启动软件时，检查所有游戏中已关联 GameBanana 的模组。只检查，不自动下载。",
                config.check_mod_updates,
                cx.listener(|_, &next: &bool, _, cx| {
                    cx.emit(SettingsEvent::Update(Box::new(AppConfigPatch {
                        check_mod_updates: Some(next),
                        ..Default::default()
                    })));
                }),
            ),
        ))
}

fn render_preferences_section(
    app: &SettingsPage,
    cx: &mut Context<SettingsPage>,
) -> impl IntoElement + use<> {
    let theme = ThemeManager::current(cx);
    let d = theme.dimensions;
    let config = Session::config(cx);
    let selected_count = config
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
    let group_picker = Dropdown::new(
        Button::new("set-exempt-groups-trigger")
            .label(label.clone())
            .disabled(!groups_available),
        format!("独占安装豁免分组，{label}"),
    )
    .trigger(app.group_picker.is_open())
    .on_click(cx.listener(|this, _, _, cx| {
        this.group_picker
            .open(Default::default(), cx.background_executor().now());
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
                config.auto_use_last_packaging_path,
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
                config.restore_last_category,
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
                "set-toggle-random-on-launch",
                "模组随机切换",
                "点击组名旁的骰子，启动游戏时从该组随机启用一个模组。点击带斜杠的骰子可排除或恢复单个模组。",
                config.random_on_launch_enabled,
                cx.listener(|_, &next: &bool, _, cx| {
                    cx.emit(SettingsEvent::Update(Box::new(AppConfigPatch {
                        random_on_launch_enabled: Some(next),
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
    let frame = app.group_picker.sample(cx.background_executor().now())?;
    let mut menu = DropdownMenu::multiple(
        "set-exempt-groups",
        Session::config(cx).exclusive_install_exempt_groups.clone(),
        cx.listener(|this, groups: &[String], _, cx| this.save_exempt_groups(groups.to_vec(), cx)),
    )
    .min_width(px(128.))
    .clearable();
    for group in app.groups.as_deref().unwrap_or_default() {
        menu = menu.option(
            format!("set-exempt-group::{group}"),
            group.clone(),
            group.clone(),
        );
    }
    Some(menu.overlay(
        app.group_anchor.get(),
        Anchor::TopLeft,
        frame,
        |page| &mut page.group_picker,
        window,
        cx,
    ))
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
    app: &mut SettingsPage,
    window: &Window,
    cx: &mut Context<SettingsPage>,
) -> impl IntoElement + use<> {
    let d = ThemeManager::current(cx).dimensions;
    let fps_enabled = Session::config(cx).fps_counter_enabled;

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
                    this.commit_ini_files(cx);
                    cx.emit(SettingsEvent::Update(Box::new(AppConfigPatch {
                        fps_counter_enabled: Some(next),
                        ..Default::default()
                    })));
                }),
            ),
        ))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(d.section_gap)
                .pb(px(24.0))
                .children(
                    (0..app.ini_editors.len())
                        .filter_map(|index| render_ini_panel(app, index, window, cx)),
                ),
        )
}

fn render_ini_panel(
    app: &mut SettingsPage,
    index: usize,
    window: &Window,
    cx: &mut Context<SettingsPage>,
) -> Option<impl IntoElement + use<>> {
    let theme = ThemeManager::current(cx);
    let ty = theme.typography;
    let d = theme.dimensions;
    let colors = theme.colors;
    let ini = &mut app.ini_editors[index];
    let title = ini.target.title();
    let config_path = ini.target.path(Session::config(cx))?.display().to_string();
    let (panel_id, reload_id) = match ini.target {
        IniTarget::Global => ("set-ini-panel", "set-ini-reload"),
        IniTarget::Game => ("set-game-ini-panel", "set-game-ini-reload"),
    };
    let loaded = ini.original.is_some();
    let editor_height = (f32::from(window.viewport_size().height) * 0.48).clamp(220.0, 460.0);
    let reload_ini = Button::new(reload_id)
        .label(if ini.conflict && ini.dirty(cx) {
            "放弃修改并重新加载"
        } else {
            "重新加载"
        })
        .on_click(cx.listener(move |this, _, window, cx| {
            this.ini_editors[index].reload(window, cx);
            cx.notify();
        }));

    let ini_panel_progress = app.items_enter.item(app.frame_now, index + 1);
    let ini_panel_opacity = fade(ini_panel_progress);
    Some(
        div()
            .id(panel_id)
            .debug_selector(move || panel_id.into())
            .flex_shrink_0()
            // 编辑器底板、行号栏和当前行分别绘制，父层淡入会让背景重复叠加。
            .relative()
            .top(px(content_in_offset_y(ini_panel_progress)))
            .w_full()
            .flex()
            .flex_col()
            .gap(d.block_gap)
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                let key = &event.keystroke;
                if key.key.eq_ignore_ascii_case("s")
                    && (key.modifiers.control || key.modifiers.platform)
                {
                    cx.stop_propagation();
                    this.ini_editors[index].commit(cx);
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
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(ty.caption)
                            .text_color(colors.help)
                            .child(config_path),
                    ),
            )
            .children(
                loaded.then(|| {
                    CodeEditor::new(&mut ini.document, title, cx).height(px(editor_height))
                }),
            )
            .children(ini.error.iter().map(|error| {
                div()
                    .text_size(ty.caption)
                    .text_color(colors.accent)
                    .opacity(ini_panel_opacity)
                    .child(error.clone())
            }))
            .children((ini.conflict || !loaded).then(|| {
                div()
                    .flex()
                    .justify_end()
                    .opacity(ini_panel_opacity)
                    .child(reload_ini)
            })),
    )
}

pub(super) fn ini_highlights(text: &str) -> Vec<(std::ops::Range<usize>, Syntax)> {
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
            Syntax::Comment
        } else if line.starts_with('[')
            && line.ends_with(']')
            && !line[1..line.len() - 1].trim().is_empty()
        {
            Syntax::Keyword
        } else if let Some((key, _)) = line.split_once('=')
            && !key.trim_end().is_empty()
        {
            let separator = start + key.len();
            decorations.push((start..separator, Syntax::Property));
            if separator + 1 < end {
                decorations.push((separator + 1..end, Syntax::String));
            }
            continue;
        } else {
            Syntax::Invalid
        };
        decorations.push((start..end, style));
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
