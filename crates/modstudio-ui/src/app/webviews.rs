use super::{AppPage, ModStudioApp};
use crate::integrations::webview::{HostedWebView, WebViewSlot};
use gpui::{App, Context, Window};
use modstudio_core::logger::AppLogger;
use tracing::warn;

#[derive(Clone, Copy, PartialEq, Eq)]
enum WebViewTarget {
    Ayaka,
    Model,
}

impl ModStudioApp {
    fn webview_target(&self, cx: &App) -> Option<WebViewTarget> {
        if self.game_picker.is_mounted()
            || self.modal.is_mounted()
            || self.drag_overlay.is_mounted()
        {
            return None;
        }
        match self.visible_page()? {
            AppPage::AyakaMods
                if !self
                    .pages
                    .community
                    .as_ref()
                    .is_some_and(|p| p.read(cx).is_drawer_mounted()) =>
            {
                Some(WebViewTarget::Ayaka)
            }
            AppPage::Workbench
                if self
                    .pages
                    .workbench
                    .as_ref()
                    .is_some_and(|p| p.read(cx).should_show_model_webview()) =>
            {
                Some(WebViewTarget::Model)
            }
            _ => None,
        }
    }

    pub(crate) fn sync_webview_airspace(&self, cx: &App) {
        let target = self.webview_target(cx);
        if let Some(host) = self.ayakamods_webview.ready() {
            host.sync_visibility(target == Some(WebViewTarget::Ayaka), cx);
        }
        if let Some(host) = self
            .pages
            .workbench
            .as_ref()
            .and_then(|p| p.read(cx).model_webview.ready())
        {
            host.sync_visibility(target == Some(WebViewTarget::Model), cx);
        }
    }

    pub(crate) fn ensure_active_webview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = self.webview_target(cx) else {
            return;
        };
        let prepared = match target {
            WebViewTarget::Ayaka => {
                if self.webview_building
                    || !matches!(self.ayakamods_webview, WebViewSlot::Empty)
                    || std::env::var("MODSTUDIO_SMOKE_OFFLINE").is_ok()
                {
                    return;
                }
                let tx = self
                    .community_page(window, cx)
                    .read(cx)
                    .ayaka_download_tx
                    .clone();
                let Some(url) = super::Session::config(cx).game.ayakamods_url.clone() else {
                    return;
                };
                HostedWebView::prepare_ayakamods(window, cx, url, tx)
            }
            WebViewTarget::Model => {
                let Some(page) = &self.pages.workbench else {
                    return;
                };
                match &page.read(cx).model_webview {
                    WebViewSlot::Ready(_) => {
                        page.update(cx, |page, cx| {
                            if let Some((name, bytes)) = page.assets.take_pending_glb()
                                && let Some(host) = page.model_webview.ready()
                            {
                                host.load_glb_bytes(&name, bytes, cx);
                            }
                        });
                        return;
                    }
                    WebViewSlot::Failed(_) => return,
                    WebViewSlot::Empty if self.webview_building => return,
                    WebViewSlot::Empty => HostedWebView::prepare_offline_model_viewer(window, cx),
                }
            }
        };
        let pending = match prepared {
            Ok(pending) => pending,
            Err(error) => {
                self.webview_failed(target, error, cx);
                return;
            }
        };
        self.webview_building = true;
        let weak = cx.weak_entity();
        // WebView2 创建时会运行嵌套消息循环。只在 GPUI 已释放窗口与应用借用时创建，每次限一个。
        window
            .spawn(cx, async move |cx| {
                let current = cx.update(|_, cx| {
                    weak.update(cx, |app, cx| {
                        if app.webview_target(cx) == Some(target) {
                            return true;
                        }
                        app.webview_building = false;
                        cx.notify();
                        false
                    })
                });
                if !matches!(current, Ok(Ok(true))) {
                    return;
                }
                let built = pending.build_raw();
                let _ = cx.update(|window, cx| {
                    let _ = weak.update(cx, |app, cx| {
                        app.webview_building = false;
                        match built {
                            Ok(view) => {
                                let host = view.attach(window, cx);
                                app.set_webview(target, WebViewSlot::Ready(host), cx);
                                app.sync_webview_airspace(cx);
                            }
                            Err(error) => app.webview_failed(target, error, cx),
                        }
                        app.ensure_active_webview(window, cx);
                        cx.notify();
                    });
                });
            })
            .detach();
    }

    fn webview_failed(
        &mut self,
        target: WebViewTarget,
        error: anyhow::Error,
        cx: &mut Context<Self>,
    ) {
        let label = match target {
            WebViewTarget::Ayaka => "AyakaMods",
            WebViewTarget::Model => "离线 3D",
        };
        let message = format!("{label} WebView2 初始化失败：{error:#}");
        warn!("{message}");
        AppLogger::global().error(&message);
        self.set_webview(target, WebViewSlot::Failed(message), cx);
        cx.notify();
    }

    fn set_webview(&mut self, target: WebViewTarget, slot: WebViewSlot, cx: &mut Context<Self>) {
        match target {
            WebViewTarget::Ayaka => self.ayakamods_webview = slot,
            WebViewTarget::Model => {
                if let Some(page) = &self.pages.workbench {
                    page.update(cx, |p, cx| {
                        p.model_webview = slot;
                        cx.notify();
                    });
                }
            }
        }
    }
}
