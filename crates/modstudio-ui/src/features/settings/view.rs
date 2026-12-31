use std::collections::HashSet;
use std::time::Instant;

use modstudio_community::youdao::clear_credentials;
use modstudio_core::config::{AppConfigPatch, DefaultPage, MemoryRelease};
use modstudio_core::logger::AppLogger;
use nyui::components::{
    Button,
    CodeEditor,
    FormField,
    NavigationItem,
    Select,
    SelectMenu,
    SyntaxKind,
    TextInput,
    Toggle,
    ToggleKind,
};
use nyui::gpui::prelude::FluentBuilder as _;
use nyui::gpui::{
    self,
    Context,
    InteractiveElement as _,
    IntoElement,
    KeyDownEvent,
    ParentElement as _,
    Render,
    StatefulInteractiveElement as _,
    Styled as _,
    Window,
    div,
    px,
};

use super::{IniTarget, PathField, SettingsEvent, SettingsPage, SettingsSection, set_input_if_changed};
use crate::app::Session;
use crate::app::sidebar::{render_sidebar, sidebar_layout};
use crate::integrations::webview::GameBananaAction;
use crate::motion::{content_in_offset_y, fade};

impl Render for SettingsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = cx.background_executor().now();
        let active = self.visible && self.advance_motion(now);
        let body = render_settings_view(self, now, window, cx);
        if self.visible && active {
            window.request_animation_frame();
        }
        body
    }
}

