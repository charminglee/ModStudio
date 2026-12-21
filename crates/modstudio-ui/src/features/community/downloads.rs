use std::path::Path;
use std::time::{Duration, Instant};

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Context,
    InteractiveElement as _,
    IntoElement,
    ParentElement as _,
    StatefulInteractiveElement as _,
    Styled as _,
    Window,
    div,
    px,
};
use modstudio_community::download_marks::record_download_mark;
use modstudio_community::gamebanana::download_file_streaming;
use modstudio_community::{CommunityDownloadTask, DownloadSource, DownloadTaskStatus, GameBananaFile, GameBananaMod};
use modstudio_core::cache::format_bytes;
use modstudio_core::logger::AppLogger;
use modstudio_core::paths::community_download_dir;
use modstudio_mods::ModInfo;
use modstudio_mods::repository::updates::{UpdateChoice, update_baseline, update_download};
use modstudio_mods::repository::{import_download, sanitize_directory_name};
use modstudio_ui_kit::button::{Button, ButtonSize};
use modstudio_ui_kit::motion::fade;
use modstudio_ui_kit::progress::ProgressBar;
use modstudio_ui_kit::theme::ThemeManager;
use tokio::sync::watch;
use uuid::Uuid;

use super::{CommunityEvent, CommunityPage};
use crate::ModStudioApp;
use crate::app::Session;
use crate::app::modals::ActiveModal;
use crate::app::updates::{Review, VersionDialog};
use crate::integrations::webview::InterceptedDownload;

impl ModStudioApp {
    pub(crate) fn prompt_next_download(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.modal.is_mounted() || self.drag_overlay.is_mounted() {
            return false;
        }
        let Some(page) = &self.pages.community else {
            return false;
        };
        if !page.read(cx).pending_reviews.is_empty()
            && let Some(review) = page.update(cx, |page, _| page.pending_reviews.pop_front())
        {
            self.open_modal(ActiveModal::Versions(Box::new(VersionDialog::Review(review))), cx);
            return true;
        }
        if !page.read(cx).pending_ayaka_downloads.is_empty()
            && let Some(mut dl) = page.update(cx, |page, _| page.pending_ayaka_downloads.pop_front())
        {
            let stem = Path::new(&dl.suggested_file_name)
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| dl.suggested_file_name.clone());
            let clean_name = sanitize_directory_name(&stem);
            let auto_install = Session::config(cx).gamebanana_install_after_download;
            self.open_modal_with_text(
                ActiveModal::CommunityDownload {
                    file: DownloadFile {
                        source_url:      dl.source_url.take(),
                        gamebanana_mark: None,
                        name:            dl.suggested_file_name.clone(),
                        size:            dl.size,
                        request:         DownloadRequest::AyakaMods(dl),
                    },
                    auto_install,
                },
                clean_name,
                window,
                cx,
            );
            return true;
        }
        false
    }
}

#[derive(Debug, Clone)]
pub(super) enum DownloadRequest {
    GameBanana(Box<GameBananaFile>),
    AyakaMods(InterceptedDownload),
}

#[derive(Debug, Clone)]
pub(crate) struct DownloadFile {
    pub(super) source_url:      Option<String>,
    pub(super) request:         DownloadRequest,
    pub(crate) gamebanana_mark: Option<(u64, String)>,
    pub(crate) name:            String,
    pub(crate) size:            Option<u64>,
}

enum DownloadAction {
    Import(bool),
    Update(std::sync::Arc<ModInfo>, Option<tokio::sync::oneshot::Sender<Review>>),
}

impl DownloadFile {
    pub(crate) fn version(&self) -> Option<&str> {
        match &self.request {
            DownloadRequest::GameBanana(file) => Some(file.version.trim()),
            _ => None,
        }
    }

    pub(crate) fn gamebanana(item: &GameBananaMod, file: &GameBananaFile) -> Self {
        Self {
            source_url:      Some(item.profile_url.clone()),
            request:         DownloadRequest::GameBanana(Box::new(file.clone())),
            gamebanana_mark: Some((item.id, file.id.clone())),
            name:            file.name.clone(),
            size:            Some(file.size_bytes),
        }
    }

    pub(crate) fn source(&self) -> DownloadSource {
        match self.request {
            DownloadRequest::GameBanana(_) => DownloadSource::GameBanana,
            DownloadRequest::AyakaMods(_) => DownloadSource::AyakaMods,
        }
    }

