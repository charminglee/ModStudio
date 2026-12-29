use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use modstudio_core::logger::AppLogger;
use nyui::gpui;
use tokio::sync::mpsc;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_PAUSED, COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED,
    COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED, ICoreWebView2, ICoreWebView2_4, ICoreWebView2DownloadOperation,
    ICoreWebView2DownloadStartingEventArgs,
};
use webview2_com::{
    BytesReceivedChangedEventHandler, DownloadStartingEventHandler, StateChangedEventHandler,
    take_pwstr,
};
use windows::core::{HSTRING, Interface as _, PWSTR};
use wry::WebViewExtWindows as _;

#[derive(Debug, Clone)]
pub(crate) struct InterceptedDownload {
    pub source_url: Option<String>,
    pub suggested_file_name: String,
    pub size: Option<u64>,
    pub start: mpsc::UnboundedSender<DownloadTarget>,
}

pub(crate) struct DownloadTarget {
    path: PathBuf,
    updates: mpsc::UnboundedSender<Result<DownloadUpdate>>,
}

enum DownloadUpdate {
    Progress(u64),
    Complete(u64),
}

impl InterceptedDownload {
    pub async fn save(self, path: &Path, mut progress: impl FnMut(u64, Option<u64>)) -> Result<()> {
        let (updates, mut rx) = mpsc::unbounded_channel();
        self.start
            .send(DownloadTarget {
                path: path.to_owned(),
                updates,
            })
            .map_err(|_| anyhow::anyhow!("网页下载请求已失效。"))?;
        while let Some(update) = rx.recv().await {
            match update? {
                DownloadUpdate::Progress(bytes) => progress(bytes, self.size),
                DownloadUpdate::Complete(bytes) => {
                    let length = std::fs::metadata(path).context("读取下载文件失败。")?.len();
                    if length != bytes || self.size.is_some_and(|size| length != size) {
                        bail!("下载文件长度与预期不符。");
                    }
                    progress(length, self.size);
                    return Ok(());
                }
            }
        }
        bail!("网页下载已中断。")
    }
}

pub(super) fn intercept(
    raw: &wry::WebView,
    queue: mpsc::UnboundedSender<InterceptedDownload>,
    executor: gpui::ForegroundExecutor,
) -> Result<()> {
    let page: ICoreWebView2_4 = raw.webview().cast()?;
    let handler = DownloadStartingEventHandler::create(Box::new(move |sender, args| {
        if let Some(args) = args
            && let Err(error) = defer(&args, &queue, &executor, sender.as_ref())
        {
            unsafe { args.SetCancel(true)? };
            AppLogger::global().warning(format!("已取消 AyakaMods 下载：{error:#}"));
        }
        Ok(())
    }));
    unsafe { page.add_DownloadStarting(&handler, &mut 0)? };
    Ok(())
}

fn defer(
    args: &ICoreWebView2DownloadStartingEventArgs,
    queue: &mpsc::UnboundedSender<InterceptedDownload>,
    executor: &gpui::ForegroundExecutor,
    sender: Option<&ICoreWebView2>,
) -> Result<()> {
    let mut path = PWSTR::null();
    unsafe { args.ResultFilePath(&mut path)? };
    let path = PathBuf::from(take_pwstr(path));
    let name = path
        .file_name()
        .context("缺少文件名。")?
        .to_string_lossy()
        .into_owned();
    let ext = path.extension().unwrap_or_default().to_ascii_lowercase();
    if !matches!(ext.to_str(), Some("zip" | "rar" | "7z")) {
        bail!("文件格式不受支持：{name}");
    }

    let op = unsafe { args.DownloadOperation()? };
    let mut uri = PWSTR::null();
    let source_url = unsafe { op.Uri(&mut uri) }
        .ok()
        .and_then(|_| super::ayakamods_mod_url(&take_pwstr(uri)))
        .or_else(|| {
            let mut source = PWSTR::null();
            unsafe { sender?.Source(&mut source) }.ok()?;
            super::ayakamods_mod_url(&take_pwstr(source))
        });
    let mut total = 0;
    unsafe {
        op.TotalBytesToReceive(&mut total)?;
        args.SetHandled(true)?;
        op.Pause()?;
    }
    let (start, mut pending) = mpsc::unbounded_channel();
    let download = InterceptedDownload {
        source_url,
        suggested_file_name: name.clone(),
        size: (total > 0).then_some(total as u64),
        start,
    };
    let deferral = unsafe { args.GetDeferral()? };
    let args = args.clone();
    // 原生下载和登录会话留在界面线程。关闭确认框会释放最后一个发送端。
    executor
        .spawn(async move {
            let Some(target) = pending.recv().await else {
                unsafe {
                    let _ = args.SetCancel(true);
                    let _ = deferral.Complete();
                }
                return;
            };
            let path = HSTRING::from(target.path.as_os_str());
            let set_path = unsafe { args.SetResultFilePath(&path) };
            if set_path.is_err() {
                unsafe {
                    let _ = args.SetCancel(true);
                }
            }
            let completed = unsafe { deferral.Complete() };
            let result = set_path.and(completed).and_then(|_| target.resume(&op));
            if let Err(error) = result {
                unsafe {
                    let _ = op.Cancel();
                }
                let _ = target.updates.send(Err(error.into()));
            }
        })
        .detach();
    if queue.send(download).is_ok() {
        AppLogger::global().info(format!("已拦截 AyakaMods 模组下载：{name}"));
    } else {
        AppLogger::global().warning("下载队列已关闭，本次请求已取消。");
    }
    Ok(())
}

impl DownloadTarget {
    fn resume(&self, op: &ICoreWebView2DownloadOperation) -> windows::core::Result<()> {
        let updates = self.updates.clone();
        let report = move |op: Option<ICoreWebView2DownloadOperation>, _| {
            if let Some(op) = op {
                let _ = updates.send(download_update(&op));
            }
            Ok(())
        };
        unsafe {
            op.add_BytesReceivedChanged(
                &BytesReceivedChangedEventHandler::create(Box::new(report.clone())),
                &mut 0,
            )?;
            op.add_StateChanged(&StateChangedEventHandler::create(Box::new(report)), &mut 0)?;
            op.Resume()?;
        }
        let _ = self.updates.send(download_update(op));
        Ok(())
    }
}

fn download_update(op: &ICoreWebView2DownloadOperation) -> Result<DownloadUpdate> {
    let mut state = Default::default();
    let mut received = 0;
    unsafe {
        op.State(&mut state)?;
        op.BytesReceived(&mut received)?;
    }
    if state == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED {
        return Ok(DownloadUpdate::Complete(received.try_into()?));
    }
    if state == COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED {
        let mut reason = Default::default();
        unsafe { op.InterruptReason(&mut reason)? };
        if reason != COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_PAUSED {
            bail!("网页下载已中断，原因代码为 {}。", reason.0);
        }
    }
    Ok(DownloadUpdate::Progress(received.max(0) as u64))
}
