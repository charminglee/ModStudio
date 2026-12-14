//! ~/.ntemm/NteModManager.ini 兼容配置读写模型。

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use smart_background_protocol::DEFAULT_PIPE_NAME;

use crate::ini::{IniFile, parse_ini, serialize_ini, split_list, unquote, update_ini_text};
use crate::paths::config_file_path;

pub const DEFAULT_GAME_DIRECTORY: &str = "E:/Neverness To Everness";
pub const DEFAULT_BACKUPS_DIRECTORY: &str = "E:/NteMod/Backups";
pub const GAME_MODS_SUBPATH: &str = "Client/WindowsNoEditor/HT/Content/Paks/~mods";
pub const GAME_LAUNCHER_FILENAME: &str = "NTELauncher.exe";

pub const UI_CORNER_RADIUS_DEFAULT: u32 = 16;
pub const UI_CORNER_RADIUS_MIN: u32 = 0;
pub const UI_CORNER_RADIUS_MAX: u32 = 32;

pub const BACKGROUND_MASK_OPACITY_DEFAULT: u32 = 50;
pub const BACKGROUND_MASK_OPACITY_MIN: u32 = 0;
pub const BACKGROUND_MASK_OPACITY_MAX: u32 = 100;

pub const DEFAULT_MOD_CATEGORIES: &[&str] = &[
    "黑羽",
    "灵可",
    "残虹",
    "安魂曲",
    "薄荷",
    "达芙蒂尔",
    "法帝娅",
    "九原",
    "娜娜莉",
    "主角",
    "小吱",
    "浔",
    "伊洛伊",
    "早雾",
    "真红",
    "哈尼娅",
    "哈索尔",
    "海月",
    "卡厄斯",
    "白藏",
    "明音凛",
    "曳尔沐",
];

pub const DEFAULT_CATEGORY_ORDER: &[&str] = &[
    "黑羽",
    "灵可",
    "残虹",
    "伊洛伊",
    "真红",
    "安魂曲",
    "娜娜莉",
    "小吱",
    "薄荷",
    "九原",
    "达芙蒂尔",
    "浔",
    "主角",
    "哈尼娅",
    "法帝娅",
    "哈索尔",
    "早雾",
    "海月",
    "卡厄斯",
    "白藏",
    "明音凛",
    "曳尔沐",
];

/// 应用完整配置快照（与原 Electron 版 NteModManager.ini 字段兼容，并新增独立背景管道配置）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppConfigData {
    pub config_path: PathBuf,
    pub game_directory: String,
    pub mods_directory: String,
    pub backups_directory: String,
    pub game_launcher: String,
    pub bg_service_enabled: bool,
    pub bg_service_pipe: String,
    pub workbench_aes_key: String,
    pub workbench_mapping: String,
    pub auto_use_last_packaging_path: bool,
    pub exclusive_install_exempt_groups: Vec<String>,
    pub categories: Vec<String>,
    pub category_order: Vec<String>,
    pub last_category: String,
    pub restore_last_category: bool,
    pub fps_counter_enabled: bool,
    pub ui_corner_radius: u32,
    pub background_mask_opacity: u32,
    pub gamebanana_install_after_download: bool,
}

/// 设置界面增量修改补丁，未指定字段保持原值不变。
#[derive(Debug, Clone, Default)]
pub struct AppConfigPatch {
    pub game_directory: Option<String>,
    pub mods_directory: Option<String>,
    pub backups_directory: Option<String>,
    pub game_launcher: Option<String>,
    pub bg_service_enabled: Option<bool>,
    pub bg_service_pipe: Option<String>,
    pub workbench_aes_key: Option<String>,
    pub workbench_mapping: Option<String>,
    pub auto_use_last_packaging_path: Option<bool>,
    pub exclusive_install_exempt_groups: Option<Vec<String>>,
    pub restore_last_category: Option<bool>,
    pub fps_counter_enabled: Option<bool>,
    pub ui_corner_radius: Option<u32>,
    pub background_mask_opacity: Option<u32>,
    pub gamebanana_install_after_download: Option<bool>,
}

fn normalize_slashes(path: &str) -> String {
    path.trim()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_string()
}