    async fn download_and_import(
        self,
        config: modstudio_core::config::AppConfigData,
        task_id: String,
        mod_name: String,
        action: DownloadAction,
        progress: watch::Sender<CommunityDownloadTask>,
    ) -> anyhow::Result<(DownloadTaskStatus, String)> {
        static DOWNLOADS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
        let updating = matches!(action, DownloadAction::Update(..));
        let _slot = if updating {
            Some(DOWNLOADS.acquire().await?)
        } else {
            None
        };
        let baseline = if let DownloadAction::Update(item, review) = &action {
            progress.send_modify(|task| task.message = "正在检查本地文件……".into());
            let target = item.clone();
            let source = config.clone();
            let hash = tokio::task::spawn_blocking(move || update_baseline(&source, &target)).await??;
            if review.is_none() && item.gamebanana.as_ref().is_none_or(|file| file.source_hash != hash) {
                return Ok((
                    DownloadTaskStatus::Skipped,
                    "已跳过，本地源文件有修改，请单独更新。".into(),
                ));
            }
            Some(hash)
        } else {
            None
        };
        let ext = Path::new(&self.name)
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .filter(|e| matches!(e.as_str(), "zip" | "rar" | "7z"))
            .unwrap_or_else(|| "zip".to_string());
        let path = community_download_dir().join(format!("{task_id}.{ext}"));
        let logger = AppLogger::global();
        logger.info(format!("开始从 {} 下载模组「{mod_name}」。", self.source().label()));
        progress.send_modify(|task| {
            task.status = DownloadTaskStatus::Downloading;
            task.message = "正在下载压缩包……".into();
        });
        let mut last = Instant::now();
        let mut received = 0;
        let mut total = self.size.filter(|&n| n > 0);
        let report = |bytes, size: Option<u64>| {
            received = bytes;
            total = size.or(total);
            if last.elapsed() >= Duration::from_millis(50) || bytes == 0 || total == Some(bytes) {
                progress.send_modify(|task| {
                    task.downloaded_bytes = bytes;
                    task.total_bytes = total;
                });
                last = Instant::now();
            }
        };
        let downloaded = match self.request {
            DownloadRequest::GameBanana(file) => download_file_streaming(&file.download_url, &path, report)
                .await
                .map(|_| Some(file)),
            DownloadRequest::AyakaMods(download) => download.save(&path, report).await.map(|_| None),
        }
        .map_err(|err| anyhow::anyhow!("下载失败：{err:#}"))?;
        progress.send_modify(|task| {
            task.status = DownloadTaskStatus::Importing;
            task.message = if updating {
                "正在校验文件并准备更新……"
            } else {
                "下载完成，正在解压并导入模组库……"
            }
            .into();
            task.downloaded_bytes = received;
            task.total_bytes = total;
        });
        let marks_dir = config.game.data_dir();
        let archive = path.clone();
        let mod_id = self.gamebanana_mark.as_ref().map(|(id, _)| *id);
        let (mut status, mut message) = tokio::task::spawn_blocking(move || {
            let verify = || {
                mod_id
                    .zip(downloaded)
                    .map(|(id, file)| file.verify_archive(id, &archive))
                    .transpose()
            };
            let auto_install = match action {
                DownloadAction::Import(install) => install,
                DownloadAction::Update(item, review) => {
                    let mut skipped = "已取消更新。".to_owned();
                    let result = verify().and_then(|release| {
                        let release = release.ok_or_else(|| anyhow::anyhow!("缺少 GameBanana 文件信息。"))?;
                        let before = baseline
                            .as_deref()
                            .ok_or_else(|| anyhow::anyhow!("缺少本地文件校验记录。"))?;
                        update_download(&config, &item, &archive, before, release, |warning| {
                            let Some(review) = review else {
                                skipped = format!("已跳过，请单独更新。{warning}");
                                return UpdateChoice::Skip;
                            };
                            progress.send_modify(|task| task.message = "等待确认本地修改……".into());
                            let (result, choice) = std::sync::mpsc::channel();
                            if review
                                .send(Review {
                                    name: item.name.clone(),
                                    warning,
                                    result,
                                })
                                .is_err()
                            {
                                return UpdateChoice::Skip;
                            }
                            choice.recv().unwrap_or(UpdateChoice::Skip)
                        })
                    });
                    if let Err(err) = std::fs::remove_file(&archive) {
                        AppLogger::global().warning(format!("清理更新压缩包失败：{}，{err}", archive.display()));
                    }
                    return match result? {
                        Some(message) => Ok((DownloadTaskStatus::Completed, message)),
                        None => Ok((DownloadTaskStatus::Skipped, skipped)),
                    };
                },
            };
            let release = verify()?;
            let (item, install) = import_download(
                &config,
                &archive,
                &mod_name,
                self.source_url,
                release,
                auto_install,
                || {
                    progress.send_modify(|task| {
                        task.status = DownloadTaskStatus::Installing;
                        task.message = "正在自动安装……".into();
                    });
                },
            )?;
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
                    message.push_str(&format!("，自动安装失败：{}。可在模组库重试安装。", result.message));
                }
            }
            Ok::<_, anyhow::Error>((status, message))
        })
        .await?
        .map_err(|err| {
            if updating {
                anyhow::anyhow!("更新失败：{err:#}")
            } else {
                anyhow::anyhow!("导入失败：{err:#}，下载文件保留在 {}", path.display())
            }
        })?;
        if status == DownloadTaskStatus::Completed
            && let Some((id, file)) = self.gamebanana_mark
            && let Err(error) = tokio::task::spawn_blocking(move || record_download_mark(&marks_dir, id, &file))
                .await
                .map_err(anyhow::Error::from)
                .and_then(|r| r)
        {
            status = DownloadTaskStatus::Partial;
            message.push_str(&format!("，保存下载标记失败：{error:#}"));
        }
        Ok((status, message))
    }
}

