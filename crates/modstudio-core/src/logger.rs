//! 应用统一日志中心：同时写入日志文件、保留内存环形缓冲并实时广播至 UI 日志页。

use std::collections::VecDeque;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use tokio::sync::broadcast;

use crate::paths::logs_dir;

const MAX_MEMORY_ENTRIES: usize = 2000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogLevel {
    Debug,
    Info,
    Warning,
    Error,
}

impl LogLevel {
    pub fn as_tag(self) -> &'static str {
        match self {
            Self::Debug => "DEBUG",
            Self::Info => "INFO",
            Self::Warning => "WARN",
            Self::Error => "ERROR",
        }
    }
}

#[derive(Debug, Clone)]
pub struct LogEntry {
    pub level: LogLevel,
    pub message: String,
    pub timestamp: String,
}

struct LoggerInner {
    file_path: PathBuf,
    entries: VecDeque<LogEntry>,
}

/// 全局应用日志总线。
pub struct AppLogger {
    inner: Mutex<LoggerInner>,
    tx: broadcast::Sender<LogEntry>,
}

static GLOBAL_LOGGER: OnceLock<AppLogger> = OnceLock::new();

impl AppLogger {
    pub fn global() -> &'static Self {
        GLOBAL_LOGGER.get_or_init(|| {
            let dir = logs_dir();
            let _ = fs::create_dir_all(&dir);
            let file_path = dir.join("NteModManager.log");
            let (tx, _) = broadcast::channel(256);
            Self {
                inner: Mutex::new(LoggerInner {
                    file_path,
                    entries: VecDeque::with_capacity(256),
                }),
                tx,
            }
        })
    }

    pub fn log_file_path(&self) -> PathBuf {
        self.inner
            .lock()
            .map(|guard| guard.file_path.clone())
            .unwrap_or_else(|_| logs_dir().join("NteModManager.log"))
    }

    pub fn subscribe(&self) -> broadcast::Receiver<LogEntry> {
        self.tx.subscribe()
    }

    pub fn snapshot(&self) -> Vec<LogEntry> {
        self.inner
            .lock()
            .map(|guard| guard.entries.iter().cloned().collect())
            .unwrap_or_default()
    }

    pub fn record(&self, level: LogLevel, message: impl Into<String>) {
        let message = message.into();
        let entry = LogEntry {
            level,
            message: message.clone(),
            timestamp: format_timestamp_hms(),
        };

        if let Ok(mut guard) = self.inner.lock() {
            if guard.entries.len() >= MAX_MEMORY_ENTRIES {
                guard.entries.pop_front();
            }
            guard.entries.push_back(entry.clone());
            if let Ok(mut file) = OpenOptions::new()
                .create(true)
                .append(true)
                .open(&guard.file_path)
            {
                let _ = writeln!(
                    file,
                    "[{}] [{}] {}",
                    entry.timestamp,
                    level.as_tag(),
                    message
                );
            }
        }

        let _ = self.tx.send(entry);
        match level {
            LogLevel::Debug => tracing::debug!("{message}"),
            LogLevel::Info => tracing::info!("{message}"),
            LogLevel::Warning => tracing::warn!("{message}"),
            LogLevel::Error => tracing::error!("{message}"),
        }
    }

    pub fn info(&self, message: impl Into<String>) {
        self.record(LogLevel::Info, message);
    }

    pub fn warning(&self, message: impl Into<String>) {
        self.record(LogLevel::Warning, message);
    }

    pub fn error(&self, message: impl Into<String>) {
        self.record(LogLevel::Error, message);
    }

    pub fn debug(&self, message: impl Into<String>) {
        self.record(LogLevel::Debug, message);
    }
}

fn format_timestamp_hms() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    // 简化 UTC+8 本地时分秒展示，零重型时区表依赖。
    let local_secs = (secs + 8 * 3600) % 86_400;
    let hours = local_secs / 3600;
    let minutes = (local_secs % 3600) / 60;
    let seconds = local_secs % 60;
    format!("{hours:02}:{minutes:02}:{seconds:02}")
}