/// 由模组目录或启动器路径反推游戏安装目录。
pub fn derive_game_directory(mods_directory: &str, game_launcher: &str) -> String {
    let mods = mods_directory.replace('\\', "/");
    let mods_suffix = format!("/{GAME_MODS_SUBPATH}").to_ascii_lowercase();
    if mods.to_ascii_lowercase().ends_with(&mods_suffix) {
        return mods[..mods.len() - mods_suffix.len()].to_string();
    }
    let launcher = game_launcher.replace('\\', "/");
    let launcher_suffix = format!("/{GAME_LAUNCHER_FILENAME}").to_ascii_lowercase();
    if launcher.to_ascii_lowercase().ends_with(&launcher_suffix) {
        return launcher[..launcher.len() - launcher_suffix.len()].to_string();
    }
    match launcher.rfind('/') {
        Some(idx) if idx > 0 => launcher[..idx].to_string(),
        _ => String::new(),
    }
}

fn default_ini() -> IniFile {
    let mut ini = IniFile::default();
    ini.set(
        "Paths",
        "mods_directory",
        format!("{DEFAULT_GAME_DIRECTORY}/{GAME_MODS_SUBPATH}"),
    );
    ini.set("Paths", "backups_directory", DEFAULT_BACKUPS_DIRECTORY);
    ini.set(
        "Paths",
        "game_launcher",
        format!("{DEFAULT_GAME_DIRECTORY}/{GAME_LAUNCHER_FILENAME}"),
    );
    ini.set("BgService", "enabled", "1");
    ini.set("BgService", "pipe_name", DEFAULT_PIPE_NAME);
    ini.set("Categories", "names", DEFAULT_MOD_CATEGORIES.join(","));
    ini.set(
        "Preferences",
        "mod_category_order",
        DEFAULT_CATEGORY_ORDER.join(","),
    );
    ini.set("Preferences", "auto_use_last_packaging_path", "1");
    ini.set("Preferences", "exclusive_install_exempt_groups", "UI");
    ini.set("Preferences", "gamebanana_install_after_download", "0");
    ini.set(
        "Preferences",
        "ui_corner_radius",
        UI_CORNER_RADIUS_DEFAULT.to_string(),
    );
    ini.set(
        "Preferences",
        "background_mask_opacity",
        BACKGROUND_MASK_OPACITY_DEFAULT.to_string(),
    );
    ini.set("Preferences", "restore_last_category", "0");
    ini.set("Debug", "fps_counter", "0");
    ini
}

fn write_text_atomically(path: &Path, content: &str) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("创建配置目录失败：{}", parent.display()))?;
    }
    let tmp = path.with_extension(format!("ini.{}.tmp", std::process::id()));
    fs::write(&tmp, content.as_bytes())
        .with_context(|| format!("写入临时配置文件失败：{}", tmp.display()))?;
    if let Err(error) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(error).with_context(|| format!("替换配置文件失败：{}", path.display()));
    }
    Ok(())
}

/// 读取原始 `NteModManager.ini` 文本；文件不存在时生成默认配置。
pub fn read_config_file() -> Result<String> {
    let path = config_file_path();
    if !path.exists() {
        let content = serialize_ini(&default_ini());
        write_text_atomically(&path, &content)?;
        return Ok(content);
    }
    fs::read_to_string(&path).with_context(|| format!("读取配置文件失败：{}", path.display()))
}

/// 原子保存用户手动编辑的原始 INI 内容（带并发修改检测与严格语法校验）。
pub fn save_config_file(original: &str, next_content: &str) -> Result<AppConfigData> {
    let path = config_file_path();
    let current = read_config_file()?;
    if current != original {
        bail!("配置文件在编辑期间已被外部修改，请重新加载后再保存。");
    }
    let _ = parse_ini(next_content, true)?;
    write_text_atomically(&path, next_content)?;
    load_config()
}

fn get_bool(ini: &IniFile, section: &str, key: &str, fallback: bool) -> bool {
    match ini.get(section, key).map(str::trim) {
        Some("1") => true,
        Some("0") => false,
        Some(v) if v.eq_ignore_ascii_case("true") => true,
        Some(v) if v.eq_ignore_ascii_case("false") => false,
        _ => fallback,
    }
}

