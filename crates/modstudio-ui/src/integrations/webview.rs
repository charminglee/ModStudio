//! 统一 WebView2 宿主封装：复用于 AyakaMods 社区与工作台离线 model-viewer 3D 预览，并管理空域防遮挡。

mod model;
use model::{ModelProtocol, ModelStore};
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context, Result, anyhow};
use gpui_kit::{App, AppContext as _, Entity, Window};
use gpui_webview::WebView;
use modstudio_core::logger::AppLogger;
use modstudio_core::paths::modstudio_data_dir;
use tokio::sync::mpsc;
use tracing::{info, warn};
use webview2_com::{Microsoft::Web::WebView2::Win32::ICoreWebView2_3, TrySuspendCompletedHandler};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{IsWindow, PostQuitMessage};
use windows::core::{BOOL, Interface as _};
use wry::WebViewExtWindows as _;
use wry::raw_window_handle::{
    HandleError, HasWindowHandle, RawWindowHandle, Win32WindowHandle, WindowHandle,
};

const AYAKA_MODS_URL: &str = "https://ayakamods.com/games/neverness-to-everness.417/";

/// AyakaMods 下载拦截记录（供社区统一下载队列接管）。
#[derive(Debug, Clone)]
pub struct InterceptedDownload {
    pub url: String,
    pub suggested_file_name: String,
}

/// 独立持有的 Win32 父窗口句柄，用于在释放 GPUI `AppCell` 借用后再创建 WebView2 子窗口。
#[derive(Clone, Copy)]
struct ParentHwnd(Win32WindowHandle);

impl ParentHwnd {
    fn from_window(window: &Window) -> Result<Self> {
        let handle = HasWindowHandle::window_handle(window)
            .map_err(|err| anyhow!("获取主窗口 Win32 句柄失败：{err}"))?;
        match handle.as_raw() {
            RawWindowHandle::Win32(win32) => Ok(Self(win32)),
            other => Err(anyhow!("不支持的窗口句柄类型：{other:?}")),
        }
    }

    fn is_valid(self) -> bool {
        let hwnd = HWND(self.0.hwnd.get() as _);
        unsafe { IsWindow(Some(hwnd)).as_bool() }
    }
}

impl HasWindowHandle for ParentHwnd {
    fn window_handle(&self) -> std::result::Result<WindowHandle<'_>, HandleError> {
        // SAFETY: `build_raw` 仅在 UI 线程且校验 `IsWindow` 有效后同步借用该句柄创建子窗口。
        Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::Win32(self.0)) })
    }
}

enum PendingKind {
    AyakaMods {
        download_tx: mpsc::UnboundedSender<InterceptedDownload>,
    },
    OfflineModelViewer {
        protocol: Arc<ModelProtocol>,
        executor: gpui::BackgroundExecutor,
    },
}

/// 延迟到 GPUI `AppCell` 借用释放后执行的 WebView2 构建任务。
///
/// `wry` 创建 WebView2 环境和控制器时会通过 `webview2_com::wait_with_pump` 在主线程跑嵌套
/// Win32 消息循环；若在持有 `AppCell` 可变借用期间直接调用，重入的窗口消息或前台任务会触发
/// `RefCell` 双重借用 panic 并在 `extern "system"` 边界中止进程（`0xc0000409`）。
pub struct PendingWebView {
    parent: ParentHwnd,
    kind: PendingKind,
    model: ModelStore,
}

/// 已完成原生 WebView2 初始化、待挂载到 GPUI `Window` 的中间产物。
pub struct BuiltWebView {
    raw: wry::WebView,
    web_context: wry::WebContext,
    model: ModelStore,
}

