use std::os::windows::process::CommandExt as _;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;

use modstudio_core::background_client::{BackgroundClientEvent, spawn_background_client};
use modstudio_core::logger::AppLogger;
use nyui::gpui::{Context, RenderImage};
use smart_background_protocol::ViewportSize;

use super::{ModStudioApp, Session};
use crate::integrations::background::{decode_debug_overlay, other_app_is_fullscreen};

#[cfg(test)]
#[path = "../tests/app/background.rs"]
mod tests;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

impl Drop for ModStudioApp {
    fn drop(&mut self) {
        self.bg_handle = None;
        self.stop_managed_bg_service();
    }
}

impl ModStudioApp {
    fn stop_managed_bg_service(&mut self) {
        self.bg_service_launch_gen = self.bg_service_launch_gen.wrapping_add(1);
        if let Some(mut child) = self.bg_service_process.take()
            && let Err(error) = child.kill()
        {
            AppLogger::global().warning(format!("停止 SmartBackground 背景服务失败：{error}"));
        }
        self.bg_service_launched_exe = None;
    }

    fn ensure_bg_service_started(&mut self, exe: &str, cx: &mut Context<Self>) {
        if self.bg_service_launched_exe.as_deref() == Some(exe) {
            match self.bg_service_process.as_mut() {
                Some(child) => match child.try_wait() {
                    Ok(None) => return,
                    Ok(Some(_)) | Err(_) => {
                        self.bg_service_process = None;
                        self.bg_service_launched_exe = None;
                    },
                },
                None => return,
            }
        } else {
            self.stop_managed_bg_service();
        }

        let exe_path = Path::new(exe);
        if !exe_path.is_file() {
            AppLogger::global().warning(format!(
                "配置的 SmartBackground 程序不存在，无法自动启动：{exe}"
            ));
            return;
        }

        self.bg_service_launch_gen = self.bg_service_launch_gen.wrapping_add(1);
        let launch_gen = self.bg_service_launch_gen;
        self.bg_service_launched_exe = Some(exe.to_string());

        let mut cmd = Command::new(exe_path);
        cmd.arg("--parent-pid")
            .arg(std::process::id().to_string())
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if let Some(parent) = exe_path.parent().filter(|p| !p.as_os_str().is_empty()) {
            cmd.current_dir(parent);
        }

        let exe_owned = exe.to_string();
        let runtime = Session::runtime(cx);
        // 将 `CreateProcessW` 移至后台阻塞池，避免在 `AppCell` 借用期内被系统钩子或消息泵重入。
        cx.spawn(async move |this, cx| {
            let result = runtime.spawn_blocking(move || cmd.spawn()).await;
            let mut spawned_child = match result {
                Ok(Ok(child)) => Some(child),
                Ok(Err(error)) => {
                    AppLogger::global().warning(format!(
                        "自动启动 SmartBackground 背景服务失败（{exe_owned}）：{error}"
                    ));
                    None
                },
                Err(error) => {
                    AppLogger::global().warning(format!(
                        "自动启动 SmartBackground 背景服务任务异常（{exe_owned}）：{error}"
                    ));
                    None
                },
            };

            let _ = this.update(cx, |view, _| {
                if view.bg_service_launch_gen != launch_gen {
                    return;
                }
                if let Some(child) = spawned_child.take() {
                    AppLogger::global()
                        .info(format!("已自动启动 SmartBackground 背景服务：{exe_owned}"));
                    view.bg_service_process = Some(child);
                } else {
                    view.bg_service_launched_exe = None;
                }
            });
            if let Some(mut stale) = spawned_child
                && let Err(error) = stale.kill()
            {
                AppLogger::global().warning(format!("停止过期的 SmartBackground 背景服务失败：{error}"));
            }
        })
        .detach();
    }

    pub(super) fn sync_background(&mut self, path_changed: bool, cx: &mut Context<Self>) {
        let session = cx.global::<Session>();
        let exit_for_fullscreen = session.config.bg_exit_on_fullscreen
            && !session.config.bg_service_exe.trim().is_empty()
            && other_app_is_fullscreen().unwrap_or(session.bg_exited_for_fullscreen);
        if path_changed || session.bg_exited_for_fullscreen != exit_for_fullscreen {
            self.reconnect_background(exit_for_fullscreen, cx);
        }
    }

    fn reconnect_background(&mut self, exit_for_fullscreen: bool, cx: &mut Context<Self>) {
        self.bg_epoch = self.bg_epoch.wrapping_add(1);
        let epoch = self.bg_epoch;
        self.bg_handle = None;
        self.bg_image_count = 0;
        let session = cx.global_mut::<Session>();
        session.bg_connected = false;
        session.bg_exited_for_fullscreen = exit_for_fullscreen;
        let exe = session.config.bg_service_exe.trim().to_string();
        cx.notify();

        if exe.is_empty() || exit_for_fullscreen {
            self.stop_managed_bg_service();
            self.bg_layer.clear(cx);
            if exit_for_fullscreen {
                AppLogger::global().info("其他应用程序正在全屏显示，已断开 SmartBackground 并清空背景。");
            } else {
                AppLogger::global().info("未配置 SmartBackground 服务路径，主界面使用暖白底色");
            }
            return;
        }

        self.ensure_bg_service_started(&exe, cx);

        let initial_viewport = ViewportSize {
            width: self.last_viewport.0.max(1),
            height: self.last_viewport.1.max(1),
        };
        let (handle, mut rx) = {
            let runtime = Session::runtime(cx);
            let _guard = runtime.enter();
            spawn_background_client(None, initial_viewport)
        };
        if self.debug_overlay_enabled {
            handle.set_debug_overlay(true);
        }
        if self.bg_suspended {
            handle.set_suspended(true);
        }
        self.bg_handle = Some(handle);

        cx.spawn(async move |this, cx| {
            while let Some(mut event) = rx.recv().await {
                let overlay = if let BackgroundClientEvent::Frame(frame) = &mut event
                    && let Some(bytes) = frame.debug_overlay_png.take()
                {
                    cx.background_executor()
                        .spawn(async move { decode_debug_overlay(bytes) })
                        .await
                } else {
                    None
                };
                let updated = this.update(cx, |view, cx| {
                    if view.bg_epoch != epoch {
                        return false;
                    }
                    if view.apply_background_event(event, overlay, cx) && view.window_visible {
                        cx.notify();
                    }
                    true
                });
                if !matches!(updated, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    fn apply_background_event(
        &mut self,
        event: BackgroundClientEvent,
        overlay: Option<Arc<RenderImage>>,
        cx: &mut Context<Self>,
    ) -> bool {
        match event {
            BackgroundClientEvent::Connected {
                model_ready,
                image_count,
            } => {
                cx.global_mut::<Session>().bg_connected = true;
                self.bg_image_count = image_count;
                AppLogger::global().info(format!(
                    "已连接 SmartBackground 服务（图库 {} 张，AI 引擎：{}）",
                    image_count,
                    if model_ready {
                        "已就绪"
                    } else {
                        "显著性降级"
                    }
                ));
            },
            BackgroundClientEvent::Disconnected => {
                cx.global_mut::<Session>().bg_connected = false;
            },
            BackgroundClientEvent::Cleared => {
                self.bg_layer.clear(cx);
            },
            BackgroundClientEvent::Frame(frame) => {
                cx.global_mut::<Session>().bg_connected = true;
                return self.bg_layer.apply_frame(
                    frame,
                    overlay,
                    cx.background_executor().now(),
                    crate::themes::current(cx).motion.background,
                );
            },
        }
        true
    }
}
