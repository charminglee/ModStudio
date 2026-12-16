use super::{AppPage, ModStudioApp};
use crate::integrations::webview::HostedWebView;
use gpui::{Context, Window};
use modstudio_core::logger::AppLogger;
use tracing::warn;

impl ModStudioApp {
    pub(crate) fn ensure_active_webview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.webview_building || self.webview_error.is_some() || self.visible_page().is_none() {
            return;
        }

        let target = if self.active_page == AppPage::AyakaMods
            && self.ayakamods_webview.is_none()
            && std::env::var("MODSTUDIO_SMOKE_OFFLINE").is_err()
        {
            Some(true)
        } else if self.active_page == AppPage::Workbench
            && self
                .pages
                .workbench
                .as_ref()
                .is_some_and(|page| page.read(cx).should_show_model_webview())
            && self.model_webview.is_none()
        {
            Some(false)
        } else {
            None
        };

        let Some(is_ayaka) = target else {
            return;
        };

        let label = if is_ayaka { "AyakaMods" } else { "离线 3D" };
        let prepared = if is_ayaka {
            let tx = self
                .community_page(window, cx)
                .read(cx)
                .ayaka_download_tx
                .clone();
            HostedWebView::prepare_ayakamods(window, tx)
        } else {
            HostedWebView::prepare_offline_model_viewer(window)
        };

        let pending = match prepared {
            Ok(pending) => pending,
            Err(error) => {
                warn!("准备 {label} WebView2 失败：{error:#}");
                AppLogger::global().error(format!("准备 {label} WebView2 失败：{error:#}"));
                self.webview_error = Some(format!("{error:#}"));
                return;
            }
        };

        self.webview_building = true;
        let weak_app = cx.weak_entity();
        // 延迟到下一个前景任务轮次（此时 GPUI 不持有任何 `AppCell`／`Window` 借用）再执行
        // `wry::WebViewBuilder::build_as_child`，避免 WebView2 同步消息泵重入 GPUI 触发双重借用崩溃。
        window
            .spawn(cx, async move |cx| {
                let build_result = pending.build_raw();
                let _ = cx.update(|window, cx| {
                    let _ = weak_app.update(cx, |view, cx| {
                        view.webview_building = false;
                        match build_result {
                            Ok(built) => {
                                let hosted = built.attach(window, cx);
                                if is_ayaka {
                                    view.ayakamods_webview = Some(hosted);
                                } else {
                                    if let Some(page) = &view.pages.workbench {
                                        page.update(cx, |page, cx| {
                                            page.model_webview = Some(hosted.entity().clone());
                                            cx.notify();
                                        });
                                    }
                                    view.model_webview = Some(hosted);
                                }
                                view.webview_error = None;
                                view.last_webview_airspace = None;
                                view.sync_webview_airspace(cx);
                                cx.notify();
                                // 若初始化期间切换到另一个需要 WebView2 的页面，顺延初始化该页面。
                                view.ensure_active_webview(window, cx);
                            }
                            Err(error) => {
                                warn!("创建 {label} WebView2 失败：{error:#}");
                                AppLogger::global()
                                    .error(format!("创建 {label} WebView2 失败：{error:#}"));
                                view.webview_error = Some(format!("{error:#}"));
                                cx.notify();
                            }
                        }
                    });
                });
            })
            .detach();
    }

    pub(crate) fn sync_webview_airspace(&mut self, cx: &mut Context<Self>) {
        let modal_blocking = self.modal.is_mounted();
        let drawer_blocking = self
            .pages
            .community
            .as_ref()
            .is_some_and(|page| page.read(cx).is_drawer_mounted());
        let drag_blocking = self.drag_overlay.is_mounted();
        let visible = self.visible_page();
        let show_ayaka = !modal_blocking
            && !drawer_blocking
            && !drag_blocking
            && visible == Some(AppPage::AyakaMods);
        let show_model = !modal_blocking
            && !drag_blocking
            && visible == Some(AppPage::Workbench)
            && self
                .pages
                .workbench
                .as_ref()
                .is_some_and(|page| page.read(cx).should_show_model_webview());

        if self.last_webview_airspace == Some((show_ayaka, show_model)) {
            return;
        }
        self.last_webview_airspace = Some((show_ayaka, show_model));

        if let Some(hosted) = &self.ayakamods_webview {
            hosted.sync_visibility(show_ayaka, cx);
        }
        if let Some(hosted) = &self.model_webview {
            hosted.sync_visibility(show_model, cx);
        }
    }
}
