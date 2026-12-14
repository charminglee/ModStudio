//! 统一 WebView2 宿主封装：复用于 AyakaMods 社区与工作台离线 3D 模型预览，并管理空域防遮挡。

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use gpui_kit::{App, AppContext as _, Entity, Window};
use gpui_webview::WebView;
use modstudio_core::logger::AppLogger;
use tokio::sync::mpsc;
use tracing::{info, warn};

const AYAKA_MODS_URL: &str = "https://ayakamods.com/games/neverness-to-everness.417/";

const OFFLINE_MODEL_VIEWER_HTML: &str = r#"<!doctype html>
<html lang="zh-CN">
<head>
<meta charset="utf-8" />
<title>离线 3D 模型预览验证</title>
<style>
  html, body { margin: 0; width: 100%; height: 100%; overflow: hidden; background: #1e2024; color: #f3efe6; font-family: "Segoe UI", "Microsoft YaHei UI", sans-serif; }
  .hud { position: fixed; top: 12px; left: 12px; padding: 8px 12px; border-radius: 6px; background: rgba(32, 32, 30, 0.78); border: 1px solid rgba(212, 204, 191, 0.25); font-size: 13px; }
  canvas { display: block; width: 100%; height: 100%; }
</style>
</head>
<body>
  <div class="hud">离线 WebView2 局部承载验证（自定义协议 modstudio://，零外网依赖）</div>
  <canvas id="stage"></canvas>
  <script>
    const canvas = document.getElementById('stage');
    const ctx = canvas.getContext('2d');
    let angle = 0;
    function draw() {
      canvas.width = window.innerWidth * devicePixelRatio;
      canvas.height = window.innerHeight * devicePixelRatio;
      const w = canvas.width, h = canvas.height;
      ctx.clearRect(0, 0, w, h);
      ctx.strokeStyle = 'rgba(212, 204, 191, 0.25)';
      ctx.lineWidth = 1;
      for (let i = -6; i <= 6; i++) {
        ctx.beginPath();
        ctx.moveTo(w * 0.5 + i * 48, h * 0.56);
        ctx.lineTo(w * 0.5 + i * 90, h * 0.88);
        ctx.stroke();
      }
      const cx = w * 0.5, cy = h * 0.44, r = Math.min(w, h) * 0.22;
      ctx.save();
      ctx.translate(cx, cy);
      ctx.rotate(angle);
      ctx.fillStyle = 'rgba(206, 62, 53, 0.85)';
      ctx.beginPath();
      ctx.moveTo(0, -r);
      ctx.lineTo(r * 0.86, r * 0.5);
      ctx.lineTo(-r * 0.86, r * 0.5);
      ctx.closePath();
      ctx.fill();
      ctx.restore();
      angle += 0.012;
      requestAnimationFrame(draw);
    }
    draw();
  </script>
</body>
</html>"#;

/// AyakaMods 下载拦截记录（供社区统一下载队列接管）。
#[derive(Debug, Clone)]
pub struct InterceptedDownload {
    pub url: String,
    pub suggested_file_name: String,
}

/// 托管 WebView2 实体及其防空域遮挡控制器。
pub struct HostedWebView {
    entity: Entity<WebView>,
    downloads: Arc<Mutex<Vec<InterceptedDownload>>>,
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
                let allowed = is_ayakamods_url(&url);
                if !allowed {
                    warn!("已拦截 AyakaMods 外站导航并交由系统浏览器：{url}");
                    if url.starts_with("https://") || url.starts_with("http://") {
                        let _ = std::process::Command::new("explorer.exe").arg(&url).spawn();
                    }
                }
                allowed
            })
            .with_download_started_handler(move |url: String, target: &mut PathBuf| {
                let name = target
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| "mod.zip".to_string());
                let lower = name.to_ascii_lowercase();
                if lower.ends_with(".zip") || lower.ends_with(".rar") || lower.ends_with(".7z") {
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
                // 阻止 WebView2 直接落盘，由 ModStudio 确认弹层接管至统一下载导入队列。
                false
            });

        let webview =
            WebView::build(builder, window, cx).context("初始化 AyakaMods WebView2 失败")?;
        let entity = cx.new(|_| webview);
        Ok(Self { entity, downloads })
    }

    /// 创建纯离线 3D 模型预览 WebView2（通过自定义协议零网络加载本地静态包）。
    pub fn build_offline_model_viewer(window: &mut Window, cx: &mut App) -> Result<Self> {
        let builder = wry::WebViewBuilder::new()
            .with_custom_protocol("modstudio".to_string(), |_id, _request| {
                wry::http::Response::builder()
                    .header("Content-Type", "text/html; charset=utf-8")
                    .body(std::borrow::Cow::Borrowed(
                        OFFLINE_MODEL_VIEWER_HTML.as_bytes(),
                    ))
                    .expect("构造离线预览响应失败")
            })
            .with_url("http://modstudio.localhost/index.html")
            .with_navigation_handler(|url| url.starts_with("http://modstudio.localhost/"));

        let webview = WebView::build(builder, window, cx).context("初始化离线 3D WebView2 失败")?;
        let entity = cx.new(|_| webview);
        Ok(Self {
            entity,
            downloads: Arc::new(Mutex::new(Vec::new())),
        })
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

fn is_ayakamods_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split('/').next().unwrap_or_default();
    host.eq_ignore_ascii_case("ayakamods.com") || host.eq_ignore_ascii_case("www.ayakamods.com")
}
