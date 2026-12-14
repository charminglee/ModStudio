//! 分组设置工作区：路径、背景与偏好、工作台、缓存清理与原生原始 INI 编辑器。

use gpui_kit::component::Sizable as _;
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Editor, EditorState, Input, InputState};
use gpui_kit::{
    AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use modstudio_community::YoudaoCredentialsStatus;
use modstudio_community::youdao::{clear_credentials, get_credentials_status, save_credentials};
use modstudio_core::cache::{
    CacheKind, CacheSizes, clear_cache, format_bytes, measure_cache_sizes,
};
use modstudio_core::config::{
    AppConfigData, AppConfigPatch, BACKGROUND_MASK_OPACITY_MAX, BACKGROUND_MASK_OPACITY_MIN,
    read_config_file, save_config_file, update_config,
};
use modstudio_core::logger::AppLogger;

use crate::{ModStudioApp, theme};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsSection {
    Paths,
    Preferences,
    Workbench,
    Advanced,
}

pub struct SettingsViewState {
    pub section: SettingsSection,
    pub game_dir_input: Entity<InputState>,
    pub backups_dir_input: Entity<InputState>,
    pub bg_pipe_input: Entity<InputState>,
    pub exempt_groups_input: Entity<InputState>,
    pub aes_key_input: Entity<InputState>,
    pub mapping_input: Entity<InputState>,
    pub youdao_id_input: Entity<InputState>,
    pub youdao_secret_input: Entity<InputState>,
    pub youdao_status: YoudaoCredentialsStatus,
    pub ini_editor: Entity<EditorState>,
    pub ini_original: String,
    pub cache_sizes: CacheSizes,
    pub notice: Option<String>,
}

impl SettingsViewState {
    pub fn new(
        config: &AppConfigData,
        window: &mut Window,
        cx: &mut Context<ModStudioApp>,
    ) -> Self {
        let game_dir_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder("游戏安装根目录");
            s.set_value(config.game_directory.clone(), window, cx);
            s
        });
        let backups_dir_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder("模组备份目录");
            s.set_value(config.backups_directory.clone(), window, cx);
            s
        });
        let bg_pipe_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder(r"\\.\pipe\smart-background");
            s.set_value(config.bg_service_pipe.clone(), window, cx);
            s
        });
        let exempt_groups_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder("逗号分隔，如 UI");
            s.set_value(config.exclusive_install_exempt_groups.join(","), window, cx);
            s
        });
        let aes_key_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder("0x 开头的 64 位十六进制密钥");
            s.set_value(config.workbench_aes_key.clone(), window, cx);
            s
        });
        let mapping_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder("可选 .usmap 映射文件路径");
            s.set_value(config.workbench_mapping.clone(), window, cx);
            s
        });
        let youdao_status = get_credentials_status().unwrap_or_default();
        let initial_youdao_id = youdao_status.app_id.clone();
        let youdao_id_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder("有道智云大模型翻译应用 ID");
            s.set_value(initial_youdao_id, window, cx);
            s
        });
        let youdao_secret_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("有道应用密钥（更新应用 ID 时留空可沿用已保存密钥）")
        });

        let ini_raw = read_config_file().unwrap_or_default();
        let ini_for_editor = ini_raw.clone();
        let ini_editor = cx.new(|cx| {
            let mut e = EditorState::new(window, cx);
            e.set_value(ini_for_editor, window, cx);
            e
        });

        Self {
            section: SettingsSection::Paths,
            game_dir_input,
            backups_dir_input,
            bg_pipe_input,
            exempt_groups_input,
            aes_key_input,
            mapping_input,
            youdao_id_input,
            youdao_secret_input,
            youdao_status,
            ini_editor,
            ini_original: ini_raw,
            cache_sizes: measure_cache_sizes(),
            notice: None,
        }
    }

    pub fn sync_from_config(
        &mut self,
        config: &AppConfigData,
        window: &mut Window,
        cx: &mut Context<ModStudioApp>,
    ) {
        self.game_dir_input.update(cx, |s, cx| {
            s.set_value(config.game_directory.clone(), window, cx)
        });
        self.backups_dir_input.update(cx, |s, cx| {
            s.set_value(config.backups_directory.clone(), window, cx)
        });
        self.bg_pipe_input.update(cx, |s, cx| {
            s.set_value(config.bg_service_pipe.clone(), window, cx)
        });
        self.exempt_groups_input.update(cx, |s, cx| {
            s.set_value(config.exclusive_install_exempt_groups.join(","), window, cx)
        });
        self.aes_key_input.update(cx, |s, cx| {
            s.set_value(config.workbench_aes_key.clone(), window, cx)
        });
        self.mapping_input.update(cx, |s, cx| {
            s.set_value(config.workbench_mapping.clone(), window, cx)
        });
        self.reload_ini_text(window, cx);
    }

    pub fn reload_ini_text(&mut self, window: &mut Window, cx: &mut Context<ModStudioApp>) {
        if let Ok(raw) = read_config_file() {
            self.ini_original = raw.clone();
            self.ini_editor
                .update(cx, |e, cx| e.set_value(raw, window, cx));
        }
    }
}