impl CommunityPage {
    pub(crate) fn start_community_download(
        &mut self,
        file: DownloadFile,
        mod_name: String,
        auto_install: bool,
        cx: &mut Context<Self>,
    ) {
        self.enqueue_download(file, mod_name, DownloadAction::Import(auto_install), cx);
    }

    pub(crate) fn start_mod_update(&mut self, item: ModInfo, file: DownloadFile, batch: bool, cx: &mut Context<Self>) {
        if self.download_tasks.iter().any(|task| {
            task.mod_name == item.name
                && matches!(
                    task.status,
                    DownloadTaskStatus::Queued
                        | DownloadTaskStatus::Downloading
                        | DownloadTaskStatus::Importing
                        | DownloadTaskStatus::Installing
                )
        }) {
            self.open_drawer(cx.background_executor().now());
            cx.notify();
            return;
        }
        let review = (!batch).then(|| {
            let (send, receive) = tokio::sync::oneshot::channel();
            cx.spawn(async move |page, cx| {
                if let Ok(review) = receive.await {
                    let _ = page.update(cx, |page, cx| {
                        page.pending_reviews.push_back(review);
                        cx.emit(CommunityEvent::PendingDownload);
                    });
                }
            })
            .detach();
            send
        });
        self.enqueue_download(
            file,
            item.name.clone(),
            DownloadAction::Update(std::sync::Arc::new(item), review),
            cx,
        );
    }

