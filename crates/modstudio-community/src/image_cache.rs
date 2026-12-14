//! GameBanana 预览图本地磁盘缓存（严格校验图片白名单域名并阻止跨站重定向）。

use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use modstudio_core::paths::cache_dir;
use reqwest::redirect::Policy;
use sha2::{Digest as _, Sha256};
use url::Url;
use uuid::Uuid;

/// 严格校验 GameBanana 图片地址（仅允许 `images.gamebanana.com` 与 `gamebanana.com/img/`）。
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

/// 获取指定 GameBanana 图片的本地缓存文件路径；未命中时从远端拉取并原子写入磁盘缓存。
pub async fn fetch_cached_image(raw_url: &str) -> Result<PathBuf> {
    let url = parse_gamebanana_image_url(raw_url)
        .ok_or_else(|| anyhow::anyhow!("不受允许的 GameBanana 图片地址：{raw_url}"))?;

    let dir = image_cache_dir();
    let hash = cache_key_hex(&url);

    // 优先命中本地磁盘缓存。
    for ext in ["jpg", "png", "webp", "gif"] {
        let candidate = dir.join(format!("{hash}.{ext}"));
        if candidate.is_file() {
            return Ok(candidate);
        }
    }

    let client = reqwest::Client::builder()
        .redirect(Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(20))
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

    fs::create_dir_all(&dir).context("创建图片缓存目录失败")?;
    let target = dir.join(format!("{hash}.{ext}"));
    let tmp = dir.join(format!("{hash}.{}.tmp", Uuid::new_v4()));
    fs::write(&tmp, &bytes).context("写入临时预览图缓存失败")?;
    if let Err(error) = fs::rename(&tmp, &target) {
        let _ = fs::remove_file(&tmp);
        if target.is_file() {
            return Ok(target);
        }
        bail!("保存预览图缓存失败：{error}");
    }
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_gamebanana_image_origins_strictly() {
        assert!(
            parse_gamebanana_image_url("https://images.gamebanana.com/img/ss/mods/123.jpg")
                .is_some()
        );
        assert!(parse_gamebanana_image_url("/img/ico/Mod.png").is_some());
        assert!(parse_gamebanana_image_url("https://evil.example.com/a.jpg").is_none());
        assert!(
            parse_gamebanana_image_url("https://user:pass@images.gamebanana.com/a.jpg").is_none()
        );
        assert!(parse_gamebanana_image_url("http://images.gamebanana.com/a.jpg").is_none());
    }
}