impl PendingWebView {
    /// 在 UI 线程且未持有 `AppCell`／`Window` 借用的上下文中执行原生 WebView2 创建。
    pub fn build_raw(self) -> Result<BuiltWebView> {
        if !self.parent.is_valid() {
            return Err(anyhow!("宿主窗口已关闭，取消初始化 WebView2"));
        }

        let data_dir = webview2_data_dir();
        if let Err(err) = fs::create_dir_all(&data_dir) {
            warn!(
                "创建 WebView2 数据目录失败（{}）：{err}",
                data_dir.display()
            );
        }
        let mut web_context = wry::WebContext::new(Some(data_dir));

        let build_result = match self.kind {
            PendingKind::AyakaMods { download_tx } => {
                wry::WebViewBuilder::new_with_web_context(&mut web_context)
                    .with_visible(false)
                    .with_focused(false)
                    .with_url(AYAKA_MODS_URL)
                    .with_navigation_handler(|url| {
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            let allowed = is_ayakamods_url(&url);
                            if !allowed {
                                warn!("已拦截 AyakaMods 站外导航。");
                                if url.starts_with("https://") || url.starts_with("http://") {
                                    crate::spawn_explorer_detached(url.clone());
                                }
                            }
                            allowed
                        }))
                        .unwrap_or_else(|_| {
                            AppLogger::global()
                                .error("AyakaMods 导航回调发生 panic，已取消本次导航");
                            false
                        })
                    })
                    .with_download_started_handler(move |url: String, target: &mut PathBuf| {
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            let name = target
                                .file_name()
                                .map(|n| n.to_string_lossy().to_string())
                                .unwrap_or_else(|| "mod.zip".to_string());
                            let lower = name.to_ascii_lowercase();
                            if lower.ends_with(".zip")
                                || lower.ends_with(".rar")
                                || lower.ends_with(".7z")
                            {
                                info!("已拦截 AyakaMods 压缩包下载：{name}");
                                AppLogger::global()
                                    .info(format!("已拦截 AyakaMods 模组下载：{name}"));
                                let record = InterceptedDownload {
                                    url,
                                    suggested_file_name: name,
                                };
                                if download_tx.send(record).is_err() {
                                    AppLogger::global().warning("下载队列已关闭，本次请求已取消。");
                                }
                            } else {
                                AppLogger::global().warning(format!(
                                    "AyakaMods 下载已取消，文件格式不受支持：{name}"
                                ));
                            }
                            false
                        }))
                        .unwrap_or_else(|_| {
                            AppLogger::global()
                                .error("AyakaMods 下载回调发生 panic，已取消本次下载");
                            false
                        })
                    })
                    .build_as_child(&self.parent)
            }
            PendingKind::OfflineModelViewer { protocol, executor } => {
                wry::WebViewBuilder::new_with_web_context(&mut web_context)
                    .with_visible(false)
                    .with_focused(false)
                    .with_asynchronous_custom_protocol(
                        "modstudio".to_string(),
                        move |_id, request, responder| {
                            let protocol = protocol.clone();
                            executor
                                .spawn(async move {
                                    responder.respond(protocol.response(request.uri().path()));
                                })
                                .detach();
                        },
                    )
                    .with_url("http://modstudio.localhost/index.html")
                    .with_navigation_handler(|url| {
                        url == "about:blank" || url.starts_with("http://modstudio.localhost/")
                    })
                    .build_as_child(&self.parent)
            }
        };

        let raw = match build_result {
            Ok(webview) => webview,
            Err(err) => {
                // `wait_with_pump` 在等待期间若收到 `WM_QUIT` 会消费该消息并返回 `TaskCanceled`，
                // 需重新投递以保证外层 GPUI 消息循环能够正常退出。
                if is_task_canceled_error(&err) {
                    unsafe { PostQuitMessage(0) };
                }
                return Err(err).context("初始化 WebView2 失败");
            }
        };

        Ok(BuiltWebView {
            raw,
            web_context,
            model: self.model,
        })
    }
}

impl BuiltWebView {
    /// 将已创建完成的原生 WebView2 挂载为 GPUI 实体（纯内存操作，不触发嵌套消息循环）。
    pub fn attach(self, window: &mut Window, cx: &mut App) -> HostedWebView {
        let webview = WebView::new(self.raw, window, cx);
        let entity = cx.new(|_| webview);
        HostedWebView {
            entity,
            _web_context: self.web_context,
            model: self.model,
        }
    }
}

#[derive(Default)]
pub(crate) enum WebViewSlot {
    #[default]
    Empty,
    Ready(HostedWebView),
    Failed(String),
}

impl WebViewSlot {
    pub(crate) fn ready(&self) -> Option<&HostedWebView> {
        match self {
            Self::Ready(host) => Some(host),
            _ => None,
        }
    }

    pub(crate) fn retry(&mut self) {
        if matches!(self, Self::Failed(_)) {
            *self = Self::Empty;
        }
    }
}

/// 托管 WebView2 实体及其防空域遮挡控制器与内存 GLB 缓冲区。
pub struct HostedWebView {
    entity: Entity<WebView>,
    _web_context: wry::WebContext,
    model: ModelStore,
}

impl HostedWebView {
    /// 准备 AyakaMods 社区内嵌 WebView2 的构建配置（提取句柄但不触发嵌套消息循环）。
    pub fn prepare_ayakamods(
        window: &Window,
        download_tx: mpsc::UnboundedSender<InterceptedDownload>,
    ) -> Result<PendingWebView> {
        let parent = ParentHwnd::from_window(window)?;
        Ok(PendingWebView {
            parent,
            kind: PendingKind::AyakaMods { download_tx },
            model: ModelStore::default(),
        })
    }

