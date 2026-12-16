//! 原生游戏资源索引、快照对比、CUE4Parse 四合一预览与事务性导出。

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::io::Write as _;
use std::os::windows::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result, bail};
use modstudio_core::config::AppConfigData;
use modstudio_core::logger::AppLogger;
use modstudio_core::paths::cache_dir;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use uuid::Uuid;

use crate::tools::{cue4parse_executable, default_usmap_path, oodle_dll_path};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetMode {
    All,
    Effective,
    New,
    Modified,
}

impl AssetMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Effective => "当前生效",
            Self::All => "全部包体",
            Self::New => "相对快照新增",
            Self::Modified => "相对快照变更",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AssetExportKind {
    Texture,
    Model,
    Blueprint,
    Animation,
    Audio,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetPreviewMode {
    Auto,
    Json,
    Blueprint,
}

impl AssetPreviewMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Json => "json",
            Self::Blueprint => "blueprint",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetEntry {
    pub path: String,
    pub archive: String,
    pub size: u64,
    pub encrypted: bool,
    pub order: i64,
    #[serde(default)]
    pub asset_class: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct AssetQuery {
    pub mode: Option<AssetMode>,
    pub archives: Vec<String>,
    pub snapshot: String,
    pub search: String,
    pub directory: String,
    pub only_ht_content: bool,
}

#[derive(Debug, Clone, Default)]
pub struct AssetDirectory {
    pub total_matches: usize,
    pub folders: Vec<String>,
    pub rows: Vec<AssetEntry>,
}

#[derive(Debug, Clone, Default)]
pub struct AssetIndexSummary {
    pub total_count: usize,
    pub effective_count: usize,
    pub archives: Vec<String>,
    pub snapshots: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetPreviewFormat {
    Texture,
    Model,
    Json,
    Blueprint,
}

#[derive(Debug, Clone)]
pub struct AssetPreview {
    pub format: AssetPreviewFormat,
    pub name: String,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, Default)]
pub struct AssetExportResult {
    pub directory: PathBuf,
    pub exported: usize,
    pub failures: Vec<String>,
}

#[derive(Debug, Serialize)]
struct ParseExportItem<'a> {
    path: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    kind: Option<AssetExportKind>,
}

#[derive(Debug, Serialize)]
struct ParseRequest<'a> {
    action: &'a str,
    preview: bool,
    paks: String,
    output: String,
    key: &'a str,
    mapping: String,
    oodle: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    path: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    archive: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    items: Option<&'a [ParseExportItem<'a>]>,
}

#[derive(Debug, Deserialize)]
struct ParseExportReport {
    #[serde(default)]
    exported: usize,
    #[serde(default)]
    failures: Vec<String>,
}

pub fn is_blueprint_class(asset_class: Option<&str>) -> bool {
    let Some(c) = asset_class else {
        return false;
    };
    let lower = c.to_ascii_lowercase();
    lower.ends_with("blueprint")
        || lower.ends_with("blueprintgeneratedclass")
        || lower.ends_with("blueprintfunctionlibrary")
        || lower.ends_with("blueprintinterface")
}

pub fn asset_export_kind(entry: &AssetEntry) -> Option<AssetExportKind> {
    let class = entry.asset_class.as_deref().unwrap_or("");
    if is_blueprint_class(entry.asset_class.as_deref()) {
        return Some(AssetExportKind::Blueprint);
    }
    if class.starts_with("Texture")
        || class.starts_with("VirtualTexture")
        || class.starts_with("LightMapTexture")
        || class.starts_with("ShadowMapTexture")
    {
        return Some(AssetExportKind::Texture);
    }
    if matches!(class, "StaticMesh" | "SkeletalMesh" | "GeometryCollection") {
        return Some(AssetExportKind::Model);
    }
    if class.starts_with("AnimSequence")
        || class.starts_with("AnimMontage")
        || class.starts_with("AnimComposite")
        || class.starts_with("AnimStreamable")
        || class.starts_with("BlendSpace")
        || class.starts_with("AimOffsetBlendSpace")
        || class.starts_with("PoseAsset")
    {
        return Some(AssetExportKind::Animation);
    }
    let lower_path = entry.path.to_ascii_lowercase();
    if class.starts_with("SoundWave")
        || class.starts_with("SoundNodeWave")
        || class.starts_with("AkMediaAsset")
        || [
            ".wav", ".wem", ".ogg", ".mp3", ".flac", ".opus", ".aac", ".acb", ".awb",
        ]
        .iter()
        .any(|ext| lower_path.ends_with(ext))
    {
        return Some(AssetExportKind::Audio);
    }
    None
}