fn render_settings_view(
    app: &mut SettingsPage,
    now: Instant,
    window: &mut Window,
    cx: &mut Context<SettingsPage>,
) -> impl IntoElement+use<> {
    let theme = &crate::themes::current(cx);
    let ty = theme.typography;
    let d = theme.dimensions;
    let colors = theme.colors;
    let active_section = app.section;
    let sidebar_enter = app.sidebar_enter.sample(now);
    let section_enter = app.section_enter.sample(now);

    let defs = [
        (
            "set-nav-general",
            "icons/sliders-horizontal.svg",
            SettingsSection::General,
        ),
        ("set-nav-preferences", "icons/package.svg", SettingsSection::Preferences),
        ("set-nav-community", "icons/users.svg", SettingsSection::Community),
        (
            "set-nav-advanced",
            "icons/square-terminal.svg",
            SettingsSection::Advanced,
        ),
    ];

    let sidebar_items: Vec<NavigationItem> = defs
        .into_iter()
        .map(|(id, icon_path, target)| {
            let on_select = cx.listener(move |_, _, _, cx| cx.emit(SettingsEvent::SelectSection(target)));
            NavigationItem::new(id, target.title())
                .icon(icon_path)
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
        cx,
    );

    let body = match active_section {
        SettingsSection::General => render_general_section(app, cx).into_any_element(),
        SettingsSection::Preferences => render_preferences_section(app, cx).into_any_element(),
        SettingsSection::Community => render_community_section(app, cx).into_any_element(),
        SettingsSection::Advanced => render_advanced_section(app, window, cx).into_any_element(),
    };

    let content = div()
        .id("settings-content-scroll")
        .size_full()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .items_center()
        .px(px(28.0))
        .pt(px(25.0))
        .pb(px(32.0))
        .relative()
        .top(px(content_in_offset_y(section_enter)))
        .opacity(fade(section_enter))
        .child(
            div()
                .w_full()
                .max_w(px(950.0))
                .flex_shrink_0()
                .flex()
                .flex_col()
                .gap(d.section_gap)
                .child(
                    div()
                        .debug_selector(|| "settings-heading".into())
                        .text_size(ty.heading)
                        .font_weight(ty.black)
                        .text_color(colors.text)
                        .child(active_section.title()),
                )
                .child(body),
        );

    sidebar_layout(
        "settings-layout",
        sidebar,
        div()
            .debug_selector(|| "settings-background".into())
            .size_full()
            .bg(colors.page)
            .child(content),
        cx,
    )
}

fn settings_card(cx: &Context<SettingsPage>) -> gpui::Div {
    let theme = &crate::themes::current(cx);
    let d = theme.dimensions;
    let border_width = d.border * 2.;
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(d.section_gap)
        .bg(theme.colors.row)
        .border(border_width)
        .border_color(theme.colors.card_border)
        .rounded(d.panel_radius)
        .p(d.padding - border_width)
}

fn settings_group(title: &'static str, content: impl IntoElement, cx: &Context<SettingsPage>) -> gpui::Div {
    let theme = &crate::themes::current(cx);
    div()
        .flex()
        .flex_col()
        .gap(theme.dimensions.gap)
        .child(
            div()
                .debug_selector(move || title.into())
                .text_size(theme.typography.emphasis)
                .font_weight(theme.typography.bold)
                .text_color(theme.colors.text)
                .child(title),
        )
        .child(content)
}

fn browse_button(id: &'static str, field: PathField, cx: &Context<SettingsPage>) -> Button {
    Button::new(id)
        .icon("icons/folder-open.svg")
        .label("浏览")
        .on_click(cx.listener(move |_, _, _, cx| cx.emit(SettingsEvent::Browse(field))))
}

fn render_path_rows(app: &SettingsPage, cx: &Context<SettingsPage>) -> Vec<gpui::AnyElement> {
    let d = crate::themes::current(cx).dimensions;
    let bg_configured = !Session::config(cx).bg_service_exe.trim().is_empty();
    let bg_help = if !bg_configured {
        "当前状态：未配置路径（纯底色降级中）。配置 .exe 路径后，启动管理器时自动启动背景服务；留空则使用暖白纸面底色。"
    } else if cx.global::<Session>().bg_exited_for_fullscreen {
        "当前状态：其他应用程序正在全屏显示，SmartBackground 已退出。"
    } else if cx.global::<Session>().bg_connected {
        "当前状态：已连接 SmartBackground 服务。启动管理器时自动启动此程序；留空则使用暖白纸面底色。"
    } else {
        "当前状态：等待 SmartBackground 上线（纯底色降级中）。启动管理器时自动启动此程序；留空则使用暖白纸面底色。"
    };

    app.section_paths()
        .map(|&(field, ref input)| {
            let (id, help) = match field {
                PathField::Game => ("set-browse-game", "当前游戏的安装根目录。修改后不会联动其他路径。"),
                PathField::Launcher => ("set-browse-launcher", "启动游戏时运行的可执行文件（.exe）。"),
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
            )
            .into_any_element()
        })
        .collect()
}

fn render_general_section(app: &SettingsPage, cx: &mut Context<SettingsPage>) -> impl IntoElement+use<> {
    let theme = &crate::themes::current(cx);
    let ty = theme.typography;
    let d = theme.dimensions;
    let colors = theme.colors;
    let total_cache = app.cache_sizes.format_total();
    let clear_cache_btn = Button::new("set-clear-cache")
        .icon("icons/trash.svg")
        .label("清除缓存")
        .on_click(cx.listener(|_, _, _, cx| cx.emit(SettingsEvent::ClearCache)));

    let config = Session::config(cx);
    let paths = settings_card(cx)
        .children(render_path_rows(app, cx))
        .child(settings_toggle_row(
            "set-toggle-bg-exit-on-fullscreen",
            "全屏时退出 SmartBackground",
            "其他应用程序全屏时退出 SmartBackground 并释放资源。",
            config.bg_exit_on_fullscreen,
            cx.listener(|_, &next: &bool, _, cx| {
                cx.emit(SettingsEvent::Update(Box::new(AppConfigPatch {
                    bg_exit_on_fullscreen: Some(next),
                    ..Default::default()
                })));
            }),
        ));
    let behavior = settings_card(cx)
        .child(settings_toggle_row(
            "set-toggle-background-follow-mouse",
            "背景跟随",
            "背景随鼠标移动，移出窗口后停在当前位置。关闭后恢复默认焦点。",
            config.background_follow_mouse,
            cx.listener(|_, &next: &bool, _, cx| {
                cx.emit(SettingsEvent::Update(Box::new(AppConfigPatch {
                    background_follow_mouse: Some(next),
                    ..Default::default()
                })));
            }),
        ))
        .child(settings_toggle_row(
            "set-toggle-minimize-after-launch",
            "成功启动游戏后最小化 Mod Studio",
            "关闭后，启动游戏时保持主窗口打开。",
            config.minimize_after_game_launch,
            cx.listener(|_, &next: &bool, _, cx| {
                cx.emit(SettingsEvent::Update(Box::new(AppConfigPatch {
                    minimize_after_game_launch: Some(next),
                    ..Default::default()
                })));
            }),
        ))
        .child(settings_choice_row(
            "set-default-page",
            "默认页面",
            "启动时打开此页面。当前游戏不支持时打开模组库。",
            config.default_page,
            [
                (DefaultPage::Mods, "模组库"),
                (DefaultPage::Workbench, "工作台"),
                (DefaultPage::GameBanana, "GameBanana"),
                (DefaultPage::AyakaMods, "AyakaMods"),
            ],
            |page| AppConfigPatch { default_page: Some(page), ..Default::default() },
            cx,
        ))
        .child(settings_toggle_row(
            "set-close-to-tray",
            "关闭后隐藏到托盘",
            "关闭主窗口后继续运行。右键单击托盘图标可退出。",
            config.close_to_tray,
            cx.listener(|_, &next: &bool, _, cx| {
                cx.emit(SettingsEvent::Update(Box::new(AppConfigPatch {
                    close_to_tray: Some(next),
                    ..Default::default()
                })));
            }),
        ))
        .child(settings_choice_row(
            "set-tray-memory-release",
            "隐藏时释放内存",
            "隐藏到托盘后，停止背景服务并释放界面和网页资源。有待确认的对话框、未保存的配置或进行中的任务时会延迟释放。",
            config.tray_memory_release,
            [
                (MemoryRelease::Never, "从不"),
                (MemoryRelease::Immediately, "立即"),
                (MemoryRelease::ThreeMinutes, "3分钟"),
                (MemoryRelease::TenMinutes, "10分钟"),
                (MemoryRelease::ThirtyMinutes, "30分钟"),
            ],
            |release| AppConfigPatch { tray_memory_release: Some(release), ..Default::default() },
            cx,
        ))
        .child(settings_choice_row(
            "set-reopen-page",
            "重新唤起后打开",
            "从托盘恢复主窗口时打开的页面。",
            config.reopen_default_page,
            [(false, "当前页面"), (true, "默认页面")],
            |default| AppConfigPatch { reopen_default_page: Some(default), ..Default::default() },
            cx,
        ));
    let cache = settings_card(cx).child(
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
    );

    div()
        .flex()
        .flex_col()
        .gap(d.group_gap)
        .child(settings_group("路径设置", paths, cx))
        .child(settings_group("窗口行为", behavior, cx))
        .child(settings_group("存储空间", cache, cx))
}

fn render_community_section(app: &SettingsPage, cx: &Context<SettingsPage>) -> impl IntoElement+use<> {
    let theme = &crate::themes::current(cx);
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
    let download = settings_card(cx).child(settings_toggle_row(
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
    ));
    let gamebanana = settings_card(cx)
        .child(settings_field_row(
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
        ))
        .child(settings_toggle_row(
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
        ));

    div()
        .flex()
        .flex_col()
        .gap(d.group_gap)
        .child(settings_group("下载与安装", download, cx))
        .child(settings_group("GameBanana", gamebanana, cx))
        .child(render_youdao_fields(app, cx))
}

fn render_preferences_section(app: &SettingsPage, cx: &mut Context<SettingsPage>) -> impl IntoElement+use<> {
    let theme = &crate::themes::current(cx);
    let d = theme.dimensions;
    let config = Session::config(cx);
    let selected_count = config
        .exclusive_install_exempt_groups
        .iter()
        .filter(|group| app.groups.as_ref().is_none_or(|groups| groups.contains(group)))
        .collect::<HashSet<_>>()
        .len();
    let groups_available = app.groups.is_some();
    let label = format!("已选 {selected_count} 个分组");
    let mut exempt_menu = SelectMenu::multiple(
        "set-exempt-groups",
        config.exclusive_install_exempt_groups.clone(),
        cx.listener(|this, groups: &[String], _, cx| this.save_exempt_groups(groups.to_vec(), cx)),
    )
    .min_width(px(128.))
    .clearable()
    .close_on_clear(true);
    for group in app.groups.as_deref().unwrap_or_default() {
        exempt_menu = exempt_menu.option(format!("set-exempt-group::{group}"), group.clone(), group.clone());
    }
    let group_picker = Select::new(
        Button::new("set-exempt-groups-trigger")
            .label(label.clone())
            .disabled(!groups_available),
        format!("独占安装豁免分组，{label}"),
    )
    .menu(exempt_menu);
    let library = settings_card(cx)
        .child(settings_toggle_row(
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
        ))
        .child(settings_toggle_row(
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
        ))
        .child(settings_toggle_row(
            "set-toggle-random-on-launch",
            "模组随机切换",
            "点击组名旁的骰子，启动游戏时从该组随机启用一个模组。开启后，点击带斜杠的骰子可排除或恢复单个模组，点击图钉可指定一个模组在下次启动时固定启用。",
            config.random_on_launch_enabled,
            cx.listener(|_, &next: &bool, _, cx| {
                cx.emit(SettingsEvent::Update(Box::new(AppConfigPatch {
                    random_on_launch_enabled: Some(next),
                    ..Default::default()
                })));
            }),
        ))
        .child(settings_field_row(
            "独占安装豁免分组",
            if groups_available {
                "选中的分组允许同时安装多个模组。"
            } else {
                "无法读取模组分组。"
            },
            div().flex().justify_end().child(group_picker),
        ))
        .child(settings_toggle_row(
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
        ))
        .child(settings_toggle_row(
            "set-toggle-verify-mods-on-launch",
            "启动游戏时校验已安装模组",
            "以备份目录为准，自动同步文件不一致的模组，包括本次随机选中的模组。",
            config.verify_mods_on_launch,
            cx.listener(|_, &next: &bool, _, cx| {
                cx.emit(SettingsEvent::Update(Box::new(AppConfigPatch {
                    verify_mods_on_launch: Some(next),
                    ..Default::default()
                })));
            }),
        ));

    let workbench = settings_card(cx)
        .child(settings_field_row(
            "AES 密钥",
            "用于读取游戏的加密容器。",
            TextInput::new(&app.aes_key_input),
        ))
        .children(render_path_rows(app, cx));

    div()
        .flex()
        .flex_col()
        .gap(d.group_gap)
        .child(settings_group("模组库", library, cx))
        .child(settings_group("工作台", workbench, cx))
}

fn render_youdao_fields(app: &SettingsPage, cx: &Context<SettingsPage>) -> impl IntoElement+use<> {
    let theme = &crate::themes::current(cx);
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
                },
                Err(error) => {
                    AppLogger::global().error(format!("清除有道凭据失败：{error:#}"));
                },
            }
            cx.notify();
        }));

    let fields = settings_card(cx)
        .children((!app.youdao_status.configured).then(|| {
            div()
                .text_size(ty.caption)
                .text_color(colors.help)
                .child("尚未配置凭据。请填写有道智云大模型翻译应用 ID 与应用密钥（使用独立 DPAPI 文件加密保存）。")
        }))
        .child(settings_field_row(
            "应用 ID",
            "有道智云控制台创建的大模型翻译应用 ID。",
            TextInput::new(&app.youdao_id_input),
        ))
        .child(settings_field_row(
            "应用密钥",
            "更新应用 ID 时可留空。密钥由 DPAPI 加密，仅当前 Windows 用户可读。",
            TextInput::new(&app.youdao_secret_input),
        ))
        .child(div().flex().justify_end().gap(d.control_gap).child(clear_btn));
    settings_group("有道翻译", fields, cx)
}

