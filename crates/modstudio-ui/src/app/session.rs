use crate::features::library::BusyActivity;
use gpui::{App, Global};
use modstudio_core::config::{AppConfigData, load_config};
use modstudio_core::logger::AppLogger;
use modstudio_ui_kit::theme::{NTE, ThemeId, ThemeManager, ThemeRegistry};
use tokio::runtime::Handle;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GameId {
    Nte,
}

impl GameId {
    fn theme(self) -> ThemeId {
        match self {
            Self::Nte => NTE,
        }
    }
}

pub(crate) struct Session {
    pub(super) game: GameId,
    pub(super) config: AppConfigData,
    pub(crate) bg_connected: bool,
    pub(crate) busy_activity: Option<BusyActivity>,
    runtime: Handle,
}

impl Global for Session {}

impl Session {
    pub(crate) fn start(runtime: Handle, cx: &mut App) {
        let config = if cfg!(test) {
            AppConfigData::default()
        } else {
            match load_config() {
                Ok(cfg) => {
                    AppLogger::global()
                        .info(format!("已加载配置文件：{}", cfg.config_path.display()));
                    cfg
                }
                Err(error) => {
                    AppLogger::global()
                        .error(format!("加载配置文件失败，将使用默认配置：{error:#}"));
                    AppConfigData::default()
                }
            }
        };

        // 当前只有 NTE，恢复上次游戏与恢复模组分类相互独立。
        let session = Self {
            game: GameId::Nte,
            config,
            bg_connected: false,
            busy_activity: None,
            runtime,
        };
        ThemeManager::install(ThemeRegistry::builtins(), session.game.theme(), cx)
            .expect("无法应用游戏主题");
        cx.set_global(session);
    }

    pub(crate) fn config(cx: &App) -> &AppConfigData {
        &cx.global::<Self>().config
    }

    pub(crate) fn runtime(cx: &App) -> Handle {
        cx.global::<Self>().runtime.clone()
    }
}
