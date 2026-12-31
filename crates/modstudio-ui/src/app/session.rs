use std::sync::Arc;

use modstudio_core::config::{AppConfigData, GameRules};
use modstudio_core::logger::AppLogger;
use modstudio_core::paths::{config_file_path, config_root};
use modstudio_mods::repository::RepoPaths;
use modstudio_mods::repository::packages::PackageCache;
use modstudio_mods::repository::updates::recover_updates;
use nyui::gpui::{self, App, Context, Global, Window};
use nyui::theme::ThemeId;
use tokio::runtime::Handle;

use crate::features::community::GameBananaAccount;
use crate::features::library::BusyActivity;

pub(super) struct GameChoice {
    pub rules: Arc<GameRules>,
    pub logo: Option<Arc<gpui::RenderImage>>,
    pub icon: Option<Arc<gpui::RenderImage>>,
    pub theme: ThemeId,
}

pub(crate) struct Session {
    pub(super) games: Vec<GameChoice>,
    pub(super) game: usize,
    pub(super) config: AppConfigData,
    pub(crate) gamebanana_account: GameBananaAccount,
    pub(crate) package_cache: Arc<PackageCache>,
    pub(crate) bg_connected: bool,
    pub(crate) bg_exited_for_fullscreen: bool,
    pub(crate) busy_activity: Option<BusyActivity>,
    pub(super) file_dialog_open: bool,
    runtime: Handle,
}

impl Global for Session {}

impl Session {
    pub(crate) fn start(runtime: Handle, cx: &mut App) {
        let registry = crate::themes::registry();
        let root = config_root();
        let mut rules = if cfg!(test) {
            GameRules::builtins()
        } else {
            GameRules::discover(&root).unwrap_or_else(|error| {
                AppLogger::global().error(format!("读取游戏规则失败：{error:#}"));
                Vec::new()
            })
        };
        rules.retain(|game| {
            let valid = registry.ids().any(|id| id.0 == game.theme);
            if !valid {
                AppLogger::global().warning(format!("已跳过未知主题：{}", game.theme));
            }
            valid
        });
        let missing_rules = rules.is_empty();
        if missing_rules {
            AppLogger::global().error("没有有效的游戏规则，请检查游戏目录下的 game.ini。");
            rules.push(Arc::new(
                GameRules::parse(
                    "unconfigured",
                    &format!(
                        "[Game]\r\nversion=1\r\nname=未配置游戏\r\ntheme={}",
                        crate::themes::DEFAULT_THEME
                    ),
                )
                .expect("无法初始化空游戏配置"),
            ));
        }
        let config = if cfg!(test) || missing_rules {
            AppConfigData::defaults(rules[0].clone())
        } else {
            AppConfigData::load(&config_file_path(), &rules).unwrap_or_else(|error| {
                AppLogger::global().error(format!("读取全局配置失败：{error:#}"));
                let mut config = AppConfigData::defaults(rules[0].clone());
                config.game_directory.clear();
                config.mods_directory.clear();
                config.paks_directory.clear();
                config.backups_directory.clear();
                config.game_launcher.clear();
                config
            })
        };
        let game = rules
            .iter()
            .position(|rule| rule.id == config.game.id)
            .unwrap_or_default();
        let icon_size = (crate::graphics::MENU_ICON_SIZE * 2.) as u32;
        let games: Vec<_> = rules
            .into_iter()
            .map(|rules| GameChoice {
                logo: crate::assets::game_logo(&rules),
                icon: rules
                    .builtin_icon()
                    .and_then(|bytes| crate::assets::decode_game_png(bytes, icon_size, icon_size)),
                theme: ThemeId::from(rules.theme.clone()),
                rules,
            })
            .collect();
        let session = Self {
            games,
            game,
            config,
            gamebanana_account: GameBananaAccount::default(),
            package_cache: Arc::default(),
            bg_connected: false,
            bg_exited_for_fullscreen: false,
            busy_activity: None,
            file_dialog_open: false,
            runtime,
        };
        nyui::init(nyui::UiConfig::new(registry, session.games[game].theme.clone()), cx).expect("无法应用游戏主题");

        if !cfg!(test) {

            for other in &session.games {

                if other.rules.id == session.config.game.id || !other.rules.supports_library() {

                    continue;
                }

                let mut config = session.config.clone();

                config.game = other.rules.clone();

                let cache = session.package_cache.clone();

                session.runtime.spawn_blocking(move || {

                    let result = config.reload().and_then(|config| {

                        if config.library_ready() {

                            let paths = RepoPaths::from_config(&config);

                            recover_updates(&paths)?;

                            cache.scan(&paths.backups_dir, false)?;
                        }

                        Ok(())
                    });

                    if let Err(error) = result {

                        AppLogger::global().warning(format!("校验「{}」的模组三件套失败：{error:#}", config.game.name));
                    }
                });
            }
        }
        cx.set_global(session);
    }

    pub(crate) fn config(cx: &App) -> &AppConfigData {
        &cx.global::<Self>().config
    }

    pub(crate) fn runtime(cx: &App) -> Handle {
        cx.global::<Self>().runtime.clone()
    }

    /// 先占用会话，再创建可能立即打开系统窗口的对话框。
    pub(crate) fn run_file_dialog<V: 'static, T: 'static, Fut, F>(
        window: &mut Window,
        cx: &mut Context<V>,
        open: impl FnOnce() -> Fut,
        on_picked: F,
    ) where
        Fut: std::future::Future<Output = Option<T>> + 'static,
        F: FnOnce(&mut V, T, &mut Window, &mut Context<V>) + 'static,
    {
        let session = cx.global_mut::<Self>();
        if session.file_dialog_open {
            return;
        }
        session.file_dialog_open = true;
        let dialog = open();
        let window = window.window_handle();
        cx.spawn(async move |entity, cx| {
            let picked = dialog.await;
            cx.update(|cx| cx.global_mut::<Self>().file_dialog_open = false);
            if let Some(value) = picked {
                let _ = window.update(cx, |_, window, cx| {
                    let _ = entity.update(cx, |view, cx| on_picked(view, value, window, cx));
                });
            }
        })
        .detach();
    }
}