    /// 准备离线 3D 模型预览 WebView2 的构建配置（提取句柄但不触发嵌套消息循环）。
    pub fn prepare_offline_model_viewer(window: &Window, cx: &App) -> Result<PendingWebView> {
        let parent = ParentHwnd::from_window(window)?;
        let model = ModelStore::default();
        let protocol = Arc::new(ModelProtocol::new(model.clone(), cx)?);
        Ok(PendingWebView {
            parent,
            kind: PendingKind::OfflineModelViewer {
                protocol,
                executor: cx.background_executor().clone(),
            },
            model,
        })
    }

    /// 将 CUE4Parse 导出的 GLB 字节写入内存缓冲，并驱动离线 `model-viewer` 即时渲染。
    pub fn load_glb_bytes(&self, name: &str, bytes: Vec<u8>, cx: &App) {
        let script = self.model.publish(name, bytes);
        if let Err(error) = self.entity.read(cx).raw().evaluate_script(&script) {
            AppLogger::global().warning(format!("通知模型预览页面失败，正在重新载入：{error}"));
            self.reload(cx);
        }
    }

    pub fn entity(&self) -> &Entity<WebView> {
        &self.entity
    }

    /// 先归还焦点并隐藏子窗口，再挂起网页。下载与安装由 Rust 任务继续处理。
    pub fn sync_visibility(&self, visible: bool, cx: &App) {
        let webview = self.entity.read(cx);
        if webview.visible() == visible {
            return;
        }
        if let Err(error) = webview.set_visible(visible) {
            warn!("更新 WebView2 可见性失败：{error}");
            if webview.visible() != visible {
                return;
            }
        }

        let raw = webview.raw();
        let Ok(page) = raw.webview().cast::<ICoreWebView2_3>() else {
            return;
        };
        if visible {
            if let Err(error) = unsafe { page.Resume() } {
                warn!("恢复 WebView2 失败：{error}");
            }
            return;
        }

        let controller = raw.controller();
        let suspended = page.clone();
        let done = TrySuspendCompletedHandler::create(Box::new(move |result, success| {
            if let Err(error) = result {
                warn!("挂起 WebView2 失败：{error}");
            } else if success {
                // 挂起请求异步完成，切回页面时不得让晚到的结果冻结可见网页。
                let mut shown = BOOL::default();
                if unsafe { controller.IsVisible(&mut shown) }.is_ok()
                    && shown.as_bool()
                    && let Err(error) = unsafe { suspended.Resume() }
                {
                    warn!("恢复已显示的 WebView2 失败：{error}");
                }
            }
            Ok(())
        }));
        if let Err(error) = unsafe { page.TrySuspend(&done) } {
            warn!("请求挂起 WebView2 失败：{error}");
        }
    }

    pub fn reload(&self, cx: &App) {
        if let Err(error) = self.entity.read(cx).raw().reload() {
            AppLogger::global().error(format!("重新载入网页失败：{error}"));
        }
    }
}

fn webview2_data_dir() -> PathBuf {
    modstudio_data_dir().join("webview2")
}

fn is_task_canceled_error(err: &wry::Error) -> bool {
    matches!(err, wry::Error::WebView2Error(inner) if inner.to_string() == "TaskCanceled")
}

fn is_ayakamods_url(url: &str) -> bool {
    if url.eq_ignore_ascii_case("about:blank") {
        return true;
    }
    url::Url::parse(url).is_ok_and(|address| {
        address.scheme() == "https"
            && address.username().is_empty()
            && address.password().is_none()
            && matches!(
                address.host_str(),
                Some("ayakamods.com" | "www.ayakamods.com")
            )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ayakamods_url_filter_allows_site_and_blank_only() {
        assert!(is_ayakamods_url(
            "https://ayakamods.com/games/neverness-to-everness.417/"
        ));
        assert!(is_ayakamods_url("https://www.ayakamods.com/mods/123"));
        assert!(is_ayakamods_url("https://ayakamods.com?page=2"));
        assert!(is_ayakamods_url("https://ayakamods.com:443/login"));
        assert!(is_ayakamods_url("about:blank"));
        assert!(!is_ayakamods_url("https://evil-ayakamods.com/"));
        assert!(!is_ayakamods_url("https://ayakamods.com.evil.example/"));
        assert!(!is_ayakamods_url(
            "https://ayakamods.com:443@other.example/"
        ));
        assert!(!is_ayakamods_url("https://ayakamods.com:invalid/download"));
        assert!(is_ayakamods_url("https://AYAKAMODS.COM/#updates"));
        assert!(!is_ayakamods_url("http://ayakamods.com/"));
    }
}