/// 遮蔽错误文本中的 64 位十六进制 AES 密钥，防止写入日志或提示。
pub fn redact_aes_key(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < bytes.len() {
        let prefix = if i + 2 <= bytes.len()
            && bytes[i] == b'0'
            && (bytes[i + 1] == b'x' || bytes[i + 1] == b'X')
        {
            2
        } else {
            0
        };
        let start = i + prefix;
        if start + 64 <= bytes.len()
            && bytes[start..start + 64]
                .iter()
                .all(|b| b.is_ascii_hexdigit())
        {
            out.push_str("〔已隐藏〕");
            i = start + 64;
            continue;
        }
        let ch = text[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

pub fn game_paks_dir(config: &AppConfigData) -> PathBuf {
    PathBuf::from(&config.paks_directory)
}

pub fn asset_cache_root(config: &AppConfigData) -> PathBuf {
    let paks = game_paks_dir(config);
    let key = paks
        .to_string_lossy()
        .replace('\\', "/")
        .to_ascii_lowercase();
    let key = if config.game.id == "nte" {
        key
    } else {
        format!("{}/{}", config.game.id, key)
    };
    let digest = Sha256::digest(key.as_bytes());
    let mut hex = String::with_capacity(64);
    for b in digest {
        hex.push_str(&format!("{b:02x}"));
    }
    cache_dir().join("assets").join(hex)
}

pub fn list_game_archives(config: &AppConfigData) -> Vec<String> {
    if !Path::new(&config.paks_directory).is_absolute() {
        return Vec::new();
    }
    let paks = game_paks_dir(config);
    let Some(content_dir) = paks.parent() else {
        return Vec::new();
    };
    let mut archives = Vec::new();
    let Some(base) = paks.file_name().and_then(|name| name.to_str()) else {
        return archives;
    };
    for dir_name in [base, "PatchPaks", "TagPatchPaks"] {
        let folder = content_dir.join(dir_name);
        let Ok(entries) = fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            let lower = name.to_ascii_lowercase();
            if entry.path().is_file()
                && (lower.ends_with(".pak") || lower.ends_with(".utoc"))
                && lower != "global.utoc"
            {
                archives.push(format!("{dir_name}/{name}"));
            }
        }
    }
    archives.sort();
    archives
}

pub fn list_snapshots(config: &AppConfigData) -> Vec<String> {
    let root = asset_cache_root(config);
    let Ok(entries) = fs::read_dir(&root) else {
        return Vec::new();
    };
    let mut list: Vec<String> = entries
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|name| name.ends_with(".snapshot.json"))
        .collect();
    list.sort();
    list.reverse();
    list
}

fn invoke_cue4parse(
    config: &AppConfigData,
    action: &str,
    output_dir: &Path,
    entry_path: Option<&str>,
    entry_archive: Option<&str>,
    preview: bool,
    items: Option<&[ParseExportItem<'_>]>,
) -> Result<()> {
    let tool = cue4parse_executable()?;
    let mapping = if config.workbench_mapping.trim().is_empty() {
        default_usmap_path(&config.game.default_mapping)?
    } else {
        PathBuf::from(config.workbench_mapping.trim())
    };
    let oodle = oodle_dll_path()?;
    let request = ParseRequest {
        action,
        preview,
        paks: game_paks_dir(config).display().to_string(),
        output: output_dir.display().to_string(),
        key: config.workbench_aes_key.trim(),
        mapping: mapping.display().to_string(),
        oodle: oodle.display().to_string(),
        path: entry_path,
        archive: entry_archive,
        items,
    };
    let payload = serde_json::to_vec(&request).context("序列化解析器请求失败")?;

    let mut child = Command::new(&tool)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("启动资源解析器失败：{}", tool.display()))?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(&payload)
            .context("向资源解析器写入请求失败")?;
    }

    let output = child.wait_with_output().context("等待资源解析器退出失败")?;
    if output.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    let cleaned = redact_aes_key(stderr.trim());
    let detail = if cleaned.is_empty() {
        format!("解析器异常退出（退出码 {:?}）。", output.status.code())
    } else {
        cleaned
    };
    AppLogger::global().error(format!("资源解析失败：{detail}"));
    bail!("{detail}")
}

