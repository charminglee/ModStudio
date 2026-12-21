//! 双社区核心服务层：GameBanana API v11、本地图片缓存、安全 HTML 白名单 AST、有道大模型 SSE 翻译与 Win32 DPAPI 凭据。

pub mod download_marks;
pub mod gamebanana;
pub mod image_cache;
pub mod rich_html;
pub mod translation_cache;
pub mod updates;
pub mod view_marks;
pub mod youdao;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameBananaAuthor {
    #[serde(default)]
    pub id:          u64,
    pub name:        String,
    pub avatar_url:  String,
    pub profile_url: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameBananaScreenshot {
    pub url: String,
    pub thumbnail_url: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameBananaFile {
    pub id: String,
    pub name: String,
    pub size_bytes: u64,
    pub download_count: u64,
    pub uploaded_at: u64,
    pub version: String,
    pub description: String,
    pub archived: bool,
    pub download_url: String,
    pub md5: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameBananaMod {
    #[serde(default)]
    pub game_id: u64,
    pub id: u64,
    pub name: String,
    pub authors: String,
    pub author: GameBananaAuthor,
    pub game_name: String,
    pub downloads: u64,
    pub likes: u64,
    pub views: u64,
    pub comments: u64,
    pub uploaded_at: u64,
    pub modified_at: u64,
    pub updated_at: u64,
    pub version: String,
    pub description: String,
    pub preview_url: Option<String>,
    pub profile_url: String,
    pub download_url: Option<String>,
    pub install_instructions: String,
    pub files: Vec<GameBananaFile>,
    pub archived_files: Vec<GameBananaFile>,
    pub screenshots: Vec<GameBananaScreenshot>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameBananaChangeItem {
    pub category: String,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameBananaUpdate {
    pub id: String,
    pub name: String,
    pub version: String,
    pub uploaded_at: u64,
    pub modified_at: u64,
    pub description: String,
    pub changes: Vec<GameBananaChangeItem>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameBananaComment {
    pub id: String,
    pub author: GameBananaAuthor,
    pub uploaded_at: u64,
    pub edited_at: u64,
    pub content: String,
    pub replies: Vec<GameBananaComment>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameBananaCommentsPage {
    pub comments: Vec<GameBananaComment>,
    pub next_page: Option<u32>,
}

/// 有道大模型翻译凭据配置状态（永不向 UI 暴露明文密钥）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct YoudaoCredentialsStatus {
    pub configured: bool,
    pub app_id: String,
}

/// 社区下载来源标识。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadSource {
    GameBanana,
    AyakaMods,
}

impl DownloadSource {
    pub fn label(self) -> &'static str {
        match self {
            Self::GameBanana => "GameBanana",
            Self::AyakaMods => "AyakaMods",
        }
    }
}

/// 统一社区下载任务状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadTaskStatus {
    Queued,
    Downloading,
    Importing,
    Installing,
    Partial,
    Skipped,
    Completed,
    Failed,
}

impl DownloadTaskStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Queued => "排队中",
            Self::Downloading => "下载中",
            Self::Importing => "导入中",
            Self::Installing => "安装中",
            Self::Partial => "部分完成",
            Self::Skipped => "已跳过",
            Self::Completed => "已完成",
            Self::Failed => "失败",
        }
    }
}

/// 统一双社区下载任务快照。
#[derive(Debug, Clone)]
pub struct CommunityDownloadTask {
    pub id: String,
    pub source: DownloadSource,
    pub mod_name: String,
    pub file_name: String,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub status: DownloadTaskStatus,
    pub message: String,
}