fn render_advanced_section(
    app: &mut SettingsPage,
    window: &Window,
    cx: &mut Context<SettingsPage>,
) -> impl IntoElement+use<> {
    let d = crate::themes::current(cx).dimensions;
    let fps_enabled = Session::config(cx).fps_counter_enabled;

    let diagnostics = settings_card(cx).child(settings_toggle_row(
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
    ));

    let files = settings_card(cx)
        .debug_selector(|| "set-config-files".into())
        .children((0..app.ini_editors.len()).filter_map(|index| render_ini_panel(app, index, window, cx)));

    div()
        .flex()
        .flex_col()
        .gap(d.group_gap)
        .child(settings_group("性能", diagnostics, cx))
        .child(settings_group("配置文件", files, cx))
}

fn render_ini_panel(
    app: &mut SettingsPage,
    index: usize,
    window: &Window,
    cx: &mut Context<SettingsPage>,
) -> Option<impl IntoElement+use<>> {
    let theme = &crate::themes::current(cx);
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
        .label(
            if ini.conflict && ini.dirty(cx) {
                "放弃修改并重新加载"
            } else {
                "重新加载"
            },
        )
        .on_click(cx.listener(move |this, _, window, cx| {
            this.ini_editors[index].reload(window, cx);
            cx.notify();
        }));

    let panel = div()
        .id(panel_id)
        .debug_selector(move || panel_id.into())
        .flex()
        .flex_col()
        .flex_shrink_0()
        .gap(d.block_gap)
        .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
            let key = &event.keystroke;
            if key.key.eq_ignore_ascii_case("s") && (key.modifiers.control || key.modifiers.platform) {
                cx.stop_propagation();
                this.ini_editors[index].commit(cx);
            }
        }))
        .child(div().text_size(ty.caption).text_color(colors.help).child(config_path))
        .children(loaded.then(|| CodeEditor::new(&mut ini.document, title, cx).height(px(editor_height))))
        .children(ini.error.iter().map(|error| {
            div()
                .text_size(ty.caption)
                .text_color(colors.accent)
                .child(error.clone())
        }))
        .children((ini.conflict || !loaded).then(|| div().flex().justify_end().child(reload_ini)));
    Some(settings_group(title, panel, cx))
}