fn get_u32(ini: &IniFile, section: &str, key: &str, fallback: u32) -> u32 {
    ini.get(section, key)
        .and_then(|v| v.trim().parse::<u32>().ok())
        .unwrap_or(fallback)
}

fn get_list(ini: &IniFile, section: &str, key: &str, fallback: &[&str]) -> Vec<String> {
    match ini.get(section, key) {
        Some(raw) => split_list(Some(&unquote(raw))),
        None => fallback.iter().map(|s| (*s).to_string()).collect(),
    }
}

fn get_path_value(ini: &IniFile, key: &str, fallback: &str, allow_empty: bool) -> String {
    let raw = ini
        .get("Paths", key)
        .map(|v| unquote(v).trim().to_string())
        .unwrap_or_default();
    if raw.is_empty() && !allow_empty {
        fallback.to_string()
    } else {
        raw.replace('\\', "/")
    }
}

impl Default for AppConfigData {
    fn default() -> Self {
        build_config_from_ini(&default_ini(), config_file_path())
    }
}

fn build_config_from_ini(ini: &IniFile, path: PathBuf) -> AppConfigData {
    let default_mods = format!("{DEFAULT_GAME_DIRECTORY}/{GAME_MODS_SUBPATH}");
    let default_launcher = format!("{DEFAULT_GAME_DIRECTORY}/{GAME_LAUNCHER_FILENAME}");
    let mods_directory = get_path_value(ini, "mods_directory", &default_mods, false);
    let game_launcher = get_path_value(ini, "game_launcher", &default_launcher, false);
    let backups_directory =
        get_path_value(ini, "backups_directory", DEFAULT_BACKUPS_DIRECTORY, false);

    let bg_pipe = ini
        .get("BgService", "pipe_name")
        .map(|v| unquote(v).trim().to_string())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| DEFAULT_PIPE_NAME.to_string());

    let fps_forced = std::env::var("NTEMM_FPS").is_ok_and(|v| v.trim() == "1");

    AppConfigData {
        config_path: path,
        game_directory: derive_game_directory(&mods_directory, &game_launcher),
        mods_directory,
        backups_directory,
        game_launcher,
        bg_service_enabled: get_bool(ini, "BgService", "enabled", true),
        bg_service_pipe: bg_pipe,
        workbench_aes_key: ini
            .get("Workbench", "aes_key")
            .map(unquote)
            .unwrap_or_default(),
        workbench_mapping: get_path_value(ini, "workbench_mapping", "", true),
        auto_use_last_packaging_path: get_bool(
            ini,
            "Preferences",
            "auto_use_last_packaging_path",
            true,
        ),
        exclusive_install_exempt_groups: get_list(
            ini,
            "Preferences",
            "exclusive_install_exempt_groups",
            &["UI"],
        ),
        categories: get_list(ini, "Categories", "names", DEFAULT_MOD_CATEGORIES),
        category_order: get_list(
            ini,
            "Preferences",
            "mod_category_order",
            DEFAULT_CATEGORY_ORDER,
        ),
        last_category: ini
            .get("Preferences", "last_category")
            .map(|v| unquote(v).trim().to_string())
            .unwrap_or_default(),
        restore_last_category: get_bool(ini, "Preferences", "restore_last_category", false),
        fps_counter_enabled: get_bool(ini, "Debug", "fps_counter", false) || fps_forced,
        ui_corner_radius: get_u32(
            ini,
            "Preferences",
            "ui_corner_radius",
            UI_CORNER_RADIUS_DEFAULT,
        )
        .clamp(UI_CORNER_RADIUS_MIN, UI_CORNER_RADIUS_MAX),
        background_mask_opacity: get_u32(
            ini,
            "Preferences",
            "background_mask_opacity",
            BACKGROUND_MASK_OPACITY_DEFAULT,
        )
        .clamp(BACKGROUND_MASK_OPACITY_MIN, BACKGROUND_MASK_OPACITY_MAX),
        gamebanana_install_after_download: get_bool(
            ini,
            "Preferences",
            "gamebanana_install_after_download",
            false,
        ),
    }
}

/// 加载并解析完整配置快照。
pub fn load_config() -> Result<AppConfigData> {
    let path = config_file_path();
    let raw = read_config_file().unwrap_or_default();
    let ini = parse_ini(&raw, false).unwrap_or_default();
    Ok(build_config_from_ini(&ini, path))
}

