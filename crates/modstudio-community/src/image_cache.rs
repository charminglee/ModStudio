//! GameBanana 预览图本地磁盘缓存（严格校验图片白名单域名并阻止跨站重定向）。

use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use bytes::Bytes;
use modstudio_core::paths::cache_dir;
use reqwest::redirect::Policy;
use sha2::{Digest as _, Sha256};
use url::Url;
use uuid::Uuid;

/// 严格校验 GameBanana 图片地址及受支持的外部帖子图片地址。
pub fn parse_gamebanana_image_url(raw: &str) -> Option<Url> {
    let base = Url::parse("https://gamebanana.com/").ok()?;
    let url = base.join(raw.trim()).ok()?;
    if !url.username().is_empty() || url.password().is_some() {
        return None;
    }
    if url.scheme() != "https" {
        return None;
    }
    let host = url.host_str()?;
    if host.eq_ignore_ascii_case("images.gamebanana.com") {
        return Some(url);
    }
    if host.eq_ignore_ascii_case("gamebanana.com") && url.path().starts_with("/img/") {
        return Some(url);
    }
    if host == "i.postimg.cc" && url.port().is_none() {
        let mut segments = url.path_segments()?;
        let id = segments.next()?;
        let (name, ext) = segments.next()?.rsplit_once('.')?;
        if segments.next().is_none()
            && !id.is_empty()
            && id.bytes().all(|byte| byte.is_ascii_alphanumeric())
            && !name.is_empty()
            && matches!(
                ext.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "webp" | "gif"
            )
        {
            return Some(url);
        }
    }
    if host == "htmlhoster.com"
        && url.port().is_none()
        && url.path().starts_with("/p/")
        && url.path().to_ascii_lowercase().ends_with(".gif")
    {
        return Some(url);
    }
    if host == "c10.patreonusercontent.com"
        && url.port().is_none()
        && url.path().starts_with("/4/patreon-media/p/post/")
    {
        return Some(url);
    }
    None
}

fn image_cache_dir() -> PathBuf {
    cache_dir().join("gamebanana-images")
}

fn cache_key_hex(url: &Url) -> String {
    let digest = Sha256::digest(url.as_str().as_bytes());
    let mut out = String::with_capacity(64);
    for b in digest {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

fn extension_from_content_type(ct: &str) -> &'static str {
    let lower = ct.to_ascii_lowercase();
    if lower.contains("png") {
        "png"
    } else if lower.contains("webp") {
        "webp"
    } else if lower.contains("gif") {
        "gif"
    } else {
        "jpg"
    }
}

pub enum CommunityImage {
    Cached(PathBuf),
    Gif(Bytes),
}

/// 静态图复用磁盘缓存，GIF 直接交给当前页面解码。
pub async fn fetch_image(raw_url: &str) -> Result<CommunityImage> {
    let url = parse_gamebanana_image_url(raw_url)
        .ok_or_else(|| anyhow::anyhow!("不受允许的 GameBanana 图片地址：{raw_url}"))?;

    let dir = image_cache_dir();
    let hash = cache_key_hex(&url);

    let gif_url = url.path().to_ascii_lowercase().ends_with(".gif");
    if !gif_url {
        for ext in ["jpg", "png", "webp"] {
            let candidate = dir.join(format!("{hash}.{ext}"));
            if candidate.is_file() {
                return Ok(CommunityImage::Cached(candidate));
            }
        }
    }

    let timeout_secs = if gif_url { 120 } else { 20 };
    let client = reqwest::Client::builder()
        .redirect(Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(timeout_secs))
        .build()
        .context("创建图片缓存 HTTP 客户端失败")?;

    let response = client
        .get(url.clone())
        .send()
        .await
        .with_context(|| format!("下载预览图失败：{}", url.path()))?;
    if !response.status().is_success() {
        bail!("加载预览图失败（HTTP {}）", response.status().as_u16());
    }
    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if !content_type.to_ascii_lowercase().starts_with("image/") {
        bail!("目标资源不是有效图片（{content_type}）");
    }

    let ext = extension_from_content_type(content_type);
    let bytes = response.bytes().await.context("读取预览图字节流失败")?;
    if bytes.is_empty() {
        bail!("预览图响应内容为空");
    }

    if ext == "gif" || bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return Ok(CommunityImage::Gif(bytes));
    }

    fs::create_dir_all(&dir).context("创建图片缓存目录失败")?;
    let target = dir.join(format!("{hash}.{ext}"));
    let tmp = dir.join(format!("{hash}.{}.tmp", Uuid::new_v4()));
    fs::write(&tmp, &bytes).context("写入临时预览图缓存失败")?;
    if let Err(error) = fs::rename(&tmp, &target) {
        let _ = fs::remove_file(&tmp);
        if target.is_file() {
            return Ok(CommunityImage::Cached(target));
        }
        bail!("保存预览图缓存失败：{error}");
    }
    Ok(CommunityImage::Cached(target))
}

#[cfg(test)]
#[path = "tests/image_cache.rs"]
mod tests;