pub(super) fn ini_highlights(text: &str) -> Vec<(std::ops::Range<usize>, SyntaxKind)> {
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
            SyntaxKind::Comment
        } else if line.starts_with('[') && line.ends_with(']') && !line[1..line.len() - 1].trim().is_empty() {
            SyntaxKind::Keyword
        } else if let Some((key, _)) = line.split_once('=')
            && !key.trim_end().is_empty()
        {
            let separator = start + key.len();
            decorations.push((start..separator, SyntaxKind::Property));
            if separator + 1 < end {
                decorations.push((separator + 1..end, SyntaxKind::String));
            }
            continue;
        } else {
            SyntaxKind::Invalid
        };
        decorations.push((start..end, style));
    }
    decorations
}

/// 原版 `.settings-field` 两列对齐表单行。
fn settings_field_row(label: &'static str, help: &'static str, control: impl IntoElement) -> impl IntoElement {
    FormField::new(label, control).help(help).label_width(px(320.0))
}

fn settings_choice_row<T: Copy+PartialEq+'static, const N: usize>(
    id: &'static str,
    title: &'static str,
    help: &'static str,
    current: T,
    choices: [(T, &'static str); N],
    patch: fn(T) -> AppConfigPatch,
    cx: &Context<SettingsPage>,
) -> impl IntoElement+use<T, N> {
    let mut menu = SelectMenu::single(
        id,
        current,
        cx.listener(move |_, &value, _, cx| cx.emit(SettingsEvent::Update(Box::new(patch(value))))),
    )
    .radio()
    .min_width(px(144.));
    let mut label = "";
    for (index, (value, text)) in choices.into_iter().enumerate() {
        if value == current {
            label = text;
        }
        menu = menu.option(format!("{id}-{index}"), text, value);
    }
    let control = Select::new(Button::new(id).label(label), format!("{title}，{label}")).menu(menu);
    FormField::new(title, control).help(help)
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