    fn enqueue_download(
        &mut self,
        file: DownloadFile,
        mod_name: String,
        action: DownloadAction,
        cx: &mut Context<Self>,
    ) {
        let config = Session::config(cx).clone();
        if !config.library_ready() {
            AppLogger::global().warning("当前游戏还未配置模组目录或安装规则。");
            return;
        }
        let id = Uuid::new_v4().to_string();
        let mod_name = sanitize_directory_name(&mod_name);
        let task = CommunityDownloadTask {
            id: id.clone(),
            source: file.source(),
            mod_name: mod_name.clone(),
            file_name: file.name.clone(),
            downloaded_bytes: 0,
            total_bytes: file.size.filter(|&n| n > 0),
            status: DownloadTaskStatus::Queued,
            message: "正在准备下载……".to_string(),
        };
        let (progress, mut updates) = watch::channel(task.clone());
        self.download_tasks.insert(0, task);
        self.open_drawer(cx.background_executor().now());
        cx.notify();

        let retry = matches!(action, DownloadAction::Update(..)).then(|| file.clone());
        let mark = file.gamebanana_mark.clone();
        let work = Session::runtime(cx).spawn(file.download_and_import(config, id.clone(), mod_name, action, progress));
        cx.spawn(async move |page, cx| {
            while updates.changed().await.is_ok() {
                let snapshot = updates.borrow_and_update().clone();
                let _ = page.update(cx, |page, cx| {
                    if let Some(task) = page.download_tasks.iter_mut().find(|task| task.id == id) {
                        *task = snapshot;
                        if page.is_drawer_mounted() {
                            cx.notify();
                        }
                    }
                });
            }
            let (status, message) = work
                .await
                .map_err(anyhow::Error::from)
                .and_then(|r| r)
                .unwrap_or_else(|error| (DownloadTaskStatus::Failed, format!("{error:#}")));
            let logger = AppLogger::global();
            match status {
                DownloadTaskStatus::Failed => logger.error(&message),
                DownloadTaskStatus::Partial => logger.warning(&message),
                _ => logger.info(&message),
            }
            let _ = page.update(cx, |page, cx| {
                if let Some(task) = page.download_tasks.iter_mut().find(|task| task.id == id) {
                    task.status = status;
                    task.message = message;
                }
                if status == DownloadTaskStatus::Completed
                    && let Some((id, file)) = mark
                {
                    page.download_marks.insert(id, file);
                }
                if matches!(status, DownloadTaskStatus::Failed | DownloadTaskStatus::Skipped) {
                    if let Some(file) = retry {
                        page.retry_updates.insert(id, file);
                    }
                } else {
                    cx.emit(CommunityEvent::Imported);
                }
                if page.visible.is_some() || page.is_drawer_mounted() {
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

pub fn render_download_drawer(
    app: &CommunityPage,
    cx: &mut Context<CommunityPage>,
) -> Option<impl IntoElement + use<>> {
    let theme = ThemeManager::current(cx);
    let ty = theme.typography;
    let d = theme.dimensions;
    let colors = theme.colors;
    let now = app.frame_now;
    let frame = app.drawer_presence.sample(now)?;
    let interactive = !frame.exiting;
    let progress = fade(frame.progress);
    let slide_offset = (1.0 - progress) * 440.0;
    let overlay_bg = colors.drawer_overlay.opacity(progress);

    let tasks = &app.download_tasks;
    let is_finished = |t: &CommunityDownloadTask| {
        matches!(
            t.status,
            DownloadTaskStatus::Completed
                | DownloadTaskStatus::Partial
                | DownloadTaskStatus::Skipped
                | DownloadTaskStatus::Failed
        )
    };
    let clear_done = Button::new("drawer-clear-done")
        .size(ButtonSize::Small)
        .label("清理已完成")
        .disabled(!interactive || !tasks.iter().any(is_finished))
        .on_click(cx.listener(move |this, _, _, cx| {
            this.download_tasks.retain(|t| !is_finished(t));
            this.retry_updates.clear();
            cx.notify();
        }));
    let close_drawer = Button::new("drawer-close")
        .size(ButtonSize::Small)
        .label("收起")
        .disabled(!interactive)
        .on_click(cx.listener(|this, _, _, cx| {
            this.close_drawer(cx.background_executor().now());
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
                    .rounded(d.control_radius)
                    .bg(colors.canvas)
                    .text_color(colors.text)
                    .flex_shrink_0()
                    .border(d.border)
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
                                    .font_weight(ty.semibold)
                                    .truncate()
                                    .child(format!("【{}】{}", task.source.label(), task.mod_name)),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(ty.semibold)
                                    .flex_shrink_0()
                                    .text_color(badge_color)
                                    .child(task.status.label()),
                            )
                            .when_some(app.retry_updates.get(&task.id), |row, file| {
                                let file = file.clone();
                                let name = task.mod_name.clone();
                                row.child(
                                    Button::new(format!("retry-update-{}", task.id))
                                        .size(ButtonSize::Small)
                                        .label("重试")
                                        .disabled(!interactive)
                                        .on_click(cx.listener(move |_, _, _, cx| {
                                            cx.emit(CommunityEvent::Updates(crate::app::updates::UpdateAction::Retry(
                                                name.clone(),
                                                file.clone(),
                                            )));
                                        })),
                                )
                            }),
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
                            ProgressBar::new(
                                format!("download-progress-{}", task.id),
                                task.file_name.clone(),
                            )
                            .value(value),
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
                            this.close_drawer(cx.background_executor().now());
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
                    .border_l(d.border * 3.)
                    .border_color(colors.inverse_border)
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .px(px(28.0))
                            .pt(px(56.0))
                            .pb(px(22.0))
                            .bg(colors.inverse_header)
                            .border_b(d.border)
                            .border_color(colors.inverse_rule)
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(ty.article_heading)
                                    .font_weight(ty.extrabold)
                                    .text_color(colors.canvas)
                                    .child("下载列表"),
                            )
                            .child(div().flex().gap_2().child(clear_done).child(close_drawer)),
                    )
                    .child(list),
            ),
    )
}
