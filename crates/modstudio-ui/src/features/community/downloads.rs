use super::{CommunityEvent, CommunityPage};
use crate::ModStudioApp;
use crate::app::{Session, modals::ActiveModal};
use crate::motion::clamp_opacity;
use gpui::component::StyledExt as _;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use modstudio_community::download_marks::record_download_mark;
use modstudio_community::gamebanana::download_file_streaming;
use modstudio_community::{CommunityDownloadTask, DownloadSource, DownloadTaskStatus};
use modstudio_core::cache::format_bytes;
use modstudio_core::logger::AppLogger;
use modstudio_core::paths::community_download_dir;
use modstudio_mods::repository::{import_download, sanitize_directory_name};
use modstudio_ui_kit::{
    button::{Button, ButtonSize},
    theme::ThemeManager,
};
use std::path::Path;
use std::time::Instant;
use tokio::sync::mpsc;
use uuid::Uuid;

impl ModStudioApp {
    pub(crate) fn prompt_next_download(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.modal.is_mounted()
            && !self.drag_overlay.is_mounted()
            && let Some(page) = &self.pages.community
            && !page.read(cx).pending_ayaka_downloads.is_empty()
            && let Some(dl) = page.update(cx, |page, _| page.pending_ayaka_downloads.pop_front())
        {
            let stem = Path::new(&dl.suggested_file_name)
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| dl.suggested_file_name.clone());
            let clean_name = sanitize_directory_name(&stem);
            let auto_install = Session::config(cx).gamebanana_install_after_download;
            self.open_modal_with_text(
                ActiveModal::CommunityDownload {
                    source: DownloadSource::AyakaMods,
                    mod_id: None,
                    file_id: None,
                    file_name: dl.suggested_file_name,
                    download_url: dl.url,
                    size_bytes: None,
                    auto_install,
                },
                clean_name,
                window,
                cx,
            );
        }
    }
}
impl CommunityPage {
    /// 启动统一社区下载 → 导入 → 可选独占安装流水线（GameBanana 与 AyakaMods 共用）。
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn start_community_download(
        &mut self,
        source: DownloadSource,
        mod_id: Option<u64>,
        file_id: Option<String>,
        mod_name: String,
        file_name: String,
        download_url: String,
        size_bytes: Option<u64>,
        auto_install: bool,
        cx: &mut Context<Self>,
    ) {
        let task_id = Uuid::new_v4().to_string();
        let clean_name = sanitize_directory_name(&mod_name);
        let task = CommunityDownloadTask {
            id: task_id.clone(),
            source,
            mod_name: clean_name.clone(),
            file_name: file_name.clone(),
            downloaded_bytes: 0,
            total_bytes: size_bytes.filter(|&n| n > 0),
            status: DownloadTaskStatus::Queued,
            message: "正在准备下载……".to_string(),
        };
        self.download_tasks.insert(0, task);
        self.open_drawer(Instant::now(), self.reduced_motion);
        cx.notify();

        let ext = Path::new(&file_name)
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .filter(|e| matches!(e.as_str(), "zip" | "rar" | "7z"))
            .unwrap_or_else(|| "zip".to_string());
        let staging_dir = match community_download_dir() {
            Ok(dir) => dir,
            Err(error) => {
                if let Some(task) = self.download_tasks.first_mut() {
                    task.status = DownloadTaskStatus::Failed;
                    task.message = error.to_string();
                }
                return;
            }
        };
        let download_path = staging_dir.join(format!("{task_id}.{ext}"));

        let runtime = Session::runtime(cx);
        let (tx, mut rx) =
            mpsc::unbounded_channel::<(DownloadTaskStatus, u64, Option<u64>, String, bool)>();

        let id_for_ui = task_id.clone();
        let name_for_log = clean_name.clone();
        let mark_info = if source == DownloadSource::GameBanana {
            mod_id.zip(file_id)
        } else {
            None
        };
        let mark_info_for_ui = mark_info.clone();

        runtime.spawn(async move {
            let _ = tx.send((
                DownloadTaskStatus::Downloading,
                0,
                size_bytes,
                "正在下载压缩包……".to_string(),
                false,
            ));

            let dl_res = download_file_streaming(&download_url, &download_path, |got, total| {
                let _ = tx.send((
                    DownloadTaskStatus::Downloading,
                    got,
                    total.or(size_bytes),
                    "正在下载压缩包……".to_string(),
                    false,
                ));
            })
            .await;

            if let Err(error) = dl_res {
                let msg = format!("下载失败：{error:#}");
                AppLogger::global().error(format!("[{}] {name_for_log} {msg}", source.label()));
                let _ = tx.send((DownloadTaskStatus::Failed, 0, size_bytes, msg, false));
                return;
            }

            let _ = tx.send((
                DownloadTaskStatus::Importing,
                size_bytes.unwrap_or(0),
                size_bytes,
                "下载完成，正在解压并导入模组库……".to_string(),
                false,
            ));

            let path = download_path.clone();
            let progress = tx.clone();
            let imported = tokio::task::spawn_blocking(move || {
                import_download(&path, &clean_name, auto_install, || {
                    let _ = progress.send((
                        DownloadTaskStatus::Installing,
                        size_bytes.unwrap_or(0),
                        size_bytes,
                        "正在自动安装……".into(),
                        false,
                    ));
                })
            })
            .await
            .map_err(anyhow::Error::from)
            .and_then(|r| r);
            let (item, install) = match imported {
                Ok(r) => r,
                Err(error) => {
                    let msg = format!(
                        "导入失败：{error:#}，下载文件保留在 {}",
                        download_path.display()
                    );
                    AppLogger::global().error(&msg);
                    let _ = tx.send((
                        DownloadTaskStatus::Failed,
                        size_bytes.unwrap_or(0),
                        size_bytes,
                        msg,
                        false,
                    ));
                    return;
                }
            };
            let mut message = format!("已导入 {}", item.name);
            let mut status = DownloadTaskStatus::Completed;
            if let Some(warning) = item.warning {
                message.push_str(&format!("，{warning}"));
                status = DownloadTaskStatus::Partial;
            }
            if let Some(result) = install {
                if result.success {
                    message.push_str("，已自动安装");
                } else {
                    status = DownloadTaskStatus::Partial;
                    message.push_str(&format!(
                        "，自动安装失败：{}。可在模组库重试安装。",
                        result.message
                    ));
                }
            }
            let mark_recorded = if matches!(status, DownloadTaskStatus::Completed)
                && let Some((mid, fid)) = mark_info
            {
                tokio::task::spawn_blocking(move || record_download_mark(mid, &fid))
                    .await
                    .ok()
                    .and_then(Result::ok)
                    .is_some()
            } else {
                false
            };
            if matches!(status, DownloadTaskStatus::Partial) {
                AppLogger::global().warning(&message);
            } else {
                AppLogger::global().info(&message);
            }
            let _ = tx.send((
                status,
                size_bytes.unwrap_or(0),
                size_bytes,
                message,
                mark_recorded,
            ));
        });

        cx.spawn(async move |this, cx| {
            while let Some((status, downloaded, total, message, mark_recorded)) = rx.recv().await {
                let finished = matches!(
                    status,
                    DownloadTaskStatus::Completed
                        | DownloadTaskStatus::Partial
                        | DownloadTaskStatus::Failed
                );
                let _ = this.update(cx, |view, cx| {
                    if let Some(item) = view.download_tasks.iter_mut().find(|t| t.id == id_for_ui) {
                        item.status = status;
                        item.downloaded_bytes = downloaded;
                        if total.is_some() {
                            item.total_bytes = total;
                        }
                        item.message = message;
                    }
                    if mark_recorded && let Some((mid, fid)) = &mark_info_for_ui {
                        view.download_marks.insert(*mid, fid.clone());
                    }
                    if finished {
                        cx.emit(CommunityEvent::Imported);
                    }
                    if view.visible.is_some() && view.is_drawer_mounted() {
                        cx.notify();
                    }
                });
                if finished {
                    break;
                }
            }
        })
        .detach();
    }
}
pub fn render_download_drawer(
    app: &CommunityPage,
    cx: &mut Context<CommunityPage>,
) -> Option<impl IntoElement + use<>> {
    let colors = ThemeManager::current(cx).colors;
    let now = app.frame_now;
    let reduced = app.reduced_motion;
    let frame = app.drawer_presence.sample(now, reduced)?;
    let interactive = !frame.exiting;
    let progress = clamp_opacity(frame.progress);
    let slide_offset = if reduced {
        0.0
    } else {
        (1.0 - progress) * 440.0
    };
    let overlay_bg = colors.drawer_overlay.opacity(progress);

    let tasks = &app.download_tasks;
    let is_finished = |t: &CommunityDownloadTask| {
        matches!(
            t.status,
            DownloadTaskStatus::Completed
                | DownloadTaskStatus::Partial
                | DownloadTaskStatus::Failed
        )
    };
    let clear_done = Button::new("drawer-clear-done")
        .size(ButtonSize::Small)
        .label("清理已完成")
        .disabled(!interactive || !tasks.iter().any(is_finished))
        .on_click(cx.listener(move |this, _, _, cx| {
            this.download_tasks.retain(|t| !is_finished(t));
            cx.notify();
        }));
    let close_drawer = Button::new("drawer-close")
        .size(ButtonSize::Small)
        .label("收起")
        .disabled(!interactive)
        .on_click(cx.listener(|this, _, _, cx| {
            this.close_drawer(Instant::now(), this.reduced_motion);
            cx.notify();
        }));

    let mut list = div()
        .id("download-drawer-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .p_3()
        .flex()
        .flex_col()
        .gap_2();

    if tasks.is_empty() {
        list = list.child(
            div()
                .p_3()
                .text_xs()
                .text_color(colors.inverse_text_muted)
                .child("暂无社区下载任务。在 GameBanana 点击文件或在 AyakaMods 点击下载即可接管。"),
        );
    } else {
        for task in tasks {
            let downloading = task.status == DownloadTaskStatus::Downloading;
            let ratio = task
                .total_bytes
                .filter(|n| downloading && *n > 0)
                .map(|n| (task.downloaded_bytes as f32 / n as f32).clamp(0., 1.));
            let progress_text = match task.total_bytes {
                Some(total) if downloading && total > 0 => {
                    let pct = ((task.downloaded_bytes as u128 * 100) / total as u128).min(100);
                    format!(
                        "{} ／ {}（{pct}％）",
                        format_bytes(task.downloaded_bytes),
                        format_bytes(total)
                    )
                }
                _ if downloading && task.downloaded_bytes > 0 => {
                    format_bytes(task.downloaded_bytes)
                }
                _ => String::new(),
            };
            let badge_color = match task.status {
                DownloadTaskStatus::Completed => colors.success,
                DownloadTaskStatus::Failed => colors.accent,
                _ => colors.warning,
            };
            list = list.child(
                div()
                    .p_3()
                    .rounded(px(6.0))
                    .bg(colors.canvas)
                    .text_color(colors.text)
                    .flex_shrink_0()
                    .border_1()
                    .border_color(colors.rule)
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_xs()
                                    .font_semibold()
                                    .truncate()
                                    .child(format!("【{}】{}", task.source.label(), task.mod_name)),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_semibold()
                                    .flex_shrink_0()
                                    .text_color(badge_color)
                                    .child(task.status.label()),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(colors.text_muted)
                            .truncate()
                            .child(task.file_name.clone()),
                    )
                    .when_some(ratio, |el, value| {
                        el.child(
                            div()
                                .w_full()
                                .h(px(4.))
                                .rounded(px(2.))
                                .bg(colors.rule)
                                .child(
                                    div()
                                        .h_full()
                                        .w(gpui::relative(value))
                                        .rounded(px(2.))
                                        .bg(colors.accent),
                                ),
                        )
                    })
                    .child(div().text_xs().text_color(colors.text_muted).child(
                        if progress_text.is_empty() {
                            task.message.clone()
                        } else {
                            format!("{} · {progress_text}", task.message)
                        },
                    )),
            );
        }
    }

    Some(
        div()
            .absolute()
            .inset_0()
            .overflow_hidden()
            .flex()
            .child(
                div()
                    .id("dl-drawer-backdrop")
                    .flex_1()
                    .h_full()
                    .bg(overlay_bg)
                    .when(interactive, |b| {
                        b.on_click(cx.listener(|this, _, _, cx| {
                            this.close_drawer(Instant::now(), this.reduced_motion);
                            cx.notify();
                        }))
                    }),
            )
            .child(
                div()
                    .w(px(440.0))
                    .h_full()
                    .mr(px(-slide_offset))
                    .flex_shrink_0()
                    .bg(colors.inverse_panel)
                    .text_color(colors.canvas)
                    .border_l(px(3.0))
                    .border_color(colors.inverse_border)
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .px(px(28.0))
                            .pt(px(56.0))
                            .pb(px(22.0))
                            .bg(colors.inverse_header)
                            .border_b_1()
                            .border_color(colors.inverse_rule)
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(22.0))
                                    .font_extrabold()
                                    .text_color(colors.canvas)
                                    .child("下载列表"),
                            )
                            .child(div().flex().gap_2().child(clear_done).child(close_drawer)),
                    )
                    .child(list),
            ),
    )
}
