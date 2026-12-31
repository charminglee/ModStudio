use std::path::Path;
use std::process::Command;

use modstudio_core::config::AppConfigData;
use modstudio_core::logger::AppLogger;
use modstudio_mods::OperationResult;
use modstudio_mods::operations::prepare_mods_for_launch;
use nyui::gpui::{App, Context, Window};
use tokio::runtime::Handle;
use tokio::sync::mpsc;

use super::{ModStudioApp, Session};
use crate::features::library::BusyActivity;
use crate::integrations::launcher::GameLauncher;

pub(super) struct GameLaunch {
    config:  AppConfigData,
    runtime: Handle,
}

pub(super) enum LaunchUpdate {
    Progress(BusyActivity),
    Prepared { blocked: bool, warning: Option<String> },
}

impl GameLaunch {
    pub(super) fn new(config: AppConfigData, cx: &App) -> Result<Self, String> {
        if config.game_launcher.is_empty() {
            return Err(format!("请先在「设置 → 常规」中配置{}的游戏启动器。", config.game.name));
        }
        let launcher = Path::new(&config.game_launcher);
        if !launcher.is_absolute() || !launcher.is_file() {
            return Err(format!("找不到游戏启动器：{}", launcher.display()));
        }
        Ok(Self {
            config,
            runtime: Session::runtime(cx),
        })
    }

    pub(super) fn initial_activity(&self) -> BusyActivity {
        BusyActivity {
            message: format!("正在准备启动{}……", self.config.game.name),
            percent: None,
        }
    }

    pub(super) async fn run(self, mut update: impl FnMut(LaunchUpdate)) -> Result<(String, Option<String>), String> {
        let Self { config, runtime } = self;
        let game = config.game.clone();
        let launcher = config.game_launcher.clone();
        let mut warning = None;
        if config.library_ready() && (config.random_on_launch_enabled || config.verify_mods_on_launch) {
            let (tx, mut rx) = mpsc::unbounded_channel();
            let job = runtime.spawn_blocking(move || {
                prepare_mods_for_launch(&config, |message, percent| {
                    let _ = tx.send(BusyActivity {
                        message: message.to_owned(),
                        percent: Some(percent),
                    });
                })
            });
            while let Some(progress) = rx.recv().await {
                update(LaunchUpdate::Progress(progress));
            }
            let result = job
                .await
                .unwrap_or_else(|error| OperationResult::err(format!("模组任务异常：{error}")));
            let blocked = result.blocking_game.is_some();
            if !result.success && !blocked {
                AppLogger::global().warning(&result.message);
                let detail = match result.message.split_once('\n') {
                    Some((first, _)) => format!("{first}，其余详情见日志。"),
                    None => result.message.clone(),
                };
                warning = Some(format!("{detail}\n继续启动游戏。"));
            }
            if !result.message.is_empty() {
                update(LaunchUpdate::Prepared {
                    blocked,
                    warning: warning.clone(),
                });
            }
            if blocked {
                return Err(result.message);
            }
        }

        let official = GameLauncher::detect(&game.id, Path::new(&launcher));
        let (message, success) = if let Some(game) = official {
            let name = game.name();
            (
                format!("正在通过官方启动器启动{name}…"),
                format!("已检测到{name}游戏进程。"),
            )
        } else {
            ("正在启动游戏……".to_owned(), "已启动游戏启动器。".to_owned())
        };
        update(LaunchUpdate::Progress(BusyActivity { message, percent: None }));
        AppLogger::global().info(format!("正在启动游戏：{launcher}"));
        let result = runtime
            .spawn_blocking(move || {
                if let Some(game) = official {
                    game.launch(Path::new(&launcher))
                } else {
                    Command::new(launcher).spawn()?;
                    Ok(())
                }
            })
            .await
            .map_err(|error| format!("启动游戏启动器任务异常：{error}"))
            .and_then(|result| result.map_err(|error| format!("启动游戏失败：{error:#}")));
        if let Err(message) = result {
            return Err(match warning {
                Some(warning) => format!("{warning}\n{message}"),
                None => message,
            });
        }
        Ok((success, warning))
    }
}

impl ModStudioApp {
    pub(crate) fn launch_game(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if cx.global::<Session>().busy_activity.is_some() {
            return;
        }
        let launch = match GameLaunch::new(Session::config(cx).clone(), cx) {
            Ok(launch) => launch,
            Err(message) => {
                AppLogger::global().warning(&message);
                self.show_toast(false, message, cx);
                return;
            },
        };
        self.set_busy_activity(Some(launch.initial_activity()), cx);
        cx.spawn_in(window, async move |this, cx| {
            let result = launch
                .run(|update| {
                    let _ = this.update(cx, |app, cx| match update {
                        LaunchUpdate::Progress(activity) => app.set_busy_activity(Some(activity), cx),
                        LaunchUpdate::Prepared { blocked, warning } => {
                            app.refresh_mod_library(None, cx);
                            if blocked {
                                app.game_running = true;
                            }
                            if let Some(warning) = warning {
                                app.show_toast(false, warning, cx);
                            }
                        },
                    });
                })
                .await;
            let _ = this.update_in(cx, |app, window, cx| {
                app.set_busy_activity(None, cx);
                match result {
                    Ok((success, warning)) => app.on_game_launched(success, warning, window, cx),
                    Err(message) => {
                        AppLogger::global().error(&message);
                        app.show_toast(false, message, cx);
                    },
                }
            });
        })
        .detach();
    }
}
