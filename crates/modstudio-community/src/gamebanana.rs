//! GameBanana API v11 客户端：模组列表、详情、更新日志、嵌套评论与流式文件下载。

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Write as _;
use std::path::Path;
use std::sync::OnceLock;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use reqwest::Client;
use serde_json::Value;
use url::Url;
use uuid::Uuid;

use crate::{
    GameBananaAuthor, GameBananaChangeItem, GameBananaComment, GameBananaCommentsPage,
    GameBananaFile, GameBananaMod, GameBananaScreenshot, GameBananaUpdate,
};

const API_BASE: &str = "https://api.gamebanana.com";
const APIV11_BASE: &str = "https://gamebanana.com/apiv11";
const NTE_GAME_ID: u64 = 23012;
const POST_STATUS_TRASHED: u64 = 3;

const MOD_FIELDS: &str = "name,authors,Credits().aAuthors(),Credits().ssvAuthorNames(),Game().name,downloads,likes,views,postcount,date,udate,description,Files().aFiles(),Preview().sSubFeedImageUrl(),Url().sDownloadUrl(),Url().sProfileUrl(),install_instructions";

pub(crate) fn shared_http_client() -> &'static Client {
    static CLIENT: OnceLock<Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        Client::builder()
            .user_agent("ModStudio/0.1 (Windows; Neverness To Everness Mod Manager)")
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(45))
            .build()
            .expect("初始化 HTTP 客户端失败")
    })
}

async fn request_json(path: &str, params: &[(&str, String)]) -> Result<Value> {
    let base = if path.starts_with("/Core/") {
        format!("{API_BASE}{path}")
    } else {
        format!("{APIV11_BASE}{path}")
    };
    let mut url = Url::parse(&base).with_context(|| format!("无效的 GameBanana URL：{base}"))?;
    {
        let mut query = url.query_pairs_mut();
        for (k, v) in params {
            query.append_pair(k, v);
        }
    }

    let response = shared_http_client()
        .get(url)
        .send()
        .await
        .context("请求 GameBanana API 失败")?;
    let status = response.status();
    let text = response.text().await.context("读取 GameBanana 响应失败")?;
    if !status.is_success() {
        let preview: String = text.chars().take(240).collect();
        bail!("GameBanana API 请求失败（{}）：{preview}", status.as_u16());
    }
    serde_json::from_str(&text).with_context(|| {
        let preview: String = text.chars().take(240).collect();
        format!("GameBanana API 返回了无法解析的数据：{preview}")
    })
}

fn as_u64(value: Option<&Value>) -> u64 {
    match value {
        Some(Value::Number(n)) => n
            .as_u64()
            .or_else(|| n.as_i64().map(|v| v.max(0) as u64))
            .or_else(|| n.as_f64().map(|v| v.max(0.0) as u64))
            .unwrap_or(0),
        Some(Value::String(s)) => s.trim().parse::<u64>().unwrap_or(0),
        _ => 0,
    }
}

