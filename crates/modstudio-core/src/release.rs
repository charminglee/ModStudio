use serde::{Deserialize, Serialize};

/// 与本地模组实例绑定的文件快照。下载地址由社区实时获取。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameBananaRelease {
    pub mod_id:          u64,
    pub file_id:         String,
    pub file_name:       String,
    pub version:         String,
    pub uploaded_at:     u64,
    pub md5:             Option<String>,
    pub archive_hash:    Option<String>,
    pub source_hash:     String,
    pub ignored_release: Option<String>,
}

impl GameBananaRelease {
    pub fn label(&self) -> &str {
        if self.version.trim().is_empty() {
            &self.file_name
        } else {
            &self.version
        }
    }
}
