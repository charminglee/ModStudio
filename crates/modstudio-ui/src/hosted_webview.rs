//! 统一 WebView2 宿主封装：复用于 AyakaMods 社区与工作台离线 model-viewer 3D 预览，并管理空域防遮挡。

use std::borrow::Cow;
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use gpui_kit::{App, AppContext as _, Entity, Window};
use gpui_webview::WebView;
use modstudio_core::logger::AppLogger;
use modstudio_workbench::tools::locate_model_viewer_assets_dir;
use tokio::sync::mpsc;
use tracing::{info, warn};
use uuid::Uuid;

const AYAKA_MODS_URL: &str = "https://ayakamods.com/games/neverness-to-everness.417/";

const OFFLINE_MODEL_VIEWER_HTML: &str = r#"<!doctype html>
<html lang="zh-CN">
<head>
<meta charset="utf-8" />
<title>离线 3D 模型预览</title>
<style>
  html, body { margin: 0; width: 100%; height: 100%; overflow: hidden; background: #1e2024; color: #f3efe6; font-family: "Segoe UI", "Microsoft YaHei UI", sans-serif; }
  model-viewer { width: 100%; height: 100%; display: block; background: #1e2024; }
  .hud { position: fixed; top: 10px; left: 10px; z-index: 5; padding: 6px 10px; border-radius: 6px; background: rgba(32, 32, 30, 0.78); border: 1px solid rgba(212, 204, 191, 0.28); font-size: 12px; pointer-events: none; }
  .empty { position: fixed; inset: 0; display: flex; align-items: center; justify-content: center; font-size: 13px; color: #c4b9ae; pointer-events: none; }
</style>
<script type="module" src="http://modstudio.localhost/model-viewer.min.js"></script>
</head>
<body>
  <div id="hud" class="hud">离线 3D 预览引擎就绪（左键旋转 ／ 滚轮缩放 ／ 右键平移）</div>
  <div id="empty" class="empty">请在左侧选择 StaticMesh 或 SkeletalMesh 资源以加载实时 3D 预览</div>
  <model-viewer
    id="viewer"
    camera-controls
    skybox-image="http://modstudio.localhost/sky.jpg"
    skybox-height="1m"
    environment-image="http://modstudio.localhost/light.hdr"
    camera-orbit="0deg 82deg auto"
    min-field-of-view="5deg"
    shadow-intensity="0.6"
  ></model-viewer>
  <script>
    const viewer = document.getElementById('viewer');
    const hud = document.getElementById('hud');
    const empty = document.getElementById('empty');
    viewer.addEventListener('load', () => {
      try {
        const dims = viewer.getDimensions();
        const extent = Math.max(dims.x, dims.y, dims.z);
        if (extent > 0) viewer.skyboxHeight = extent + 'm';
      } catch {}
    });
    window.__setModStudioModel = (url, name) => {
      empty.style.display = 'none';
      hud.textContent = '3D 模型：' + name + '（离线 model-viewer）';
      viewer.src = url;
    };
    fetch('http://modstudio.localhost/latest.json')
      .then((res) => (res.ok ? res.json() : null))
      .then((data) => {
        if (data && data.url) window.__setModStudioModel(data.url, data.name || 'model');
      })
      .catch(() => {});
  </script>
</body>
</html>"#;

/// AyakaMods 下载拦截记录（供社区统一下载队列接管）。
#[derive(Debug, Clone)]
pub struct InterceptedDownload {
    pub url: String,
    pub suggested_file_name: String,
}

/// 托管 WebView2 实体及其防空域遮挡控制器与内存 GLB 缓冲区。
pub struct HostedWebView {
    entity: Entity<WebView>,
    downloads: Arc<Mutex<Vec<InterceptedDownload>>>,
    glb_store: Arc<Mutex<HashMap<String, Vec<u8>>>>,
    latest_model: Arc<Mutex<Option<(String, String)>>>,
}

impl HostedWebView {
    /// 创建 AyakaMods 社区内嵌 WebView2，挂载域名白名单守卫与压缩包下载拦截通道。
    pub fn build_ayakamods(
        window: &mut Window,
        cx: &mut App,
        download_tx: mpsc::UnboundedSender<InterceptedDownload>,
    ) -> Result<Self> {
        let downloads: Arc<Mutex<Vec<InterceptedDownload>>> = Arc::new(Mutex::new(Vec::new()));
        let downloads_for_hook = Arc::clone(&downloads);

        let builder = wry::WebViewBuilder::new()
            .with_url(AYAKA_MODS_URL)
            .with_navigation_handler(|url| {
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let allowed = is_ayakamods_url(&url);
                    if !allowed {
                        warn!("已拦截 AyakaMods 外站导航并交由系统浏览器：{url}");
                        if url.starts_with("https://") || url.starts_with("http://") {
                            let _ = std::process::Command::new("explorer.exe").arg(&url).spawn();
                        }
                    }
                    allowed
                }))
                .unwrap_or_else(|_| {
                    AppLogger::global().error("AyakaMods 导航回调发生 panic，已取消本次导航");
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
                    if lower.ends_with(".zip") || lower.ends_with(".rar") || lower.ends_with(".7z")
                    {
                        info!("已拦截 AyakaMods 压缩包下载：{name}（{url}）");
                        AppLogger::global().info(format!("已拦截 AyakaMods 模组下载：{name}"));
                        let record = InterceptedDownload {
                            url,
                            suggested_file_name: name,
                        };
                        if let Ok(mut list) = downloads_for_hook.lock() {
                            list.push(record.clone());
                        }
                        let _ = download_tx.send(record);
                    } else {
                        AppLogger::global()
                            .warning(format!("AyakaMods 下载已取消，文件格式不受支持：{name}"));
                    }
                    false
                }))
                .unwrap_or_else(|_| {
                    AppLogger::global().error("AyakaMods 下载回调发生 panic，已取消本次下载");
                    false
                })
            });

        let webview =
            WebView::build(builder, window, cx).context("初始化 AyakaMods WebView2 失败")?;
        let entity = cx.new(|_| webview);
        Ok(Self {
            entity,
            downloads,
            glb_store: Arc::new(Mutex::new(HashMap::new())),
            latest_model: Arc::new(Mutex::new(None)),
        })
    }

    /// 创建纯离线 3D 模型预览 WebView2（通过 `modstudio://` 零外网加载离线 `model-viewer` 与内存 GLB）。
    pub fn build_offline_model_viewer(window: &mut Window, cx: &mut App) -> Result<Self> {
        let glb_store: Arc<Mutex<HashMap<String, Vec<u8>>>> = Arc::new(Mutex::new(HashMap::new()));
        let latest_model: Arc<Mutex<Option<(String, String)>>> = Arc::new(Mutex::new(None));
        let store_for_proto = Arc::clone(&glb_store);
        let latest_for_proto = Arc::clone(&latest_model);
        let assets_dir = locate_model_viewer_assets_dir();

        let builder = wry::WebViewBuilder::new()
            .with_custom_protocol("modstudio".to_string(), move |_id, request| {
                let path = request.uri().path();
                if path == "/" || path == "/index.html" {
                    return build_response(
                        "text/html; charset=utf-8",
                        OFFLINE_MODEL_VIEWER_HTML.as_bytes().to_vec(),
                    );
                }
                if path == "/latest.json" {
                    let payload = latest_for_proto
                        .lock()
                        .ok()
                        .and_then(|g| g.clone())
                        .map(|(url, name)| serde_json::json!({ "url": url, "name": name }))
                        .unwrap_or_else(|| serde_json::json!(null));
                    let bytes = serde_json::to_vec(&payload).unwrap_or_else(|_| b"null".to_vec());
                    return build_response("application/json; charset=utf-8", bytes);
                }
                if path == "/model-viewer.min.js"
                    && let Some(dir) = &assets_dir
                    && let Ok(bytes) = fs::read(dir.join("model-viewer.min.js"))
                {
                    return build_response("application/javascript; charset=utf-8", bytes);
                }
                if path == "/light.hdr"
                    && let Some(dir) = &assets_dir
                    && let Ok(bytes) = fs::read(dir.join("workbench-model-light.hdr"))
                {
                    return build_response("application/octet-stream", bytes);
                }
                if path == "/sky.jpg"
                    && let Some(dir) = &assets_dir
                    && let Ok(bytes) = fs::read(dir.join("workbench-model-sky.jpg"))
                {
                    return build_response("image/jpeg", bytes);
                }
                if let Some(token) = path
                    .strip_prefix("/preview/")
                    .and_then(|rest| rest.strip_suffix(".glb"))
                    && let Ok(store) = store_for_proto.lock()
                    && let Some(glb) = store.get(token)
                {
                    return build_response("model/gltf-binary", glb.clone());
                }
                wry::http::Response::builder()
                    .status(404)
                    .header("Content-Type", "text/plain; charset=utf-8")
                    .body(Cow::Owned(b"Not Found".to_vec()))
                    .expect("构造 404 响应失败")
            })
            .with_url("http://modstudio.localhost/index.html")
            .with_navigation_handler(|url| url.starts_with("http://modstudio.localhost/"));

        let webview = WebView::build(builder, window, cx).context("初始化离线 3D WebView2 失败")?;
        let entity = cx.new(|_| webview);
        Ok(Self {
            entity,
            downloads: Arc::new(Mutex::new(Vec::new())),
            glb_store,
            latest_model,
        })
    }

    /// 将 CUE4Parse 导出的 GLB 字节写入内存缓冲，并驱动离线 `model-viewer` 即时渲染。
    pub fn load_glb_bytes(&self, name: &str, bytes: Vec<u8>, cx: &mut App) {
        let token = Uuid::new_v4().simple().to_string();
        if let Ok(mut store) = self.glb_store.lock() {
            store.clear();
            store.insert(token.clone(), bytes);
        }
        let url = format!("http://modstudio.localhost/preview/{token}.glb");
        if let Ok(mut latest) = self.latest_model.lock() {
            *latest = Some((url.clone(), name.to_string()));
        }
        let escaped_url = serde_json::to_string(&url).unwrap_or_else(|_| "\"\"".to_string());
        let escaped_name = serde_json::to_string(name).unwrap_or_else(|_| "\"model\"".to_string());
        let script = format!(
            "if (window.__setModStudioModel) window.__setModStudioModel({escaped_url}, {escaped_name});"
        );
        self.entity.update(cx, |webview, _| {
            let _ = webview.raw().evaluate_script(&script);
        });
    }

    pub fn entity(&self) -> &Entity<WebView> {
        &self.entity
    }

    /// 按当前页面激活状态与全局弹层状态同步原生子窗口可见性，彻底防止空域遮挡。
    pub fn sync_visibility(&self, visible: bool, cx: &mut App) {
        self.entity.update(cx, |webview, _| {
            if webview.visible() != visible {
                if visible {
                    webview.show();
                } else {
                    webview.hide();
                }
            }
        });
    }

    pub fn reload(&self, cx: &mut App) {
        self.entity.update(cx, |webview, _| {
            let _ = webview.raw().evaluate_script("location.reload();");
        });
    }

    pub fn intercepted_downloads(&self) -> Vec<InterceptedDownload> {
        self.downloads
            .lock()
            .map(|list| list.clone())
            .unwrap_or_default()
    }
}

fn build_response(content_type: &str, body: Vec<u8>) -> wry::http::Response<Cow<'static, [u8]>> {
    wry::http::Response::builder()
        .header("Content-Type", content_type)
        .header("Access-Control-Allow-Origin", "*")
        .body(Cow::Owned(body))
        .expect("构造离线协议响应失败")
}

fn is_ayakamods_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split('/').next().unwrap_or_default();
    host.eq_ignore_ascii_case("ayakamods.com") || host.eq_ignore_ascii_case("www.ayakamods.com")
}
