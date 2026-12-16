use crate::features::library::BusyActivity;
use gpui::{App, Context, Global, Window};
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
    file_dialog_open: bool,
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
            file_dialog_open: false,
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
