//! 模组仓库、事务引擎、压缩归档、原生打包器与分类分组逻辑。

// 组合操作会在同一工作线程内调用仓库与清单写入，整个提交期间保持独占。
static LIBRARY_WRITE: parking_lot::ReentrantMutex<()> = parking_lot::ReentrantMutex::new(());

macro_rules! try_operation {
    ($result:expr) => {
        match $result {
            Ok(value) => value,
            Err(error) => return crate::OperationResult::err(format!("{error:#}")),
        }
    };
}

pub mod archive;
pub mod logic;
pub mod manifest;
pub mod operations;
pub mod packager;
pub mod repository;
pub mod scanner;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModFileEntry {
    pub name: String,
    pub size_bytes: u64,
    pub directory: bool,
    pub children: Vec<ModFileEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubModInfo {
    pub name: String,
    pub size_bytes: u64,
    pub enabled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Installation {
    HardLink,
    Copy,
    NeedsRepair,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModInfo {
    pub name:             String,
    pub source_path:      String,
    pub size_bytes:       u64,
    pub files:            Vec<ModFileEntry>,
    pub imported_at:      String,
    #[serde(default)]
    pub source_url:       Option<String>,
    #[serde(default)]
    pub archive_md5:      Option<String>,
    #[serde(default)]
    pub gamebanana:       Option<modstudio_core::release::GameBananaRelease>,
    pub installed:        bool,
    pub installation:     Option<Installation>,
    pub invalid:          bool,
    #[serde(default)]
    pub random_excluded:  bool,
    pub sub_mods:         Option<Vec<SubModInfo>>,
}

/// 所有模组写操作的统一返回结构。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OperationResult {
    pub success: bool,
    pub message: String,
    pub cancelled: bool,
    pub blocking_game: Option<operations::RunningGame>,
    pub failed_names: Vec<String>,
}

impl OperationResult {
    pub fn ok(message: impl Into<String>) -> Self {
        Self {
            success: true,
            message: message.into(),
            blocking_game: None,
            failed_names: Vec::new(),
            cancelled: false,
        }
    }

    pub fn err(message: impl Into<String>) -> Self {
        Self {
            success: false,
            message: message.into(),
            blocking_game: None,
            failed_names: Vec::new(),
            cancelled: false,
        }
    }

    pub(crate) fn blocked(message: String, process: operations::RunningGame) -> Self {
        Self {
            blocking_game: Some(process),
            ..Self::err(message)
        }
    }

    pub fn cancelled() -> Self {
        Self {
            success: false,
            message: String::new(),
            blocking_game: None,
            failed_names: Vec::new(),
            cancelled: true,
        }
    }
}

/// 支持批量执行的模组操作类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatchModAction {
    Install,
    Uninstall,
    Reinstall,
    Remove,
    MarkInvalid,
    UnmarkInvalid,
}

impl BatchModAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::Install => "安装",
            Self::Uninstall => "卸载",
            Self::Reinstall => "重新安装",
            Self::Remove => "删除",
            Self::MarkInvalid => "标记失效",
            Self::UnmarkInvalid => "取消失效标记",
        }
    }
}
