//! 有道大模型 SSE 翻译客户端与全新 Win32 DPAPI 加密凭据存储（不读取旧 Electron 凭据文件）。

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use modstudio_core::logger::AppLogger;
use modstudio_core::paths::modstudio_data_dir;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use uuid::Uuid;

use crate::YoudaoCredentialsStatus;
use crate::gamebanana::shared_http_client;

const TRANSLATION_URL: &str = "https://openapi.youdao.com/proxy/http/llm-trans";
const MAX_HTML_LENGTH: usize = 5000;
const DPAPI_FILE_NAME: &str = "youdao-translation.dpapi";

const TRANSLATION_PROMPT: &str = "将 HTML 的可见正文翻译为简体中文。遇到中外文混排时，保留现有中文，并翻译其中的外文段落、列表项和句子。原样保留标签、属性、链接、图片、样式、代码及标记为不翻译的内容。仅输出译后的 HTML，不添加说明或 Markdown 代码围栏。";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredCredentials {
    app_id: String,
    app_secret: String,
}

#[derive(Debug, Deserialize)]
struct YoudaoMessage {
    #[serde(default)]
    code: String,
    #[serde(default)]
    message: String,
    #[serde(default)]
    successful: Option<bool>,
    #[serde(default)]
    data: Option<YoudaoMessageData>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct YoudaoMessageData {
    #[serde(default)]
    trans_full: Option<String>,
}

fn credentials_path() -> PathBuf {
    modstudio_data_dir().join(DPAPI_FILE_NAME)
}

/// 使用 Windows DPAPI 绑定当前用户账户加密字节切片。
pub fn dpapi_protect(plaintext: &[u8]) -> Result<Vec<u8>> {
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData,
    };

    let input = CRYPT_INTEGER_BLOB {
        cbData: plaintext.len() as u32,
        pbData: plaintext.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    let ok = unsafe {
        CryptProtectData(
            &input,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
    };
    if let Err(error) = ok {
        bail!("Windows DPAPI 加密失败：{error}");
    }
    let slice = unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize) };
    let encrypted = slice.to_vec();
    unsafe {
        let _ = LocalFree(Some(HLOCAL(output.pbData.cast())));
    }
    Ok(encrypted)
}

/// 使用 Windows DPAPI 解密当前用户保护的数据块。
pub fn dpapi_unprotect(ciphertext: &[u8]) -> Result<Vec<u8>> {
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptUnprotectData,
    };

    let input = CRYPT_INTEGER_BLOB {
        cbData: ciphertext.len() as u32,
        pbData: ciphertext.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    let ok = unsafe {
        CryptUnprotectData(
            &input,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
    };
    if let Err(error) = ok {
        bail!("Windows DPAPI 解密失败：{error}");
    }
    let slice = unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize) };
    let decrypted = slice.to_vec();
    unsafe {
        let _ = LocalFree(Some(HLOCAL(output.pbData.cast())));
    }
    Ok(decrypted)
}

fn read_credentials() -> Result<Option<StoredCredentials>> {
    let path = credentials_path();
    if !path.is_file() {
        return Ok(None);
    }
    let cipher =
        fs::read(&path).with_context(|| format!("读取凭据文件失败：{}", path.display()))?;
    let plain = dpapi_unprotect(&cipher)?;
    let creds: StoredCredentials =
        serde_json::from_slice(&plain).context("解析有道翻译凭据失败")?;
    Ok(Some(creds))
}

/// 查询当前 DPAPI 凭据配置状态（仅返回是否已配置与明文 AppID）。
pub fn get_credentials_status() -> Result<YoudaoCredentialsStatus> {
    match read_credentials()? {
        Some(creds) => Ok(YoudaoCredentialsStatus {
            configured: true,
            app_id: creds.app_id,
        }),
        None => Ok(YoudaoCredentialsStatus {
            configured: false,
            app_id: String::new(),
        }),
    }
}

/// 使用 Win32 DPAPI 原子保存有道翻译凭据（修改 AppID 时留空密钥可沿用已存密钥）。
pub fn save_credentials(app_id: &str, app_secret: &str) -> Result<YoudaoCredentialsStatus> {
    let app_id = app_id.trim();
    let app_secret = app_secret.trim();
    if app_id.is_empty() {
        bail!("请输入有道应用 ID。");
    }
    let previous = read_credentials().ok().flatten();
    let final_secret = if !app_secret.is_empty() {
        app_secret.to_string()
    } else if let Some(prev) = previous {
        prev.app_secret
    } else {
        bail!("请输入有道应用密钥。");
    };

    let creds = StoredCredentials {
        app_id: app_id.to_string(),
        app_secret: final_secret,
    };
    let payload = serde_json::to_vec(&creds).context("序列化有道凭据失败")?;
    let encrypted = dpapi_protect(&payload)?;

    let path = credentials_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).context("创建凭据目录失败")?;
    }
    let tmp = path.with_extension(format!("dpapi.{}.tmp", Uuid::new_v4()));
    fs::write(&tmp, &encrypted).context("写入临时凭据文件失败")?;
    if let Err(error) = fs::rename(&tmp, &path) {
        let _ = fs::remove_file(&tmp);
        bail!("保存加密凭据失败：{error}");
    }

    AppLogger::global().info("已使用 Win32 DPAPI 加密保存有道翻译凭据");
    Ok(YoudaoCredentialsStatus {
        configured: true,
        app_id: app_id.to_string(),
    })
}

