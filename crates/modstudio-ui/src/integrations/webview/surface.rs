use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context as _, Result, anyhow};
use gpui_webview::WebView;
use nyui::gpui::{
    self,
    App,
    Context,
    Entity,
    IntoElement,
    ObjectFit,
    Render,
    RenderImage,
    Styled as _,
    StyledImage as _,
    Task,
    Window,
    img,
};
use tokio::sync::oneshot;
use tracing::warn;
use webview2_com::CapturePreviewCompletedHandler;
use webview2_com::Microsoft::Web::WebView2::Win32::{COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_JPEG, ICoreWebView2};
use windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows::Win32::UI::Shell::{IStream_Read, IStream_Reset, IStream_Size, SHCreateMemStream};
use wry::WebViewExtWindows as _;

use crate::assets::decode_render_image;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WebViewVisibility {
    Visible,
    Covered,
    Hidden,
}

pub(crate) struct WebViewSurface {
    pub(super) webview: Entity<WebView>,
    visibility: WebViewVisibility,
    capture: Option<Task<()>>,
    frame: Option<Arc<RenderImage>>,
}

impl WebViewSurface {
    pub(super) fn new(webview: Entity<WebView>, cx: &mut Context<Self>) -> Self {
        cx.on_release(Self::clear_frame).detach();
        Self {
            webview,
            visibility: WebViewVisibility::Visible,
            capture: None,
            frame: None,
        }
    }

    fn clear_frame(&mut self, cx: &mut App) {
        self.capture = None;
        if let Some(image) = self.frame.take() {
            cx.drop_image(image, None);
        }
    }

    pub(crate) fn sync(entity: &Entity<Self>, visibility: WebViewVisibility, cx: &mut App) {
        if entity.read(cx).visibility == visibility {
            return;
        }
        entity.update(cx, |surface, cx| {
            surface.clear_frame(cx);
            surface.visibility = visibility;
            let webview = surface.webview.read(cx);
            let raw = webview.raw();
            if visibility == WebViewVisibility::Covered && webview.visible() {
                // WebView2 隐藏后可能不再回调截帧，先禁用子窗口输入，等画面就绪再隐藏。
                let _ = raw.focus_parent();
                unsafe {
                    let _ = EnableWindow(raw.hwnd(), false);
                }
                let page = raw.webview();
                surface.capture = Some(cx.spawn(async move |this, cx| {
                    let result = capture_frame(page, cx.background_executor()).await;
                    let _ = this.update(cx, |surface, cx| {
                        match result {
                            Ok(image) => surface.frame = Some(image),
                            Err(error) => {
                                warn!("截取 WebView2 画面失败：{error:#}");
                                surface.set_visible(false, cx);
                            },
                        }
                        cx.notify();
                    });
                }));
            } else {
                unsafe {
                    let _ = EnableWindow(raw.hwnd(), true);
                }
                surface.set_visible(visibility == WebViewVisibility::Visible, cx);
            }
            cx.notify();
        });
    }
}

impl Render for WebViewSurface {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(frame) = &self.frame else {
            return self.webview.clone().into_any_element();
        };
        if self.webview.read(cx).visible() {
            // 等预览帧绘制完成再撤下原生窗口，避免露出一帧容器底色。
            cx.on_next_frame(window, |surface, _, cx| {
                if surface.frame.is_some() {
                    surface.set_visible(false, cx);
                }
            });
        }
        img(frame.clone())
            .size_full()
            .object_fit(ObjectFit::Fill)
            .into_any_element()
    }
}

async fn capture_frame(page: ICoreWebView2, executor: &gpui::BackgroundExecutor) -> Result<Arc<RenderImage>> {
    let stream = unsafe { SHCreateMemStream(None) }.context("创建网页预览内存流失败。")?;
    let (tx, rx) = oneshot::channel();
    let done = CapturePreviewCompletedHandler::create(Box::new(move |result| {
        let _ = tx.send(result);
        Ok(())
    }));
    unsafe { page.CapturePreview(COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_JPEG, &stream, &done)? };
    tokio::select! {
        result = rx => result??,
        _ = executor.timer(Duration::from_millis(500)) => return Err(anyhow!("截取网页画面超时。")),
    }
    let size = u32::try_from(unsafe { IStream_Size(&stream)? })?;
    let mut bytes = vec![0; size as usize];
    unsafe {
        IStream_Reset(&stream)?;
        IStream_Read(&stream, bytes.as_mut_ptr().cast(), size)?;
    }
    executor
        .spawn(async move { decode_render_image(&bytes) })
        .await
        .context("解码网页画面失败。")
}