pub fn render_settings_view(
    app: &ModStudioApp,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<> {
    let section = app.settings.section;

    let nav_item = |id: &'static str,
                    label: &'static str,
                    target: SettingsSection,
                    cx: &mut Context<ModStudioApp>| {
        let active = section == target;
        div()
            .id(id)
            .px_3()
            .py_2()
            .rounded(px(6.0))
            .cursor_pointer()
            .text_xs()
            .font_semibold()
            .bg(if active {
                theme::vermilion()
            } else {
                gpui_kit::transparent_black()
            })
            .text_color(if active { theme::paper() } else { theme::ink() })
            .hover(move |s| if active { s } else { s.bg(theme::peach()) })
            .on_click(cx.listener(move |this, _, window, cx| {
                this.settings.section = target;
                if target == SettingsSection::Advanced {
                    this.settings.cache_sizes = measure_cache_sizes();
                    this.settings.reload_ini_text(window, cx);
                }
                cx.notify();
            }))
            .child(label)
    };

    let n_paths = nav_item("set-tab-paths", "路径", SettingsSection::Paths, cx);
    let n_pref = nav_item(
        "set-tab-pref",
        "偏好与背景",
        SettingsSection::Preferences,
        cx,
    );
    let n_wb = nav_item("set-tab-wb", "工作台", SettingsSection::Workbench, cx);
    let n_adv = nav_item(
        "set-tab-adv",
        "高级与原始 INI",
        SettingsSection::Advanced,
        cx,
    );

    let panel = match section {
        SettingsSection::Paths => render_paths_section(app, cx).into_any_element(),
        SettingsSection::Preferences => render_preferences_section(app, cx).into_any_element(),
        SettingsSection::Workbench => render_workbench_section(app, cx).into_any_element(),
        SettingsSection::Advanced => render_advanced_section(app, cx).into_any_element(),
    };

    let notice_banner = app.settings.notice.clone().map(|msg| {
        div()
            .px_3()
            .py_2()
            .rounded(px(6.0))
            .bg(theme::peach())
            .text_xs()
            .text_color(theme::ink())
            .child(msg)
    });

    let mut right_col = div()
        .id("settings-content-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .p_5()
        .flex()
        .flex_col()
        .gap_4();
    if let Some(banner) = notice_banner {
        right_col = right_col.child(banner);
    }
    right_col = right_col.child(panel);

    div()
        .flex()
        .size_full()
        .min_h_0()
        .bg(theme::surface_paper())
        .child(
            div()
                .w(px(200.0))
                .h_full()
                .flex_shrink_0()
                .bg(theme::surface_cream())
                .border_r_1()
                .border_color(theme::rule())
                .p_3()
                .flex()
                .flex_col()
                .gap_1()
                .child(div().px_2().pb_2().text_sm().font_semibold().child("设置"))
                .child(n_paths)
                .child(n_pref)
                .child(n_wb)
                .child(n_adv),
        )
        .child(right_col)
}

fn render_paths_section(
    app: &ModStudioApp,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<> {
    let pick_game_btn = Button::new("pick-game-dir")
        .secondary()
        .small()
        .label("浏览…")
        .on_click(cx.listener(|this, _, window, cx| {
            if let Some(dir) = rfd::FileDialog::new()
                .set_title("选择游戏安装目录")
                .pick_folder()
            {
                let text = dir.display().to_string().replace('\\', "/");
                this.settings
                    .game_dir_input
                    .update(cx, |s, cx| s.set_value(text, window, cx));
                cx.notify();
            }
        }));

    let pick_backup_btn = Button::new("pick-backup-dir")
        .secondary()
        .small()
        .label("浏览…")
        .on_click(cx.listener(|this, _, window, cx| {
            if let Some(dir) = rfd::FileDialog::new()
                .set_title("选择模组备份目录")
                .pick_folder()
            {
                let text = dir.display().to_string().replace('\\', "/");
                this.settings
                    .backups_dir_input
                    .update(cx, |s, cx| s.set_value(text, window, cx));
                cx.notify();
            }
        }));

    let save_paths_btn = Button::new("save-paths-btn")
        .primary()
        .small()
        .label("保存路径并刷新模组库")
        .on_click(cx.listener(|this, _, window, cx| {
            let game_dir = this.settings.game_dir_input.read(cx).value().to_string();
            let backups_dir = this.settings.backups_dir_input.read(cx).value().to_string();
            match update_config(AppConfigPatch {
                game_directory: Some(game_dir),
                backups_directory: Some(backups_dir),
                ..Default::default()
            }) {
                Ok(next) => {
                    this.config = next.clone();
                    this.settings.sync_from_config(&next, window, cx);
                    this.mod_lib.rescan(&this.config);
                    this.settings.notice = Some("已保存路径配置并重新扫描模组库。".to_string());
                    AppLogger::global().info("已更新游戏目录与备份目录配置");
                }
                Err(error) => {
                    this.settings.notice = Some(format!("保存路径失败：{error:#}"));
                }
            }
            cx.notify();
        }));

    let migrate_backups_btn = Button::new("migrate-backups-btn")
        .secondary()
        .small()
        .label("迁移现有备份到新目录")
        .on_click(cx.listener(|this, _, window, cx| {
            if this.busy_activity.is_some() {
                return;
            }
            let target_dir = this
                .settings
                .backups_dir_input
                .read(cx)
                .value()
                .trim()
                .to_string();
            if target_dir.is_empty() {
                this.settings.notice = Some("请先填写目标模组备份目录。".to_string());
                cx.notify();
                return;
            }
            let old_dir = std::path::PathBuf::from(&this.config.backups_directory);
            let new_dir = std::path::PathBuf::from(&target_dir);
            let cfg_path = this.config.config_path.clone();
            match modstudio_mods::operations::migrate_backups(&old_dir, &new_dir, &cfg_path) {
                Ok(()) => match update_config(AppConfigPatch {
                    backups_directory: Some(target_dir),
                    ..Default::default()
                }) {
                    Ok(next) => {
                        this.config = next.clone();
                        this.settings.sync_from_config(&next, window, cx);
                        this.mod_lib.rescan(&this.config);
                        this.settings.notice =
                            Some("模组备份目录已完成原子迁移并更新配置。".to_string());
                    }
                    Err(error) => {
                        this.settings.notice =
                            Some(format!("目录已迁移，但写入配置失败：{error:#}"));
                    }
                },
                Err(error) => {
                    this.settings.notice = Some(format!("迁移失败：{error:#}"));
                    AppLogger::global().error(format!("备份目录迁移失败：{error:#}"));
                }
            }
            cx.notify();
        }));

    div()
        .p_4()
        .rounded(px(8.0))
        .bg(theme::surface_cream())
        .border_1()
        .border_color(theme::rule())
        .flex()
        .flex_col()
        .gap_3()
        .child(div().text_sm().font_semibold().child("游戏与备份路径"))
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(div().text_xs().font_semibold().child("游戏安装目录"))
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .child(Input::new(&app.settings.game_dir_input)),
                        )
                        .child(pick_game_btn),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme::muted_ink())
                        .child(format!("自动派生模组目录：{}", app.config.mods_directory)),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme::muted_ink())
                        .child(format!("自动派生启动器：{}", app.config.game_launcher)),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(div().text_xs().font_semibold().child("模组备份目录"))
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .child(Input::new(&app.settings.backups_dir_input)),
                        )
                        .child(pick_backup_btn),
                ),
        )
        .child(
            div()
                .flex()
                .justify_end()
                .gap_2()
                .child(migrate_backups_btn)
                .child(save_paths_btn),
        )
}