fn as_string(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

fn as_bool(value: Option<&Value>) -> bool {
    match value {
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_u64().unwrap_or(0) != 0,
        _ => false,
    }
}

fn parse_author_entries(value: Option<&Value>) -> Vec<String> {
    let Some(Value::Array(items)) = value else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|entry| entry.as_array()?.first()?.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

fn parse_authors(
    author_entries: Option<&Value>,
    author_names: Option<&Value>,
    legacy_authors: Option<&Value>,
) -> String {
    let names = parse_author_entries(author_entries);
    if !names.is_empty() {
        return names.join("、");
    }
    if let Some(Value::String(text)) = author_names {
        let trimmed = text.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    if let Some(Value::String(raw)) = legacy_authors {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(trimmed) {
                let collected: Vec<String> = map
                    .values()
                    .flat_map(|v| parse_author_entries(Some(v)))
                    .collect();
                if !collected.is_empty() {
                    return collected.join("、");
                }
            }
            return trimmed.to_string();
        }
    }
    "未知作者".to_string()
}

fn parse_files(value: Option<&Value>) -> Vec<GameBananaFile> {
    let iter: Vec<&Value> = match value {
        Some(Value::Object(map)) => map.values().collect(),
        Some(Value::Array(arr)) => arr.iter().collect(),
        _ => return Vec::new(),
    };
    iter.into_iter()
        .filter_map(|file| {
            let obj = file.as_object()?;
            let id = as_string(obj.get("_idRow"));
            let download_url = as_string(obj.get("_sDownloadUrl"));
            if id.is_empty()
                || !(download_url.starts_with("https://") || download_url.starts_with("http://"))
            {
                return None;
            }
            let name = as_string(obj.get("_sFile"));
            Some(GameBananaFile {
                id,
                name: if name.is_empty() {
                    "未知文件".to_string()
                } else {
                    name
                },
                size_bytes: as_u64(obj.get("_nFilesize")),
                download_count: as_u64(obj.get("_nDownloadCount")),
                uploaded_at: as_u64(obj.get("_tsDateAdded")),
                version: as_string(obj.get("_sVersion")),
                description: as_string(obj.get("_sDescription")),
                archived: as_bool(obj.get("_bIsArchived")),
                download_url,
                md5: obj
                    .get("_sMd5Checksum")
                    .and_then(Value::as_str)
                    .map(str::to_string),
            })
        })
        .collect()
}

fn parse_author(value: Option<&Value>) -> GameBananaAuthor {
    let Some(obj) = value.and_then(Value::as_object) else {
        return GameBananaAuthor {
            name: "未知作者".to_string(),
            avatar_url: String::new(),
            profile_url: String::new(),
        };
    };
    let name = as_string(obj.get("_sName"));
    GameBananaAuthor {
        name: if name.is_empty() {
            "未知作者".to_string()
        } else {
            name
        },
        avatar_url: as_string(obj.get("_sAvatarUrl")),
        profile_url: as_string(obj.get("_sProfileUrl")),
    }
}

fn parse_screenshots(value: Option<&Value>) -> Vec<GameBananaScreenshot> {
    let Some(images) = value
        .and_then(Value::as_object)
        .and_then(|m| m.get("_aImages"))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    images
        .iter()
        .filter_map(|entry| {
            let obj = entry.as_object()?;
            let base = as_string(obj.get("_sBaseUrl"))
                .trim_end_matches('/')
                .to_string();
            let file = as_string(obj.get("_sFile"));
            if base.is_empty() || file.is_empty() {
                return None;
            }
            let thumb = as_string(obj.get("_sFile220"));
            let thumb_name = if thumb.is_empty() { &file } else { &thumb };
            Some(GameBananaScreenshot {
                url: format!("{base}/{file}"),
                thumbnail_url: format!("{base}/{thumb_name}"),
                width: as_u64(obj.get("_wFile530")) as u32,
                height: as_u64(obj.get("_hFile530")) as u32,
            })
        })
        .collect()
}

/// 获取指定页的 NTE 模组列表（默认每页约 15 条，自动并发拉取摘要）。
pub async fn list_mods(page: u32) -> Result<Vec<GameBananaMod>> {
    let page_num = page.max(1);
    let rows = request_json(
        "/Core/List/New",
        &[
            ("itemtype", "Mod".to_string()),
            ("gameid", NTE_GAME_ID.to_string()),
            ("page", page_num.to_string()),
            ("include_updated", "1".to_string()),
            ("format", "json_min".to_string()),
        ],
    )
    .await?;

    let ids: Vec<u64> = rows
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| {
            let arr = row.as_array()?;
            if arr.first()?.as_str()? == "Mod" {
                let id = as_u64(arr.get(1));
                (id > 0).then_some(id)
            } else {
                None
            }
        })
        .collect();

    let mut handles = Vec::with_capacity(ids.len());
    for id in ids {
        handles.push(tokio::spawn(async move { get_mod_summary(id).await }));
    }

    let mut mods = Vec::with_capacity(handles.len());
    for handle in handles {
        if let Ok(Ok(item)) = handle.await {
            mods.push(item);
        }
    }
    Ok(mods)
}

/// 获取单个模组的摘要信息。
pub async fn get_mod_summary(id: u64) -> Result<GameBananaMod> {
    let value = request_json(
        "/Core/Item/Data",
        &[
            ("itemtype", "Mod".to_string()),
            ("itemid", id.to_string()),
            ("fields", MOD_FIELDS.to_string()),
            ("return_keys", "1".to_string()),
            ("format", "json_min".to_string()),
            ("flags", "JSON_UNESCAPED_SLASHES".to_string()),
        ],
    )
    .await?;

    let obj = value
        .as_object()
        .ok_or_else(|| anyhow::anyhow!("GameBanana 摘要数据格式无效"))?;

    let all_files = parse_files(obj.get("Files().aFiles()"));
    let files: Vec<GameBananaFile> = all_files.iter().filter(|f| !f.archived).cloned().collect();
    let archived_files: Vec<GameBananaFile> =
        all_files.into_iter().filter(|f| f.archived).collect();
    let preview_url = obj
        .get("Preview().sSubFeedImageUrl()")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let authors = parse_authors(
        obj.get("Credits().aAuthors()"),
        obj.get("Credits().ssvAuthorNames()"),
        obj.get("authors"),
    );
    let updated_at = as_u64(obj.get("udate"));
    let name = as_string(obj.get("name"));
    let profile_url = as_string(obj.get("Url().sProfileUrl()"));
    let screenshots = preview_url
        .clone()
        .map(|u| {
            vec![GameBananaScreenshot {
                url: u.clone(),
                thumbnail_url: u,
                width: 0,
                height: 0,
            }]
        })
        .unwrap_or_default();

    Ok(GameBananaMod {
        id,
        name: if name.is_empty() {
            format!("Mod {id}")
        } else {
            name
        },
        author: GameBananaAuthor {
            name: authors.clone(),
            avatar_url: String::new(),
            profile_url: String::new(),
        },
        authors,
        game_name: {
            let g = as_string(obj.get("Game().name"));
            if g.is_empty() {
                "Neverness To Everness".to_string()
            } else {
                g
            }
        },
        downloads: as_u64(obj.get("downloads")),
        likes: as_u64(obj.get("likes")),
        views: as_u64(obj.get("views")),
        comments: as_u64(obj.get("postcount")),
        uploaded_at: as_u64(obj.get("date")),
        modified_at: updated_at,
        updated_at,
        version: String::new(),
        description: as_string(obj.get("description")),
        preview_url,
        profile_url: if profile_url.is_empty() {
            format!("https://gamebanana.com/mods/{id}")
        } else {
            profile_url
        },
        download_url: obj
            .get("Url().sDownloadUrl()")
            .and_then(Value::as_str)
            .map(str::to_string),
        install_instructions: as_string(obj.get("install_instructions")),
        files,
        archived_files,
        screenshots,
    })
}

/// 获取单个模组的完整详情页数据（ProfilePage）。
pub async fn get_mod(id: u64) -> Result<GameBananaMod> {
    let value = request_json(&format!("/Mod/{id}/ProfilePage"), &[]).await?;
    let obj = value
        .as_object()
        .ok_or_else(|| anyhow::anyhow!("GameBanana 详情数据格式无效"))?;

    let mut files_by_id: BTreeMap<String, GameBananaFile> = BTreeMap::new();
    for file in parse_files(obj.get("_aFiles")) {
        files_by_id.insert(file.id.clone(), file);
    }
    for mut file in parse_files(obj.get("_aArchivedFiles")) {
        file.archived = true;
        files_by_id.insert(file.id.clone(), file);
    }
    let all_files: Vec<GameBananaFile> = files_by_id.into_values().collect();
    let files: Vec<GameBananaFile> = all_files.iter().filter(|f| !f.archived).cloned().collect();
    let archived_files: Vec<GameBananaFile> =
        all_files.into_iter().filter(|f| f.archived).collect();
    let screenshots = parse_screenshots(obj.get("_aPreviewMedia"));

    let credits: Vec<String> = obj
        .get("_aCredits")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .flat_map(|group| {
            group
                .as_object()
                .and_then(|g| g.get("_aAuthors"))
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|a| a.as_object()?.get("_sName")?.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .collect();
    let author = parse_author(obj.get("_aSubmitter"));
    let authors = if credits.is_empty() {
        author.name.clone()
    } else {
        credits.join("、")
    };
    let name = as_string(obj.get("_sName"));
    let profile_url = as_string(obj.get("_sProfileUrl"));

    Ok(GameBananaMod {
        id,
        name: if name.is_empty() {
            format!("Mod {id}")
        } else {
            name
        },
        authors,
        author,
        game_name: "Neverness To Everness".to_string(),
        downloads: as_u64(obj.get("_nDownloadCount")),
        likes: as_u64(obj.get("_nLikeCount")),
        views: as_u64(obj.get("_nViewCount")),
        comments: as_u64(obj.get("_nPostCount")),
        uploaded_at: as_u64(obj.get("_tsDateAdded")),
        modified_at: as_u64(obj.get("_tsDateModified")),
        updated_at: as_u64(obj.get("_tsDateUpdated")),
        version: as_string(obj.get("_sVersion")),
        description: as_string(obj.get("_sText")),
        preview_url: screenshots.first().map(|s| s.thumbnail_url.clone()),
        profile_url: if profile_url.is_empty() {
            format!("https://gamebanana.com/mods/{id}")
        } else {
            profile_url
        },
        download_url: obj
            .get("_sDownloadUrl")
            .and_then(Value::as_str)
            .map(str::to_string),
        install_instructions: String::new(),
        files,
        archived_files,
        screenshots,
    })
}

async fn get_records_page(path: &str, page: u32) -> Result<(Vec<Value>, bool)> {
    let val = request_json(
        path,
        &[
            ("_nPage", page.max(1).to_string()),
            ("_nPerpage", "50".to_string()),
        ],
    )
    .await?;
    let records = val
        .get("_aRecords")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let complete = val
        .get("_aMetadata")
        .and_then(|m| m.get("_bIsComplete"))
        .and_then(Value::as_bool)
        .unwrap_or(true);
    Ok((records, complete))
}

async fn get_all_records(path: &str) -> Result<Vec<Value>> {
    let mut all = Vec::new();
    for page in 1..=20 {
        let (records, complete) = get_records_page(path, page).await?;
        let empty = records.is_empty();
        all.extend(records);
        if empty || complete {
            break;
        }
    }
    Ok(all)
}

/// 获取指定模组的全部更新日志（按发布时间倒序）。
pub async fn get_mod_updates(id: u64) -> Result<Vec<GameBananaUpdate>> {
    let records = get_all_records(&format!("/Mod/{id}/Updates")).await?;
    let mut updates: Vec<GameBananaUpdate> = records
        .into_iter()
        .filter_map(|val| {
            let obj = val.as_object()?;
            let changes = obj
                .get("_aChangeLog")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|item| {
                    let c = item.as_object()?;
                    Some(GameBananaChangeItem {
                        category: as_string(c.get("cat")),
                        text: as_string(c.get("text")),
                    })
                })
                .collect();
            Some(GameBananaUpdate {
                id: as_string(obj.get("_idRow")),
                name: as_string(obj.get("_sName")),
                version: as_string(obj.get("_sVersion")),
                uploaded_at: as_u64(obj.get("_tsDateAdded")),
                modified_at: as_u64(obj.get("_tsDateModified")),
                description: as_string(obj.get("_sText")),
                changes,
            })
        })
        .collect();
    updates.sort_by_key(|a| std::cmp::Reverse(a.uploaded_at));
    Ok(updates)
}

fn parse_comments_boxed(
    records: Vec<Value>,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<Vec<GameBananaComment>>> + Send>> {
    Box::pin(async move {
        let mut out = Vec::new();
        for val in records {
            let Some(obj) = val.as_object() else {
                continue;
            };
            let id = as_string(obj.get("_idRow"));
            let reply_count = as_u64(obj.get("_nReplyCount"));
            let replies = if reply_count > 0 && !id.is_empty() {
                match get_all_records(&format!("/Post/{id}/Posts")).await {
                    Ok(sub_records) => parse_comments_boxed(sub_records).await.unwrap_or_default(),
                    Err(_) => Vec::new(),
                }
            } else {
                Vec::new()
            };
            if as_u64(obj.get("_nStatus")) == POST_STATUS_TRASHED {
                out.extend(replies);
                continue;
            }
            out.push(GameBananaComment {
                id,
                author: parse_author(obj.get("_aPoster")),
                uploaded_at: as_u64(obj.get("_tsDateAdded")),
                edited_at: as_u64(obj.get("_tsDateModified")),
                content: as_string(obj.get("_sText")),
                replies,
            });
        }
        Ok(out)
    })
}

/// 分页拉取模组评论（含嵌套回复，自动过滤已删除帖）。
pub async fn get_mod_comments(id: u64, page: u32) -> Result<GameBananaCommentsPage> {
    let page_num = page.max(1);
    let (records, complete) = get_records_page(&format!("/Mod/{id}/Posts"), page_num).await?;
    let empty = records.is_empty();
    let comments = parse_comments_boxed(records).await?;
    Ok(GameBananaCommentsPage {
        comments,
        next_page: if empty || complete {
            None
        } else {
            Some(page_num + 1)
        },
    })
}

/// 流式下载模组压缩包至指定路径（先写 `.tmp` 再原子替换，实时汇报下载字节进度）。
pub async fn download_file_streaming<F>(
    url: &str,
    dest_path: &Path,
    mut on_progress: F,
) -> Result<()>
where
    F: FnMut(u64, Option<u64>),
{
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        bail!("下载地址不是 HTTP 或 HTTPS 地址。");
    }
    if let Some(parent) = dest_path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("创建下载目录失败：{}", parent.display()))?;
    }

    let mut response = shared_http_client()
        .get(url)
        .timeout(Duration::from_secs(600))
        .send()
        .await
        .context("发起文件下载请求失败")?;

    if !response.status().is_success() {
        bail!("下载文件失败（HTTP {}）。", response.status().as_u16());
    }

    let total_bytes = response.content_length().filter(|&n| n > 0);
    on_progress(0, total_bytes);

    let tmp_path = dest_path.with_extension(format!("download.{}.tmp", Uuid::new_v4()));
    let write_res: Result<()> = async {
        let mut file = File::create(&tmp_path).context("创建下载临时文件失败")?;
        let mut downloaded = 0u64;
        while let Some(chunk) = response.chunk().await.context("读取下载数据流失败")? {
            file.write_all(&chunk).context("写入下载数据失败")?;
            downloaded = downloaded.saturating_add(chunk.len() as u64);
            on_progress(downloaded, total_bytes);
        }
        file.flush().context("刷新下载文件缓冲失败")?;
        Ok(())
    }
    .await;

    if let Err(error) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(error);
    }

    if dest_path.exists() {
        let _ = fs::remove_file(dest_path);
    }
    if let Err(error) = fs::rename(&tmp_path, dest_path) {
        let _ = fs::remove_file(&tmp_path);
        bail!("保存已下载文件失败：{error}");
    }
    Ok(())
}
