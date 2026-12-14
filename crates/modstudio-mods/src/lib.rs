//! 模组仓库与分类分组引擎（Phase 1 提供完整只读扫描与分类／分组／整合包识别）。

pub mod logic;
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModInfo {
    pub name: String,
    pub source_path: String,
    pub size_bytes: u64,
    pub files: Vec<ModFileEntry>,
    pub imported_at: String,
    pub installed: bool,
    pub invalid: bool,
    pub sub_mods: Option<Vec<SubModInfo>>,
}