fn render_toggle_row<F>(
    id: &'static str,
    title: &'static str,
    desc: &'static str,
    checked: bool,
    on_toggle: F,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<F>
where
    F: Fn(&mut ModStudioApp, bool, &mut Window, &mut Context<ModStudioApp>) + 'static,
{
    let btn = Button::new(id)
        .xsmall()
        .label(if checked { "已开启" } else { "已关闭" });
    let btn = if checked {
        btn.primary()
    } else {
        btn.secondary()
    };
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_3()
        .py_1()
        .child(
            div()
                .flex()
                .flex_col()
                .child(div().text_xs().font_semibold().child(title))
                .child(div().text_xs().text_color(theme::muted_ink()).child(desc)),
        )
        .child(btn.on_click(cx.listener(move |this, _, window, cx| {
            on_toggle(this, !checked, window, cx);
            cx.notify();
        })))
}

fn render_preferences_section(
    app: &ModStudioApp,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<> {
    let bg_toggle = render_toggle_row(
        "pref-bg-enabled",
        "连接 SmartBackground 独立背景服务",
        "关闭后主界面始终使用暖白纯底色，不连接命名管道。",
        app.config.bg_service_enabled,
        |this, next, window, cx| {
            this.apply_config_patch(
                AppConfigPatch {
                    bg_service_enabled: Some(next),
                    ..Default::default()
                },
                window,
                cx,
            );
            this.reconnect_background(cx);
        },
        cx,
    );

    let restore_cat_toggle = render_toggle_row(
        "pref-restore-cat",
        "启动时恢复上次打开的分类",
        "重新打开应用时自动定位到上次离开的分类。",
        app.config.restore_last_category,
        |this, next, window, cx| {
            this.apply_config_patch(
                AppConfigPatch {
                    restore_last_category: Some(next),
                    ..Default::default()
                },
                window,
                cx,
            );
        },
        cx,
    );

    let pack_toggle = render_toggle_row(
        "pref-auto-pack",
        "重新打包自动复用上次源文件夹",
        "减少重复选择同一模组工程目录。",
        app.config.auto_use_last_packaging_path,
        |this, next, window, cx| {
            this.apply_config_patch(
                AppConfigPatch {
                    auto_use_last_packaging_path: Some(next),
                    ..Default::default()
                },
                window,
                cx,
            );
        },
        cx,
    );

    let gb_install_toggle = render_toggle_row(
        "pref-gb-install",
        "社区下载完成后自动安装",
        "GameBanana 与 AyakaMods 共用此偏好。",
        app.config.gamebanana_install_after_download,
        |this, next, window, cx| {
            this.apply_config_patch(
                AppConfigPatch {
                    gamebanana_install_after_download: Some(next),
                    ..Default::default()
                },
                window,
                cx,
            );
        },
        cx,
    );

    let fps_toggle = render_toggle_row(
        "pref-fps-counter",
        "在顶部标题栏显示 FPS 计数器",
        "用于观察 GPUI 渲染帧率（NTEMM_FPS=1 环境变量可强制开启）。",
        app.config.fps_counter_enabled,
        |this, next, window, cx| {
            this.apply_config_patch(
                AppConfigPatch {
                    fps_counter_enabled: Some(next),
                    ..Default::default()
                },
                window,
                cx,
            );
        },
        cx,
    );

    let current_opacity = app.config.background_mask_opacity;
    let dec_opacity = Button::new("pref-opacity-dec")
        .secondary()
        .xsmall()
        .label("－10%")
        .on_click(cx.listener(move |this, _, window, cx| {
            let next = current_opacity
                .saturating_sub(10)
                .clamp(BACKGROUND_MASK_OPACITY_MIN, BACKGROUND_MASK_OPACITY_MAX);
            this.apply_config_patch(
                AppConfigPatch {
                    background_mask_opacity: Some(next),
                    ..Default::default()
                },
                window,
                cx,
            );
            cx.notify();
        }));
    let inc_opacity = Button::new("pref-opacity-inc")
        .secondary()
        .xsmall()
        .label("＋10%")
        .on_click(cx.listener(move |this, _, window, cx| {
            let next = current_opacity
                .saturating_add(10)
                .clamp(BACKGROUND_MASK_OPACITY_MIN, BACKGROUND_MASK_OPACITY_MAX);
            this.apply_config_patch(
                AppConfigPatch {
                    background_mask_opacity: Some(next),
                    ..Default::default()
                },
                window,
                cx,
            );
            cx.notify();
        }));

    let save_pref_btn = Button::new("save-pref-text")
        .primary()
        .small()
        .label("保存管道名与豁免分组")
        .on_click(cx.listener(|this, _, window, cx| {
            let pipe = this.settings.bg_pipe_input.read(cx).value().to_string();
            let exempt_raw = this
                .settings
                .exempt_groups_input
                .read(cx)
                .value()
                .to_string();
            let groups: Vec<String> = exempt_raw
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect();
            this.apply_config_patch(
                AppConfigPatch {
                    bg_service_pipe: Some(pipe),
                    exclusive_install_exempt_groups: Some(groups),
                    ..Default::default()
                },
                window,
                cx,
            );
            this.reconnect_background(cx);
            this.settings.notice = Some("已保存背景管道与互斥豁免分组设置。".to_string());
            cx.notify();
        }));

    let pref_card = div()
        .p_4()
        .rounded(px(8.0))
        .bg(theme::surface_cream())
        .border_1()
        .border_color(theme::rule())
        .flex()
        .flex_col()
        .gap_3()
        .child(div().text_sm().font_semibold().child("背景服务与操作偏好"))
        .child(bg_toggle)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(div().text_xs().font_semibold().child("背景遮罩不透明度"))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(dec_opacity)
                        .child(
                            div()
                                .text_xs()
                                .font_semibold()
                                .child(format!("{current_opacity}%")),
                        )
                        .child(inc_opacity),
                ),
        )
        .child(restore_cat_toggle)
        .child(pack_toggle)
        .child(gb_install_toggle)
        .child(fps_toggle)
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_xs()
                        .font_semibold()
                        .child("背景服务命名管道地址"),
                )
                .child(Input::new(&app.settings.bg_pipe_input)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_xs()
                        .font_semibold()
                        .child("同组互斥豁免分组（逗号分隔）"),
                )
                .child(Input::new(&app.settings.exempt_groups_input)),
        )
        .child(div().flex().justify_end().child(save_pref_btn));

    let save_youdao = Button::new("save-youdao-creds")
        .primary()
        .small()
        .label("加密保存凭据")
        .on_click(cx.listener(|this, _, window, cx| {
            let app_id = this.settings.youdao_id_input.read(cx).value().to_string();
            let app_secret = this
                .settings
                .youdao_secret_input
                .read(cx)
                .value()
                .to_string();
            match save_credentials(&app_id, &app_secret) {
                Ok(status) => {
                    this.settings.youdao_status = status;
                    this.settings
                        .youdao_secret_input
                        .update(cx, |s, cx| s.set_value("", window, cx));
                    this.settings.notice =
                        Some("已使用 Win32 DPAPI 加密保存有道大模型翻译凭据。".to_string());
                }
                Err(error) => {
                    this.settings.notice = Some(format!("保存有道凭据失败：{error:#}"));
                }
            }
            cx.notify();
        }));
    let clear_youdao = Button::new("clear-youdao-creds")
        .secondary()
        .small()
        .label("清除凭据")
        .on_click(cx.listener(|this, _, window, cx| {
            match clear_credentials() {
                Ok(status) => {
                    this.settings.youdao_status = status;
                    this.settings
                        .youdao_id_input
                        .update(cx, |s, cx| s.set_value("", window, cx));
                    this.settings
                        .youdao_secret_input
                        .update(cx, |s, cx| s.set_value("", window, cx));
                    this.settings.notice = Some("已清除有道翻译凭据。".to_string());
                }
                Err(error) => {
                    this.settings.notice = Some(format!("清除凭据失败：{error:#}"));
                }
            }
            cx.notify();
        }));

    let youdao_card = div()
        .p_4()
        .rounded(px(8.0))
        .bg(theme::surface_cream())
        .border_1()
        .border_color(theme::rule())
        .flex()
        .flex_col()
        .gap_3()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_sm()
                        .font_semibold()
                        .child("有道大模型翻译（Win32 DPAPI 加密）"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(if app.settings.youdao_status.configured {
                            theme::success()
                        } else {
                            theme::muted_ink()
                        })
                        .child(if app.settings.youdao_status.configured {
                            "已配置加密凭据"
                        } else {
                            "未配置"
                        }),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(div().text_xs().font_semibold().child("应用 ID"))
                .child(Input::new(&app.settings.youdao_id_input)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_xs()
                        .font_semibold()
                        .child("应用密钥（不明文回显）"),
                )
                .child(Input::new(&app.settings.youdao_secret_input)),
        )
        .child(
            div()
                .flex()
                .justify_end()
                .gap_2()
                .child(clear_youdao)
                .child(save_youdao),
        );

    div()
        .flex()
        .flex_col()
        .gap_4()
        .child(pref_card)
        .child(youdao_card)
}