/// 按路径去重保留最高加载优先级的生效资产映射。
pub fn compute_effective_assets(rows: &[AssetEntry]) -> HashMap<String, AssetEntry> {
    let mut map: HashMap<String, AssetEntry> = HashMap::with_capacity(rows.len());
    for row in rows {
        let key = row.path.to_ascii_lowercase();
        let replace = match map.get(&key) {
            Some(prev) => prev.order <= row.order,
            None => true,
        };
        if replace {
            map.insert(key, row.clone());
        }
    }
    map
}

struct Baseline {
    path: PathBuf,
    entries: Arc<HashMap<String, AssetEntry>>,
}

/// 内存索引状态：承载全部索引条目、去重生效集合与缓存基线快照。
#[derive(Default)]
pub struct AssetIndexCache {
    pub rows: Vec<AssetEntry>,
    pub effective: Vec<AssetEntry>,
    baseline: Mutex<Option<Baseline>>,
}

impl AssetIndexCache {
    /// 调用 CUE4Parse 建立完整游戏资源索引。
    pub fn rebuild(&mut self, config: &AppConfigData) -> Result<AssetIndexSummary> {
        let root = asset_cache_root(config);
        fs::create_dir_all(&root).context("创建资源索引缓存目录失败")?;
        let stage = tempfile::Builder::new()
            .prefix("index-")
            .tempdir_in(&root)
            .context("创建临时索引目录失败")?;

        AppLogger::global().info("正在建立原生游戏资源索引……");
        invoke_cue4parse(config, "index", stage.path(), None, None, false, None)?;
        let raw = fs::read_to_string(stage.path().join("index.json"))
            .context("读取 CUE4Parse 生成的 index.json 失败")?;
        let mut rows: Vec<AssetEntry> =
            serde_json::from_str(&raw).context("解析 index.json 失败")?;
        rows.sort_by(|a, b| a.path.cmp(&b.path).then_with(|| a.archive.cmp(&b.archive)));

        let mut effective: Vec<AssetEntry> =
            compute_effective_assets(&rows).into_values().collect();
        effective.sort_by(|a, b| a.path.cmp(&b.path));

        AppLogger::global().info(format!(
            "原生资源索引已就绪：总计 {} 条，生效 {} 条",
            rows.len(),
            effective.len()
        ));
        self.rows = rows;
        self.effective = effective;

        Ok(AssetIndexSummary {
            total_count: self.rows.len(),
            effective_count: self.effective.len(),
            archives: list_game_archives(config),
            snapshots: list_snapshots(config),
        })
    }

