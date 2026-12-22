//! GameBanana 客户端：模组列表、用户点赞、详情、更新日志、嵌套评论与流式文件下载。

use std::borrow::Cow;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::{Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use modstudio_core::logger::AppLogger;
use reqwest::header::{ACCEPT_ENCODING, CONTENT_RANGE, ETAG, IF_RANGE, RANGE};
use reqwest::{Client, Response, StatusCode};
use serde_json::Value;
use tempfile::NamedTempFile;
use url::Url;

use crate::rich_html::extract_plain_text;
use crate::{
    GameBananaAuthor, GameBananaChangeItem, GameBananaComment, GameBananaCommentsPage,
    GameBananaFile, GameBananaMod, GameBananaScreenshot, GameBananaUpdate,
};

const API_BASE: &str = "https://api.gamebanana.com";
const APIV11_BASE: &str = "https://gamebanana.com/apiv11";
const POST_STATUS_TRASHED: u64 = 3;

const MOD_FIELDS: &str = concat!(
    "name,userid,Owner().name,authors,Credits().aAuthors(),Credits().ssvAuthorNames(),Game().name,",
    "downloads,likes,views,postcount,date,udate,description,Files().aFiles(),Preview().sSubFeedImageUrl(),",
    "Url().sDownloadUrl(),Url().sProfileUrl(),install_instructions"
);

pub(crate) fn shared_http_client() -> &'static Client {
    static CLIENT: OnceLock<Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        Client::builder()
            .user_agent("ModStudio/0.1 (Windows)")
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

fn parse_author_entries(value: &Value) -> impl Iterator<Item=Cow<'_, str>> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.as_array()?.first()?.as_str())
        .map(extract_plain_text)
}

fn join_unique_authors(names: impl Iterator<Item=impl AsRef<str>>) -> Option<String> {
    let mut seen = HashSet::new();
    let mut authors = String::new();
    for name in names {
        let name = name.as_ref().trim();
        if name.is_empty() || !seen.insert(name.to_lowercase()) {
            continue;
        }
        if !authors.is_empty() {
            authors.push('、');
        }
        authors.push_str(name);
    }
    (!authors.is_empty()).then_some(authors)
}