fn render_workbench_section(
    app: &ModStudioApp,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<> {
    let pick_mapping = Button::new("pick-usmap")
        .secondary()
        .small()
        .label("选择 .usmap…")
        .on_click(cx.listener(|this, _, window, cx| {
            if let Some(file) = rfd::FileDialog::new()
                .set_title("选择游戏版本对应的 .usmap 映射文件")
                .add_filter("Unreal Mapping", &["usmap"])
                .pick_file()
            {
                let text = file.display().to_string().replace('\\', "/");
                this.settings
                    .mapping_input
                    .update(cx, |s, cx| s.set_value(text, window, cx));
                cx.notify();
            }
        }));

    let save_wb = Button::new("save-workbench-cfg")
        .primary()
        .small()
        .label("保存工作台配置")
        .on_click(cx.listener(|this, _, window, cx| {
            let aes = this.settings.aes_key_input.read(cx).value().to_string();
            let mapping = this.settings.mapping_input.read(cx).value().to_string();
            this.apply_config_patch(
                AppConfigPatch {
                    workbench_aes_key: Some(aes),
                    workbench_mapping: Some(mapping),
                    ..Default::default()
                },
                window,
                cx,
            );
            this.settings.notice = Some("已保存工作台 AES 与映射文件设置。".to_string());
            cx.notify();
        }));

    div()
        .p_4()
        .rounded(px(8.0))
        .bg(theme::surface_cream())
        .border_1()
        .border_color(theme::rule())
        .flex()
        .flex_col()
        .gap_3()
        .child(
            div()
                .text_sm()
                .font_semibold()
                .child("工作台原生资源解析配置"),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(div().text_xs().font_semibold().child("游戏容器 AES 密钥"))
                .child(Input::new(&app.settings.aes_key_input)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_xs()
                        .font_semibold()
                        .child("自定义 .usmap 映射文件（留空使用内置）"),
                )
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .child(Input::new(&app.settings.mapping_input)),
                        )
                        .child(pick_mapping),
                ),
        )
        .child(div().flex().justify_end().child(save_wb))
}