    /// 将当前生效索引保存为不可变 JSON 快照（供后续版本更新对比新增与变更）。
    pub fn save_snapshot(&self, config: &AppConfigData) -> Result<String> {
        if self.effective.is_empty() {
            bail!("请先建立资源索引。");
        }
        let root = asset_cache_root(config);
        fs::create_dir_all(&root)?;
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let short_id = &Uuid::new_v4().simple().to_string()[..8];
        let file_name = format!("{ts}-{short_id}.snapshot.json");
        let target = root.join(&file_name);
        let tmp = root.join(format!("{file_name}.part"));
        let bytes = serde_json::to_vec(&self.effective).context("序列化快照失败")?;
        fs::write(&tmp, &bytes).context("写入临时快照失败")?;
        if let Err(error) = fs::rename(&tmp, &target) {
            let _ = fs::remove_file(&tmp);
            bail!("保存快照失败：{error}");
        }
        AppLogger::global().info(format!("已保存资源索引快照：{file_name}"));
        Ok(file_name)
    }

    fn baseline(
        &self,
        config: &AppConfigData,
        snapshot: &str,
    ) -> Result<Arc<HashMap<String, AssetEntry>>> {
        if snapshot.trim().is_empty() {
            bail!("请先选择一个对比快照。");
        }
        if snapshot.contains('/') || snapshot.contains('\\') || snapshot.contains("..") {
            bail!("快照文件名无效。");
        }
        let file = asset_cache_root(config).join(snapshot);
        if let Some(baseline) = self
            .baseline
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            && baseline.path == file
        {
            return Ok(baseline.entries.clone());
        }
        let raw = fs::read_to_string(&file)
            .with_context(|| format!("读取对比快照失败：{}", file.display()))?;
        let entries: Vec<AssetEntry> = serde_json::from_str(&raw).context("解析对比快照失败")?;
        let entries = Arc::new(compute_effective_assets(&entries));
        *self.baseline.lock().unwrap_or_else(|e| e.into_inner()) = Some(Baseline {
            path: file,
            entries: entries.clone(),
        });
        Ok(entries)
    }

    /// 按目录、包体、关键词与快照差异查询当前目录层级的子目录与文件。
    pub fn query(&self, config: &AppConfigData, query: &AssetQuery) -> Result<AssetDirectory> {
        let mode = query.mode.unwrap_or(AssetMode::Effective);
        let baseline = if matches!(mode, AssetMode::New | AssetMode::Modified) {
            self.baseline(config, &query.snapshot)?
        } else {
            Arc::default()
        };
        let source: &[AssetEntry] = match mode {
            AssetMode::All => &self.rows,
            AssetMode::Effective | AssetMode::New | AssetMode::Modified => &self.effective,
        };
        let archive_filter: HashSet<&str> = query.archives.iter().map(String::as_str).collect();
        let term = query.search.trim().to_ascii_lowercase();
        let dir_clean = query.directory.trim_matches('/');
        let prefix = if dir_clean.is_empty() {
            String::new()
        } else {
            format!("{dir_clean}/")
        };

        let mut folders = BTreeSet::new();
        let mut files = Vec::new();
        let mut total_matches = 0usize;

        let project_prefix = format!("{}/content/", config.game.project.to_ascii_lowercase());
        for row in source {
            let tree_path = row.path.trim_start_matches('/');
            if !tree_path.starts_with(&prefix) {
                continue;
            }
            if !archive_filter.is_empty() && !archive_filter.contains(row.archive.as_str()) {
                continue;
            }
            let lower_path = tree_path.to_ascii_lowercase();
            if query.only_ht_content && !lower_path.starts_with(&project_prefix) {
                continue;
            }
            if !term.is_empty() && !lower_path.contains(&term) {
                continue;
            }
            match mode {
                AssetMode::New => {
                    if baseline.contains_key(&row.path.to_ascii_lowercase()) {
                        continue;
                    }
                }
                AssetMode::Modified => {
                    let Some(old) = baseline.get(&row.path.to_ascii_lowercase()) else {
                        continue;
                    };
                    if old.size == row.size && old.encrypted == row.encrypted {
                        continue;
                    }
                }
                _ => {}
            }

            total_matches += 1;
            let rest = &tree_path[prefix.len()..];
            if let Some(slash) = rest.find('/') {
                let folder_path = format!("{prefix}{}", &rest[..slash]);
                folders.insert(folder_path);
            } else {
                files.push(row.clone());
            }
        }

        Ok(AssetDirectory {
            total_matches,
            folders: folders.into_iter().collect(),
            rows: files,
        })
    }
}