/// 清除已保存的 DPAPI 凭据。
pub fn clear_credentials() -> Result<YoudaoCredentialsStatus> {
    let path = credentials_path();
    if path.exists() {
        fs::remove_file(&path).context("清除有道翻译凭据失败")?;
    }
    AppLogger::global().info("已清除有道翻译凭据");
    Ok(YoudaoCredentialsStatus {
        configured: false,
        app_id: String::new(),
    })
}

/// 计算有道 v3 SHA-256 签名（注意 input 按字符长度截断规则）。
pub fn compute_v3_sign(
    app_id: &str,
    text: &str,
    salt: &str,
    curtime: &str,
    app_secret: &str,
) -> String {
    let chars: Vec<char> = text.chars().collect();
    let input = if chars.len() <= 20 {
        text.to_string()
    } else {
        let head: String = chars[..10].iter().collect();
        let tail: String = chars[chars.len() - 10..].iter().collect();
        format!("{head}{}{tail}", chars.len())
    };
    let raw = format!("{app_id}{input}{salt}{curtime}{app_secret}");
    let digest = Sha256::digest(raw.as_bytes());
    let mut hex = String::with_capacity(64);
    for b in digest {
        hex.push_str(&format!("{b:02x}"));
    }
    hex
}

/// 调用有道大模型 SSE 接口翻译 HTML 片段。
pub async fn translate_youdao_html(html: &str) -> Result<String> {
    let char_len = html.chars().count();
    if char_len > MAX_HTML_LENGTH {
        bail!("原文 HTML 超过有道大模型翻译的单次上限（{MAX_HTML_LENGTH} 字符）。");
    }
    let Some(creds) = read_credentials()? else {
        bail!("请先在设置中的「有道翻译」填写已开通大模型翻译服务的应用 ID 和应用密钥。");
    };

    let salt = Uuid::new_v4().to_string();
    let curtime = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
        .to_string();
    let sign = compute_v3_sign(&creds.app_id, html, &salt, &curtime, &creds.app_secret);

    let form = [
        ("appKey", creds.app_id.as_str()),
        ("salt", salt.as_str()),
        ("curtime", curtime.as_str()),
        ("signType", "v3"),
        ("sign", sign.as_str()),
        ("i", html),
        ("from", "auto"),
        ("to", "zh-CHS"),
        ("streamType", "full"),
        ("handleOption", "0"),
        ("prompt", TRANSLATION_PROMPT),
    ];

    let response = shared_http_client()
        .post(TRANSLATION_URL)
        .header("Accept", "text/event-stream")
        .timeout(Duration::from_secs(30))
        .form(&form)
        .send()
        .await
        .context("请求有道大模型翻译接口失败")?;

    if !response.status().is_success() {
        bail!(
            "有道大模型翻译请求失败（HTTP {}）。",
            response.status().as_u16()
        );
    }

    let body = response.text().await.context("读取有道 SSE 响应失败")?;
    parse_sse_translation(html, &body)
}

fn parse_sse_translation(source_html: &str, sse_body: &str) -> Result<String> {
    let mut translation = String::new();
    for raw_line in sse_body.lines() {
        let line = raw_line.trim();
        let payload = line.strip_prefix("data:").map(str::trim).unwrap_or(line);
        if !payload.starts_with('{') {
            continue;
        }
        let msg: YoudaoMessage =
            serde_json::from_str(payload).context("解析有道翻译响应 JSON 失败")?;
        if msg.code == "110" {
            bail!("当前有道应用未开通大模型翻译服务，请在有道智云控制台开通后再试。");
        }
        if msg.code != "0" || msg.successful == Some(false) {
            bail!("有道大模型翻译失败（{}）：{}", msg.code, msg.message);
        }
        if let Some(full) = msg.data.and_then(|d| d.trans_full) {
            translation = full;
        }
    }
    if translation.trim().is_empty() {
        bail!("有道大模型翻译未返回有效的译文。");
    }
    if translation.trim() == source_html.trim() {
        bail!("有道返回了原文，请重试翻译。");
    }
    Ok(translation)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dpapi_roundtrip_encrypts_and_decrypts_credentials() {
        let secret = br#"{"appId":"demo-id","appSecret":"super-secret"}"#;
        let cipher = dpapi_protect(secret).expect("DPAPI 加密失败");
        assert_ne!(cipher.as_slice(), secret);
        let plain = dpapi_unprotect(&cipher).expect("DPAPI 解密失败");
        assert_eq!(plain.as_slice(), secret);
    }

    #[test]
    fn v3_signature_and_sse_parser_work_correctly() {
        let sign = compute_v3_sign("app", "Hello world", "salt-1", "1700000000", "secret");
        assert_eq!(sign.len(), 64);

        let sse = "data: {\"code\":\"0\",\"message\":\"ok\",\"successful\":true,\"data\":{\"transFull\":\"<p>你好</p>\"}}\n";
        let out = parse_sse_translation("<p>Hello</p>", sse).unwrap();
        assert_eq!(out, "<p>你好</p>");

        let err_110 = "data: {\"code\":\"110\",\"message\":\"no service\",\"successful\":false}\n";
        assert!(parse_sse_translation("<p>Hello</p>", err_110).is_err());
    }
}
