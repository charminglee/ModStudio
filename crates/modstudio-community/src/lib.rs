//! 社区浏览、下载队列与有道翻译模块（Phase 3 完整实现）。

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DownloadSource {
    GameBanana,
    AyakaMods,
}