/// 预览单个游戏资源（自动识别 GLB 3D 模型、PNG 贴图、JSON 元数据或蓝图反编译代码）。
pub fn preview_asset(
    config: &AppConfigData,
    entry: &AssetEntry,
    mode: AssetPreviewMode,
) -> Result<AssetPreview> {
    let root = asset_cache_root(config);
    fs::create_dir_all(&root)?;
    let stage = tempfile::Builder::new()
        .prefix("preview-")
        .tempdir_in(&root)
        .context("创建临时预览目录失败")?;

    invoke_cue4parse(
        config,
        mode.as_str(),
        stage.path(),
        Some(&entry.path),
        Some(&entry.archive),
        true,
        None,
    )?;

    let files = collect_files_recursive(stage.path())?;
    for (ext, format) in [
        (".glb", AssetPreviewFormat::Model),
        (".png", AssetPreviewFormat::Texture),
        (".json", AssetPreviewFormat::Json),
        (".txt", AssetPreviewFormat::Blueprint),
    ] {
        if let Some(found) = files.iter().find(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.to_ascii_lowercase().ends_with(ext))
        }) {
            let name = found
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            let bytes = fs::read(found).context("读取预览输出文件失败")?;
            return Ok(AssetPreview {
                format,
                name,
                bytes,
            });
        }
    }

    bail!("资源中没有可预览的对象。")
}

/// 为游戏内 Spine 提取解码单张 UE Texture2D 为 PNG 字节。
pub fn decode_game_texture(config: &AppConfigData, asset_path: &str) -> Result<Vec<u8>> {
    let root = asset_cache_root(config);
    fs::create_dir_all(&root)?;
    let stage = tempfile::Builder::new()
        .prefix("spine-tex-")
        .tempdir_in(&root)?;

    invoke_cue4parse(
        config,
        "texture",
        stage.path(),
        Some(asset_path),
        None,
        true,
        None,
    )?;

    let files = collect_files_recursive(stage.path())?;
    let Some(png) = files.iter().find(|p| {
        p.extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("png"))
    }) else {
        bail!("游戏资源中没有可解码的贴图。");
    };
    fs::read(png).context("读取解码后的 PNG 贴图失败")
}