fn render_advanced_section(
    app: &ModStudioApp,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<> {
    let sizes = app.settings.cache_sizes;

    let clear_runtime = Button::new("clear-cache-runtime")
        .secondary()
        .xsmall()
        .label("清理运行缓存")
        .on_click(cx.listener(|this, _, _, cx| {
            if let Ok(next) = clear_cache(&[CacheKind::Runtime]) {
                this.settings.cache_sizes = next;
                this.settings.notice = Some("已清理运行与 WebView2 缓存。".to_string());
                cx.notify();
            }
        }));
    let clear_trans = Button::new("clear-cache-trans")
        .secondary()
        .xsmall()
        .label("清理翻译缓存")
        .on_click(cx.listener(|this, _, _, cx| {
            if let Ok(next) = clear_cache(&[CacheKind::Translation]) {
                this.settings.cache_sizes = next;
                this.settings.notice = Some("已清理社区译文缓存。".to_string());
                cx.notify();
            }
        }));
    let clear_img = Button::new("clear-cache-img")
        .secondary()
        .xsmall()
        .label("清理图片缓存")
        .on_click(cx.listener(|this, _, _, cx| {
            if let Ok(next) = clear_cache(&[CacheKind::Image]) {
                this.settings.cache_sizes = next;
                this.settings.notice = Some("已清理社区预览图缓存。".to_string());
                cx.notify();
            }
        }));

    let reload_ini = Button::new("ini-reload")
        .secondary()
        .small()
        .label("重新加载")
        .on_click(cx.listener(|this, _, window, cx| {
            this.settings.reload_ini_text(window, cx);
            this.settings.notice = Some("已从磁盘重新加载 NteModManager.ini。".to_string());
            cx.notify();
        }));
    let save_ini = Button::new("ini-save")
        .primary()
        .small()
        .label("保存原始 INI")
        .on_click(cx.listener(|this, _, window, cx| {
            let content = this.settings.ini_editor.read(cx).value().to_string();
            let original = this.settings.ini_original.clone();
            match save_config_file(&original, &content) {
                Ok(next_cfg) => {
                    this.config = next_cfg.clone();
                    this.settings.sync_from_config(&next_cfg, window, cx);
                    this.mod_lib.rescan(&this.config);
                    this.settings.notice =
                        Some("原始 INI 已校验并原子保存，配置已立即生效。".to_string());
                    AppLogger::global().info("已保存手动编辑的 NteModManager.ini");
                }
                Err(error) => {
                    this.settings.notice = Some(format!("保存 INI 失败：{error:#}"));
                }
            }
            cx.notify();
        }));

    div()
        .flex()
        .flex_col()
        .gap_4()
        .child(
            div()
                .p_4()
                .rounded(px(8.0))
                .bg(theme::surface_cream())
                .border_1()
                .border_color(theme::rule())
                .flex()
                .flex_col()
                .gap_2()
                .child(div().text_sm().font_semibold().child("磁盘缓存管理"))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_xs()
                        .child(format!("运行缓存：{}", format_bytes(sizes.runtime_bytes)))
                        .child(clear_runtime),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_xs()
                        .child(format!(
                            "翻译缓存：{}",
                            format_bytes(sizes.translation_bytes)
                        ))
                        .child(clear_trans),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_xs()
                        .child(format!("图片缓存：{}", format_bytes(sizes.image_bytes)))
                        .child(clear_img),
                ),
        )
        .child(
            div()
                .p_4()
                .rounded(px(8.0))
                .bg(theme::surface_cream())
                .border_1()
                .border_color(theme::rule())
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(div().text_sm().font_semibold().child(format!(
                            "原始配置文件（{}）",
                            app.config.config_path.display()
                        )))
                        .child(div().flex().gap_2().child(reload_ini).child(save_ini)),
                )
                .child(
                    div()
                        .h(px(300.0))
                        .w_full()
                        .border_1()
                        .border_color(theme::rule())
                        .rounded(px(6.0))
                        .overflow_hidden()
                        .child(Editor::new(&app.settings.ini_editor)),
                ),
        )
}