fn parse_authors(
    author_entries: Option<&Value>,
    author_names: Option<&Value>,
    legacy_authors: Option<&Value>,
) -> String {
    if let Some(names) = join_unique_authors(author_entries.into_iter().flat_map(parse_author_entries)) {
        return names;
    }
    let parse_text =
        |text: &str| join_unique_authors(extract_plain_text(text).split(['、', '，', ',', '；', ';', '\n']));
    if let Some(names) = author_names.and_then(Value::as_str).and_then(parse_text) {
        return names;
    }
    if let Some(Value::String(raw)) = legacy_authors {
        let names = match serde_json::from_str::<Value>(raw) {
            Ok(Value::Object(groups)) => join_unique_authors(groups.values().flat_map(parse_author_entries)),
            _ => parse_text(raw),
        };
        if let Some(names) = names {
            return names;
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
            ..Default::default()
        };
    };
    let name = as_string(obj.get("_sName"));
    GameBananaAuthor {
        id: as_u64(obj.get("_idRow")),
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

pub async fn get_member_id(username: &str) -> Result<u64> {
    let username = username.trim();
    if username.is_empty() {
        bail!("GameBanana 用户名不能为空。");
    }
    let response = request_json("/Core/Member/Identify", &[("username", username.to_owned())]).await?;
    if response.get(0) == Some(&Value::Bool(false)) {
        bail!("未找到该 GameBanana 用户，请检查用户名。");
    }
    let id = as_u64(response.get(0));
    if id == 0 {
        bail!("GameBanana 用户编号无效。");
    }
    Ok(id)
}

/// 返回本页的模组编号和下一页页码。点赞列表混有工具、教程等其他投稿。
pub async fn list_liked_mods(member_id: u64, page: u32) -> Result<(Vec<u64>, Option<u32>)> {
    let page = page.max(1);
    // 公开点赞列表会缓存十分钟，不能让旧分页覆盖刚确认的点赞或取消点赞。
    let timestamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis();
    let response = request_json(
        &format!("/Member/{member_id}/LikedSubmissions"),
        &[("_nPage", page.to_string()), ("_", timestamp.to_string())],
    )
    .await?;
    parse_liked_mods(&response, page)
}

fn parse_liked_mods(response: &Value, page: u32) -> Result<(Vec<u64>, Option<u32>)> {
    let records = response
        .get("_aRecords")
        .and_then(Value::as_array)
        .context("GameBanana 点赞列表格式无效。")?;
    let meta = &response["_aMetadata"];
    let total = as_u64(meta.get("_nRecordCount"));
    let per_page = as_u64(meta.get("_nPerpage"));
    let complete = records.is_empty()
        || meta["_bIsComplete"]
            .as_bool()
            .context("GameBanana 点赞分页信息无效。")?
        || (total > 0 && per_page > 0 && u64::from(page) >= total.div_ceil(per_page));
    let ids = records
        .iter()
        .filter(|row| row["_sModelName"] == "Mod")
        .map(|row| as_u64(row.get("_idRow")))
        .filter(|&id| id != 0)
        .collect();
    Ok((ids, if complete { None } else { page.checked_add(1) }))
}

#[derive(Debug, Clone)]

pub struct ModSearchHit {
    pub id:     u64,
    pub name:   String,
    pub author: String,
}

pub async fn search_mods(game_id: u64, name: &str, page: u32) -> Result<(Vec<ModSearchHit>, Option<u32>)> {

    let name = name.trim();

    // GameBanana 用逗号分隔筛选参数。用最长片段查询，再按完整名称筛选。
    let fragment = name
        .split(',')
        .map(str::trim)
        .max_by_key(|part| part.len())
        .unwrap_or_default();

    if fragment.is_empty() || game_id == 0 {

        return Ok((Vec::new(), None));
    }

    let page = page.max(1);

    let response = request_json(
        "/Mod/Index",
        &[
            ("_aFilters[Generic_Game]", game_id.to_string()),
            ("_aFilters[Generic_Name]", format!("contains,{fragment}")),
            ("_nPage", page.to_string()),
            ("_nPerpage", "15".to_string()),
        ],
    )
    .await?;

    parse_mod_search(&response, game_id, name, page)
}

fn parse_mod_search(
    response: &Value,
    game_id: u64,
    query: &str,
    page: u32,
) -> Result<(Vec<ModSearchHit>, Option<u32>)> {

    let records = response["_aRecords"]
        .as_array()
        .context("GameBanana 模组搜索结果格式无效。")?;

    let complete = records.is_empty()
        || response["_aMetadata"]["_bIsComplete"]
            .as_bool()
            .context("GameBanana 模组搜索分页信息无效。")?;

    let query = query.to_lowercase();

    let hits = records
        .iter()
        .filter(|row| row["_sModelName"] == "Mod" && as_u64(row["_aGame"].get("_idRow")) == game_id)
        .filter_map(|row| {

            let id = as_u64(row.get("_idRow"));

            let name = row["_sName"].as_str()?.trim();

            (id > 0 && name.to_lowercase().contains(&query)).then(|| ModSearchHit {
                id,
                name: name.to_owned(),
                author: parse_author(row.get("_aSubmitter")).name,
            })
        })
        .collect();

    Ok((hits, if complete { None } else { page.checked_add(1) }))
}

/// 获取指定游戏的模组列表（默认每页约 15 条，自动并发拉取摘要）。
pub async fn list_mods(game_id: u64, page: u32) -> Result<Vec<GameBananaMod>> {
    let page_num = page.max(1);
    let rows = request_json(
        "/Core/List/New",
        &[
            ("itemtype", "Mod".to_string()),
            ("gameid", game_id.to_string()),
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

    if ids.is_empty() {
        return Ok(Vec::new());
    }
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
    if mods.is_empty() {
        bail!("未能获取本页模组摘要，请重试");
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
            id: as_u64(obj.get("userid")),
            name: as_string(obj.get("Owner().name")),
            ..Default::default()
        },
        authors,
        game_id: 0,
        game_name: as_string(obj.get("Game().name")),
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

    let credits = obj
        .get("_aCredits")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|group| group.get("_aAuthors")?.as_array())
        .flatten()
        .filter_map(|entry| entry.get("_sName")?.as_str())
        .map(extract_plain_text);
    let author = parse_author(obj.get("_aSubmitter"));
    let authors = join_unique_authors(credits).unwrap_or_else(|| extract_plain_text(&author.name).trim().to_owned());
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
        game_id: as_u64(obj.get("_aGame").and_then(|game| game.get("_idRow"))),
        game_name: String::new(),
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

fn download_request(url: &str) -> reqwest::RequestBuilder {
    shared_http_client()
        .get(url)
        .header(ACCEPT_ENCODING, "identity")
        .timeout(Duration::from_secs(600))
}

fn range_total(response: &Response, start: u64, end: u64) -> Option<u64> {
    if response.status() != StatusCode::PARTIAL_CONTENT {
        return None;
    }
    let range = response.headers().get(CONTENT_RANGE)?.to_str().ok()?;
    let (bounds, total) = range.split_once('/')?;
    let total = total.parse().ok()?;
    (bounds == format!("bytes {start}-{end}") && end < total).then_some(total)
}

const FIRST_PART: u64 = 4 * 1024 * 1024;

fn download_parts(total: u64) -> impl Iterator<Item = (u64, u64)> {
    let size = total
        .saturating_sub(FIRST_PART)
        .div_ceil(3)
        .clamp(1, FIRST_PART);
    (FIRST_PART..total)
        .step_by(size as usize)
        .map(move |start| (start, start + (total - start).min(size) - 1))
}

async fn write_response(
    mut response: Response,
    writer: &mut fs::File,
    expected: Option<u64>,
    mut progress: impl FnMut(u64),
) -> Result<()> {
    let mut received = 0;
    while let Some(chunk) = response.chunk().await.context("读取下载数据流失败")? {
        let bytes = chunk.len() as u64;
        received += bytes;
        if expected.is_some_and(|n| received > n) {
            bail!("下载数据超出预期长度。");
        }
        writer.write_all(&chunk).context("写入下载数据失败")?;
        progress(bytes);
    }
    if expected.is_some_and(|n| received != n) {
        bail!("下载数据不完整。");
    }
    Ok(())
}

async fn download_ranges(
    url: &str,
    file: &NamedTempFile,
    on_progress: &mut impl FnMut(u64, Option<u64>),
) -> Result<Option<Response>> {
    let probe = download_request(url)
        .header(RANGE, format!("bytes=0-{}", FIRST_PART - 1))
        .send()
        .await
        .context("请求首段数据失败")?;
    if probe.status() == StatusCode::OK {
        return Ok(Some(probe));
    }
    let length = probe.content_length().unwrap_or(FIRST_PART);
    let end = length.checked_sub(1).context("首段数据为空。")?;
    let total = range_total(&probe, 0, end).context("服务器未提供有效的分段信息。")?;
    if length != FIRST_PART.min(total) {
        bail!("首段数据长度不正确。");
    }
    if length == total && probe.content_length().is_some() {
        return Ok(Some(probe));
    }
    if total <= FIRST_PART {
        bail!("首段缺少长度信息。");
    }
    let etag = probe
        .headers()
        .get(ETAG)
        .filter(|v| {
            v.len() >= 2 && v.as_bytes().starts_with(b"\"") && v.as_bytes().ends_with(b"\"")
        })
        .context("服务器未提供强实体标签。")?
        .clone();
    let url = probe.url().clone();

    AppLogger::global().info(format!("GameBanana 使用 4 路并发下载，共 {total} 字节。"));
    on_progress(0, Some(total));
    let mut downloaded = 0;
    let progress = Mutex::new(|bytes| {
        downloaded += bytes;
        on_progress(downloaded, Some(total));
    });
    let parts = Mutex::new(download_parts(total));
    let worker = async |first: Option<Response>| -> Result<()> {
        let mut writer = file.reopen().context("打开下载分段失败")?;
        let report = |bytes| progress.lock().unwrap()(bytes);
        if let Some(response) = first {
            write_response(response, &mut writer, Some(FIRST_PART), report).await?;
        }
        loop {
            let Some((start, end)) = parts.lock().unwrap().next() else {
                return Ok(());
            };
            let response = download_request(url.as_str())
                .header(RANGE, format!("bytes={start}-{end}"))
                .header(IF_RANGE, &etag)
                .send()
                .await
                .context("请求下载分段失败")?;
            if range_total(&response, start, end) != Some(total)
                || response.headers().get(ETAG) != Some(&etag)
            {
                bail!("服务器返回的分段范围或文件版本不一致。");
            }
            writer
                .seek(SeekFrom::Start(start))
                .context("定位下载分段失败")?;
            write_response(response, &mut writer, Some(end - start + 1), report).await?;
        }
    };
    tokio::try_join!(
        worker(Some(probe)),
        worker(None),
        worker(None),
        worker(None)
    )?;
    Ok(None)
}

pub async fn download_file_streaming(
    url: &str,
    dest_path: &Path,
    mut on_progress: impl FnMut(u64, Option<u64>),
) -> Result<()> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        bail!("下载地址不是 HTTP 或 HTTPS 地址。");
    }
    let parent = dest_path.parent().context("下载路径缺少文件名。")?;
    fs::create_dir_all(parent)
        .with_context(|| format!("创建下载目录失败：{}", parent.display()))?;
    let mut file = NamedTempFile::new_in(parent).context("创建下载临时文件失败")?;
    let full = match download_ranges(url, &file, &mut on_progress).await {
        Ok(response) => response,
        Err(err) => {
            if err.downcast_ref::<std::io::Error>().is_some() {
                return Err(err);
            }
            AppLogger::global().info(format!("改用单连接下载，原因：{err:#}"));
            file.as_file().set_len(0).context("重置下载临时文件失败")?;
            let response = download_request(url)
                .send()
                .await
                .context("发起文件下载请求失败")?;
            if response.status() != StatusCode::OK {
                bail!("下载文件失败（HTTP {}）。", response.status().as_u16());
            }
            Some(response)
        }
    };
    if let Some(response) = full {
        let total = response.content_length();
        on_progress(0, total);
        let mut downloaded = 0;
        write_response(response, file.as_file_mut(), total, |bytes| {
            downloaded += bytes;
            on_progress(downloaded, total);
        })
        .await?;
    }
    file.persist(dest_path).context("保存已下载文件失败")?;
    Ok(())
}

#[cfg(test)]
#[path = "tests/gamebanana.rs"]
mod tests;