/// 事务性批量导出选中资源至目标目录（带原文件备份与失败倒序回滚）。
pub fn export_assets(
    config: &AppConfigData,
    entries: &[AssetEntry],
    target_root: &Path,
) -> Result<AssetExportResult> {
    if entries.is_empty() {
        bail!("没有选择需要导出的资源。");
    }
    fs::create_dir_all(target_root)
        .with_context(|| format!("创建导出目录失败：{}", target_root.display()))?;

    let mut groups: HashMap<&str, Vec<&AssetEntry>> = HashMap::new();
    for entry in entries {
        groups
            .entry(entry.archive.as_str())
            .or_default()
            .push(entry);
    }

    let stage = tempfile::Builder::new()
        .prefix(".ntemm-export-")
        .tempdir_in(target_root)
        .context("创建临时导出区失败")?;
    let organized = stage.path().join("organized");
    fs::create_dir_all(&organized)?;

    let mut exported = 0usize;
    let mut failures = Vec::new();
    let multi_archive = groups.len() > 1;
    AppLogger::global().info(format!("正在导出 {} 项游戏资源……", entries.len()));

    for (archive, group_entries) in groups {
        let parsed_dir = stage.path().join("parsed").join(archive.replace('/', "_"));
        fs::create_dir_all(&parsed_dir)?;
        let req_items: Vec<ParseExportItem<'_>> = group_entries
            .iter()
            .map(|e| ParseExportItem {
                path: &e.path,
                kind: asset_export_kind(e),
            })
            .collect();

        invoke_cue4parse(
            config,
            "export",
            &parsed_dir,
            None,
            Some(archive),
            false,
            Some(&req_items),
        )?;

        let report_path = parsed_dir.join(".ntemm-export.json");
        if let Ok(raw) = fs::read_to_string(&report_path)
            && let Ok(rep) = serde_json::from_str::<ParseExportReport>(&raw)
        {
            exported += rep.exported;
            for f in rep.failures {
                let msg = format!("{archive}／{f}");
                AppLogger::global().error(format!("资源导出失败：{msg}"));
                failures.push(msg);
            }
        }

        let dest_base = if multi_archive {
            organized.join(archive)
        } else {
            organized.clone()
        };
        for item in group_entries {
            let wrapper = parsed_dir.join(&item.path);
            if !wrapper.is_dir() {
                continue;
            }
            for file in collect_files_recursive(&wrapper)? {
                if let Ok(rel) = file.strip_prefix(&wrapper) {
                    let dst = dest_base.join(rel);
                    if let Some(p) = dst.parent() {
                        fs::create_dir_all(p)?;
                    }
                    fs::rename(&file, &dst)?;
                }
            }
        }
    }

    if exported > 0 {
        publish_export_transaction(&organized, target_root)?;
        AppLogger::global().info(format!(
            "资源导出完成：{}（共 {} 项）",
            target_root.display(),
            exported
        ));
    }

    Ok(AssetExportResult {
        directory: target_root.to_path_buf(),
        exported,
        failures,
    })
}

fn publish_export_transaction(organized: &Path, root: &Path) -> Result<()> {
    let files = collect_files_recursive(organized)?;
    let backup = tempfile::Builder::new()
        .prefix(".ntemm-backup-")
        .tempdir_in(root)?;
    let mut published: Vec<(PathBuf, Option<PathBuf>)> = Vec::new();

    let result = (|| -> Result<()> {
        for source in files {
            let rel = source
                .strip_prefix(organized)
                .context("计算导出相对路径失败")?;
            let target = root.join(rel);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            if target.is_dir() {
                bail!("导出目标已被同名目录占用：{}", target.display());
            }
            let prev_backup = if target.try_exists()? {
                let bak = backup.path().join(format!("{}", published.len()));
                fs::rename(&target, &bak).context("备份原有导出文件失败")?;
                Some(bak)
            } else {
                None
            };
            let moved = fs::rename(&source, &target);
            if moved.is_ok() || prev_backup.is_some() {
                published.push((target.clone(), prev_backup));
            }
            moved.with_context(|| format!("发布导出文件失败：{}", target.display()))?;
        }
        Ok(())
    })();
    if let Err(error) = result {
        if let Err(restore) = rollback_export(&published) {
            let message = format!(
                "{error:#}，恢复失败：{restore:#}，备份目录：{}",
                backup.keep().display()
            );
            AppLogger::global().error(&message);
            bail!(message);
        }
        bail!("{error:#}（已回滚）");
    }
    Ok(())
}

fn rollback_export(published: &[(PathBuf, Option<PathBuf>)]) -> Result<()> {
    let mut errors = Vec::new();
    for (target, backup) in published.iter().rev() {
        let result = if let Some(bak) = backup {
            fs::rename(bak, target)
        } else {
            fs::remove_file(target)
        };
        if let Err(error) = result
            && !(backup.is_none() && error.kind() == std::io::ErrorKind::NotFound)
        {
            errors.push(format!("{}（{error}）", target.display()));
        }
    }
    anyhow::ensure!(errors.is_empty(), "{}", errors.join("、"));
    Ok(())
}