/// 增量更新配置并无损写回 INI。
pub fn update_config(patch: AppConfigPatch) -> Result<AppConfigData> {
    let path = config_file_path();
    let original = read_config_file()?;
    let mut ini = parse_ini(&original, false)?;

    if let Some(game_dir) = patch.game_directory {
        let base = normalize_slashes(&game_dir);
        if !base.is_empty() {
            ini.set(
                "Paths",
                "mods_directory",
                format!("{base}/{GAME_MODS_SUBPATH}"),
            );
            ini.set(
                "Paths",
                "game_launcher",
                format!("{base}/{GAME_LAUNCHER_FILENAME}"),
            );
        }
    }
    if let Some(mods_dir) = patch.mods_directory {
        ini.set("Paths", "mods_directory", normalize_slashes(&mods_dir));
    }
    if let Some(backups_dir) = patch.backups_directory {
        ini.set(
            "Paths",
            "backups_directory",
            normalize_slashes(&backups_dir),
        );
    }
    if let Some(launcher) = patch.game_launcher {
        ini.set("Paths", "game_launcher", normalize_slashes(&launcher));
    }
    if let Some(enabled) = patch.bg_service_enabled {
        ini.set("BgService", "enabled", if enabled { "1" } else { "0" });
    }
    if let Some(pipe) = patch.bg_service_pipe {
        let trimmed = pipe.trim();
        ini.set(
            "BgService",
            "pipe_name",
            if trimmed.is_empty() {
                DEFAULT_PIPE_NAME
            } else {
                trimmed
            },
        );
    }
    if let Some(aes) = patch.workbench_aes_key {
        ini.set("Workbench", "aes_key", aes.trim());
    }
    if let Some(mapping) = patch.workbench_mapping {
        ini.set("Paths", "workbench_mapping", normalize_slashes(&mapping));
    }
    if let Some(v) = patch.auto_use_last_packaging_path {
        ini.set(
            "Preferences",
            "auto_use_last_packaging_path",
            if v { "1" } else { "0" },
        );
    }
    if let Some(groups) = patch.exclusive_install_exempt_groups {
        ini.set(
            "Preferences",
            "exclusive_install_exempt_groups",
            groups.join(","),
        );
    }
    if let Some(v) = patch.restore_last_category {
        ini.set(
            "Preferences",
            "restore_last_category",
            if v { "1" } else { "0" },
        );
    }
    if let Some(v) = patch.fps_counter_enabled {
        ini.set("Debug", "fps_counter", if v { "1" } else { "0" });
    }
    if let Some(r) = patch.ui_corner_radius {
        let clamped = r.clamp(UI_CORNER_RADIUS_MIN, UI_CORNER_RADIUS_MAX);
        ini.set("Preferences", "ui_corner_radius", clamped.to_string());
    }
    if let Some(opacity) = patch.background_mask_opacity {
        let clamped = opacity.clamp(BACKGROUND_MASK_OPACITY_MIN, BACKGROUND_MASK_OPACITY_MAX);
        ini.set(
            "Preferences",
            "background_mask_opacity",
            clamped.to_string(),
        );
    }
    if let Some(v) = patch.gamebanana_install_after_download {
        ini.set(
            "Preferences",
            "gamebanana_install_after_download",
            if v { "1" } else { "0" },
        );
    }

    let next_text = update_ini_text(&original, &ini);
    write_text_atomically(&path, &next_text)?;
    load_config()
}

/// 持久化分类拖拽排序结果。
pub fn set_category_order(order: &[String]) -> Result<()> {
    let path = config_file_path();
    let original = read_config_file()?;
    let mut ini = parse_ini(&original, false)?;
    ini.set("Preferences", "mod_category_order", order.join(","));
    let next_text = update_ini_text(&original, &ini);
    write_text_atomically(&path, &next_text)
}

/// 持久化上次打开的分类名称。
pub fn set_last_category(category: &str) -> Result<()> {
    let path = config_file_path();
    let original = read_config_file()?;
    let mut ini = parse_ini(&original, false)?;
    ini.set("Preferences", "last_category", category);
    let next_text = update_ini_text(&original, &ini);
    write_text_atomically(&path, &next_text)
}