fn collect_files_recursive(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(cur) = stack.pop() {
        for entry in fs::read_dir(&cur)? {
            let entry = entry?;
            let p = entry.path();
            let kind = entry.file_type()?;
            if kind.is_dir() {
                stack.push(p);
            } else if kind.is_file() {
                out.push(p);
            }
        }
    }
    out.sort();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archives_and_cache_follow_the_configured_paks_directory() {
        let tmp = tempfile::tempdir().unwrap();
        let paks = tmp.path().join("Game Data").join("Paks");
        fs::create_dir_all(&paks).unwrap();
        fs::write(paks.join("test.pak"), []).unwrap();
        let mut config = AppConfigData {
            game_directory: String::new(),
            paks_directory: paks.display().to_string(),
            ..Default::default()
        };
        assert!(config.workbench_ready());
        assert_eq!(list_game_archives(&config), ["Paks/test.pak"]);
        let cache = asset_cache_root(&config);
        config.game_directory = "D:/Other".into();
        assert_eq!(asset_cache_root(&config), cache);
        config.paks_directory.clear();
        assert!(!config.workbench_ready());
        assert!(list_game_archives(&config).is_empty());
        assert_ne!(asset_cache_root(&config), cache);
    }

    #[test]
    fn export_failure_restores_current_and_previous_files() {
        use std::os::windows::fs::OpenOptionsExt;
        for locked in ["a", "c", "d"] {
            let tmp = tempfile::tempdir().unwrap();
            let root = tmp.path();
            let src = root.join("organized");
            fs::create_dir_all(src.join("d")).unwrap();
            for file in ["a", "b", "c", "d/file"] {
                fs::write(src.join(file), "new").unwrap();
            }
            for file in ["a", "c", "d"] {
                fs::write(root.join(file), "old").unwrap();
            }
            let _lock = (locked != "d").then(|| {
                fs::OpenOptions::new()
                    .read(true)
                    .share_mode(1)
                    .open(src.join(locked))
                    .unwrap()
            });
            let error = publish_export_transaction(&src, root).unwrap_err();
            assert!(error.to_string().contains("已回滚"));
            for file in ["a", "c", "d"] {
                assert_eq!(fs::read(root.join(file)).unwrap(), b"old");
            }
            assert!(!root.join("b").exists());
        }
    }

    #[test]
    fn failed_restore_keeps_backup() {
        let tmp = tempfile::tempdir().unwrap();
        let backup = tmp.path().join("backup");
        fs::write(&backup, "old").unwrap();
        assert!(rollback_export(&[(tmp.path().to_owned(), Some(backup.clone()))]).is_err());
        assert_eq!(fs::read(backup).unwrap(), b"old");
    }

    #[test]
    fn redacts_64_hex_aes_keys_in_errors() {
        let raw =
            "invalid key 0x0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef failed";
        let redacted = redact_aes_key(raw);
        assert!(!redacted.contains("0123456789abcdef"));
        assert!(redacted.contains("〔已隐藏〕"));
    }

    #[test]
    fn effective_assets_prefers_highest_order_and_classifies_export_kinds() {
        let rows = vec![
            AssetEntry {
                path: "HT/Content/Char/T_Body.uasset".into(),
                archive: "Paks/base.utoc".into(),
                size: 100,
                encrypted: false,
                order: 1,
                asset_class: Some("Texture2D".into()),
            },
            AssetEntry {
                path: "HT/Content/Char/T_Body.uasset".into(),
                archive: "PatchPaks/patch.utoc".into(),
                size: 120,
                encrypted: false,
                order: 5,
                asset_class: Some("Texture2D".into()),
            },
        ];
        let eff = compute_effective_assets(&rows);
        let winner = eff.get("ht/content/char/t_body.uasset").unwrap();
        assert_eq!(winner.size, 120);
        assert_eq!(asset_export_kind(winner), Some(AssetExportKind::Texture));
    }
}
