//! 全局配置保存共享偏好，游戏路径、分类与密钥保存到当前游戏的配置。

use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::ini::{IniFile, parse_ini, serialize_ini, split_list, unquote, update_ini_text};
use crate::logger::AppLogger;
use crate::paths::config_file_path;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

mod games;
pub use games::GameRules;
mod layout;
mod storage;
pub use layout::{LayoutChange, SplitLayout};
use storage::ConfigWrite;

#[cfg(test)]
#[path = "tests/config.rs"]
mod tests;

pub const DEFAULT_BACKUPS_DIRECTORY: &str = r"E:\NteMod\Backups";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum DefaultPage {
    #[default]
    Mods,
    Workbench,
    GameBanana,
    AyakaMods,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum MemoryRelease {
    Never,
    Immediately,
    #[default]
    ThreeMinutes,
    TenMinutes,
    ThirtyMinutes,
}

impl MemoryRelease {
    pub fn delay(self) -> Option<Duration> {
        let minutes = match self {
            Self::Never => return None,
            Self::Immediately => 0,
            Self::ThreeMinutes => 3,
            Self::TenMinutes => 10,
            Self::ThirtyMinutes => 30,
        };
        Some(Duration::from_secs(minutes * 60))
    }
}

/// 合并全局设置和当前游戏设置后的快照。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppConfigData {
    pub config_path: PathBuf,
    #[serde(skip)]
    pub game: Arc<GameRules>,
    pub game_directory: String,
    pub mods_directory: String,
    pub paks_directory: String,
    pub backups_directory: String,
    pub game_launcher: String,
    pub bg_service_exe: String,
    #[serde(default = "default_exit_on_fullscreen")]
    pub bg_exit_on_fullscreen: bool,
    pub workbench_aes_key: String,
    pub workbench_mapping: String,
    pub workbench_exports: String,
    pub last_asset_export_directory: String,
    pub auto_use_last_packaging_path: bool,
    pub exclusive_install_exempt_groups: Vec<String>,
    pub categories: Vec<String>,
    pub last_category: String,
    pub restore_last_category: bool,
    pub random_on_launch_enabled: bool,
    pub default_page: DefaultPage,
    pub close_to_tray: bool,
    pub tray_memory_release: MemoryRelease,
    pub reopen_default_page: bool,
    pub background_follow_mouse: bool,
    pub verify_mods_on_launch: bool,
    pub minimize_after_game_launch: bool,
    pub fps_counter_enabled: bool,
    #[serde(default)]
    pub split_layout: SplitLayout,
    pub gamebanana_install_after_download: bool,
    pub gamebanana_username: String,
    pub gamebanana_show_new: bool,
    pub check_mod_updates: bool,
}

/// 设置界面增量修改补丁，未指定字段保持原值不变。
#[derive(Debug, Clone, Default)]
pub struct AppConfigPatch {
    pub last_category: Option<String>,
    pub categories: Option<Vec<String>>,
    pub game_directory: Option<String>,
    pub game_launcher: Option<String>,
    pub mods_directory: Option<String>,
    pub paks_directory: Option<String>,
    pub backups_directory: Option<String>,
    pub bg_service_exe: Option<String>,
    pub bg_exit_on_fullscreen: Option<bool>,
    pub workbench_aes_key: Option<String>,
    pub workbench_mapping: Option<String>,
    pub workbench_exports: Option<String>,
    pub last_asset_export_directory: Option<String>,
    pub auto_use_last_packaging_path: Option<bool>,
    pub exclusive_install_exempt_groups: Option<Vec<String>>,
    pub restore_last_category: Option<bool>,
    pub random_on_launch_enabled: Option<bool>,
    pub default_page: Option<DefaultPage>,
    pub close_to_tray: Option<bool>,
    pub tray_memory_release: Option<MemoryRelease>,
    pub reopen_default_page: Option<bool>,
    pub background_follow_mouse: Option<bool>,
    pub verify_mods_on_launch: Option<bool>,
    pub minimize_after_game_launch: Option<bool>,
    pub fps_counter_enabled: Option<bool>,
    pub split_layout: Option<LayoutChange>,
    pub gamebanana_install_after_download: Option<bool>,
    pub gamebanana_username: Option<String>,
    pub gamebanana_show_new: Option<bool>,
    pub check_mod_updates: Option<bool>,
}

pub fn normalize_path_input(path: &str) -> String {
    let path = path.trim().replace('/', "\\");
    let trimmed = path.trim_end_matches('\\');
    if trimmed.ends_with(':') && path.ends_with('\\') {
        format!(r"{trimmed}\")
    } else {
        trimmed.to_string()
    }
}

fn path_value(ini: &IniFile, key: &str) -> String {
    ini.get("Paths", key)
        .map(|v| normalize_path_input(&unquote(v)))
        .unwrap_or_default()
}

fn validate_game_path(key: &str, value: &str, allow_legacy: bool) -> Result<()> {
    if value.is_empty() {
        return Ok(());
    }
    let path = Path::new(value);
    let legacy = allow_legacy
        && matches!(key, "launcher" | "mods" | "paks")
        && !value.contains(':')
        && path.components().all(|c| matches!(c, Component::Normal(_)));
    ensure!(
        (path.is_absolute() || legacy)
            && !path.components().any(|c| c == Component::ParentDir)
            && !value.contains(['\r', '\n']),
        "请为 {key} 填写绝对路径。"
    );
    ensure!(
        key != "launcher" || value.to_ascii_lowercase().ends_with(".exe"),
        "启动器必须是可执行文件（.exe）。"
    );
    Ok(())
}

fn migrate_game_paths(ini: &mut IniFile) -> Result<bool> {
    let root = path_value(ini, "game_directory");
    validate_game_path("game_directory", &root, false)?;
    let mut changed = false;
    for key in [
        "launcher",
        "mods",
        "paks",
        "backups_directory",
        "workbench_mapping",
        "workbench_exports",
        "last_asset_export_directory",
    ] {
        let value = path_value(ini, key);
        validate_game_path(key, &value, true)?;
        if !root.is_empty() && !value.is_empty() && Path::new(&value).is_relative() {
            ini.set("Paths", key, Path::new(&root).join(value).to_string_lossy());
            changed = true;
        }
    }
    Ok(changed)
}

fn migrate_export_paths(game: &GameRules, global: &mut IniFile, local: &mut IniFile) -> Result<()> {
    let defaults = parse_ini(game.template(), true)?;
    for key in ["workbench_exports", "last_asset_export_directory"] {
        // 旧版全局导出目录属于异环，其他游戏只补齐自己的默认值。
        if game.id == "nte" && global.get("Paths", key).is_some() {
            let old = path_value(global, key);
            if let Err(error) = validate_game_path(key, &old, false) {
                AppLogger::global().warning(format!("已保留无效的旧导出路径：{error}"));
                continue;
            }
            let current = path_value(local, key);
            if current.is_empty() || current == path_value(&defaults, key) {
                local.set("Paths", key, old);
            }
            global.remove_key("Paths", key);
        } else if local.get("Paths", key).is_none() && defaults.get("Paths", key).is_some() {
            local.set("Paths", key, path_value(&defaults, key));
        }
    }
    Ok(())
}

fn default_exit_on_fullscreen() -> bool {
    true
}

fn default_ini() -> IniFile {
    let mut ini = IniFile::default();
    ini.set("Preferences", "last_game", games::DEFAULT_GAME_ID);
    ini.set("BgService", "exe_path", "");
    ini.set("BgService", "exit_on_fullscreen", "1");
    ini.set("Preferences", "auto_use_last_packaging_path", "1");
    ini.set("Preferences", "gamebanana_install_after_download", "0");
    ini.set("Preferences", "gamebanana_username", "");
    ini.set("Preferences", "gamebanana_show_new", "1");
    ini.set("Preferences", "check_mod_updates", "1");
    ini.set("Preferences", "restore_last_category", "0");
    ini.set("Preferences", "random_on_launch_enabled", "1");
    ini.set("Preferences", "default_page", "mods");
    ini.set("Preferences", "close_to_tray", "1");
    ini.set("Preferences", "tray_memory_release", "3");
    ini.set("Preferences", "reopen_default_page", "0");
    ini.set("Preferences", "background_follow_mouse", "1");
    ini.set("Preferences", "verify_mods_on_launch", "1");
    ini.set("Preferences", "minimize_after_game_launch", "1");
    ini.set("Debug", "fps_counter", "0");
    SplitLayout::default().write(&mut ini);
    ini
}

fn remove_obsolete_keys(ini: &mut IniFile) {
    ini.remove_key("BgService", "enabled");
    ini.remove_key("BgService", "pipe_name");
    ini.remove_key("Preferences", "ui_corner_radius");
    ini.remove_key("Preferences", "background_mask_opacity");
}

fn write_text_atomically(path: &Path, content: &str, expected: Option<&str>) -> Result<()> {
    static WRITES: Mutex<()> = Mutex::new(());
    let _guard = WRITES.lock().unwrap_or_else(|err| err.into_inner());
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("创建配置目录失败：{}", parent.display()))?;
    }
    let tmp = path.with_extension(format!("ini.{}.tmp", std::process::id()));
    let mut delays = [8, 16].into_iter();
    loop {
        let write = || -> Result<()> {
            fs::write(&tmp, content.as_bytes())
                .with_context(|| format!("写入临时配置文件失败：{}", tmp.display()))?;
            match fs::read_to_string(path) {
                Ok(current) if expected == Some(current.as_str()) => {}
                Ok(_) => return Err(ConfigFileConflict.into()),
                Err(err) if err.kind() == std::io::ErrorKind::NotFound && expected.is_none() => {}
                Err(err) => {
                    return Err(err)
                        .with_context(|| format!("核对配置文件失败：{}", path.display()));
                }
            }
            fs::rename(&tmp, path).with_context(|| format!("替换配置文件失败：{}", path.display()))
        };
        match write() {
            Ok(()) => return Ok(()),
            Err(error) => {
                let _ = fs::remove_file(&tmp);
                let retryable = error.downcast_ref::<std::io::Error>().is_some_and(|err| {
                    matches!(
                        err.kind(),
                        std::io::ErrorKind::Interrupted
                            | std::io::ErrorKind::WouldBlock
                            | std::io::ErrorKind::PermissionDenied
                    ) || matches!(err.raw_os_error(), Some(32 | 33))
                });
                let Some(delay) = delays.next().filter(|_| retryable) else {
                    return Err(error);
                };
                #[cfg(not(test))]
                AppLogger::global().warning("配置文件暂时被占用，正在重试保存。");
                std::thread::sleep(Duration::from_millis(delay));
            }
        }
    }
}

fn read_config_at(path: &Path) -> Result<String> {
    if !path.try_exists()? {
        let content = serialize_ini(&default_ini());
        write_text_atomically(path, &content, None)?;
        return Ok(content);
    }
    fs::read_to_string(path).with_context(|| format!("读取配置文件失败：{}", path.display()))
}

#[derive(Debug)]
pub struct ConfigFileConflict;

impl std::fmt::Display for ConfigFileConflict {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("磁盘上的配置文件已更改。请复制要保留的修改，再重新加载。")
    }
}

impl std::error::Error for ConfigFileConflict {}

/// 原子保存用户手动编辑的原始 INI 内容（带并发修改检测与严格语法校验）。
pub fn save_config_file(
    config: &AppConfigData,
    original: &str,
    next_content: &str,
) -> Result<AppConfigData> {
    let path = &config.config_path;
    let current = config.read_config_file()?;
    if current != original {
        return Err(ConfigFileConflict.into());
    }
    let mut next_ini = parse_ini(next_content, true)?;
    remove_obsolete_keys(&mut next_ini);
    let sanitized = update_ini_text(next_content, &next_ini);
    write_text_atomically(path, &sanitized, Some(original))?;
    config.reload()
}

pub fn save_game_config_file(
    config: &AppConfigData,
    original: &str,
    content: &str,
    supports_theme: impl FnOnce(&str) -> bool,
) -> Result<AppConfigData> {
    let path = config
        .game
        .config_path()
        .context("找不到当前游戏的配置文件")?;
    let text = content.trim_start_matches('\u{feff}');
    let mut local = parse_ini(text, true)?;
    migrate_game_paths(&mut local)?;
    let rules = GameRules::from_ini(&config.game.id, &local)?;
    ensure!(
        supports_theme(&rules.theme),
        "未知游戏主题：{}",
        rules.theme
    );
    let global = parse_ini(
        config.read_config_file()?.trim_start_matches('\u{feff}'),
        false,
    )?;
    let mut next = update_ini_text(text, &local);
    if text.len() != content.len() {
        next.insert(0, '\u{feff}');
    }
    write_text_atomically(path, &next, Some(original))?;
    // 适配规则由启动时的游戏列表统一加载，运行中只更新当前游戏的设置。
    Ok(build_config_from_ini(
        &global,
        &local,
        config.config_path.clone(),
        config.game.clone(),
    ))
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

impl Default for AppConfigData {
    fn default() -> Self {
        Self::defaults(Arc::default())
    }
}

impl AppConfigData {
    pub fn defaults(game: Arc<GameRules>) -> Self {
        let local = parse_ini(game.template(), true).expect("内置游戏配置无效");
        build_config_from_ini(&default_ini(), &local, config_file_path(), game)
    }

    /// 从候选游戏中恢复上次选择，指定单款游戏时原子写回选择。
    pub fn load(path: &Path, games: &[Arc<GameRules>]) -> Result<Self> {
        let raw = read_config_at(path)?;
        let global = parse_ini(raw.trim_start_matches('\u{feff}'), false)?;
        let mut ini = global.clone();
        let last = unquote(ini.get("Preferences", "last_game").unwrap_or(""));
        let game = games
            .iter()
            .find(|g| g.id == last)
            .or_else(|| games.first())
            .context("没有可用的游戏规则")?;
        let (game_raw, before) = game.read_ini()?;
        let mut local = before.clone();
        migrate_game_paths(&mut local)?;
        if last != game.id {
            ini.set("Preferences", "last_game", &game.id);
        }
        let mut changes = Vec::new();
        if let Some(target) = &game.path {
            migrate_export_paths(game, &mut ini, &mut local)?;
            if local != before {
                changes.push(ConfigWrite::game(target, game_raw, &local));
            }
        }
        if ini != global {
            changes.push(ConfigWrite::new(path, raw, &ini));
        }
        ConfigWrite::commit(&changes)?;
        if local != before {
            AppLogger::global().info(format!("已更新「{}」的游戏路径配置。", game.name));
        }
        Ok(build_config_from_ini(
            &ini,
            &local,
            path.to_owned(),
            game.clone(),
        ))
    }

    pub fn read_config_file(&self) -> Result<String> {
        read_config_at(&self.config_path)
    }

    pub fn reload(&self) -> Result<Self> {
        Ok(build_config_from_ini(
            &parse_ini(
                self.read_config_file()?.trim_start_matches('\u{feff}'),
                false,
            )?,
            &self.game.load_ini()?,
            self.config_path.clone(),
            self.game.clone(),
        ))
    }

    pub fn library_ready(&self) -> bool {
        self.game.supports_library()
            && Path::new(&self.mods_directory).is_absolute()
            && Path::new(&self.backups_directory).is_absolute()
    }

    pub fn workbench_ready(&self) -> bool {
        Path::new(&self.paks_directory).is_absolute()
            && !self.game.project.is_empty()
            && self.game.engine == "UE5_6"
    }
}

fn build_config_from_ini(ini: &IniFile, local: &IniFile, path: PathBuf, game: Arc<GameRules>) -> AppConfigData {
    let absolute_path = |key| {
        let value = path_value(local, key);
        if Path::new(&value).is_absolute() {
            value
        } else {
            String::new()
        }
    };
    let mut backups_directory = path_value(local, "backups_directory");
    if backups_directory.is_empty() && game.id == "nte" {
        backups_directory = DEFAULT_BACKUPS_DIRECTORY.to_string();
    }
    let categories = split_list(local.get("Categories", "names").map(unquote).as_deref());
    let exclusive_install_exempt_groups = split_list(
        local
            .get("Categories", "exclusive_install_exempt_groups")
            .map(unquote)
            .as_deref(),
    );
    let fps_forced = std::env::var("NTEMM_FPS").is_ok_and(|v| v.trim() == "1");

    AppConfigData {
        config_path: path,
        game_directory: path_value(local, "game_directory"),
        game_launcher: absolute_path("launcher"),
        mods_directory: absolute_path("mods"),
        paks_directory: absolute_path("paks"),
        backups_directory,
        bg_service_exe: ini
            .get("BgService", "exe_path")
            .map(|v| normalize_path_input(&unquote(v)))
            .unwrap_or_default(),
        bg_exit_on_fullscreen: get_bool(ini, "BgService", "exit_on_fullscreen", default_exit_on_fullscreen()),
        workbench_aes_key: local
            .get("Workbench", "aes_key")
            .map(unquote)
            .unwrap_or_default(),
        workbench_mapping: path_value(local, "workbench_mapping"),
        workbench_exports: path_value(local, "workbench_exports"),
        last_asset_export_directory: path_value(local, "last_asset_export_directory"),
        auto_use_last_packaging_path: get_bool(
            ini,
            "Preferences",
            "auto_use_last_packaging_path",
            true,
        ),
        exclusive_install_exempt_groups,
        categories,
        game,
        last_category: local
            .get("Categories", "last_category")
            .map(|v| unquote(v).trim().to_string())
            .unwrap_or_default(),
        restore_last_category: get_bool(ini, "Preferences", "restore_last_category", false),
        random_on_launch_enabled: get_bool(ini, "Preferences", "random_on_launch_enabled", true),
        default_page: match ini.get("Preferences", "default_page").map(str::trim) {
            Some("workbench") => DefaultPage::Workbench,
            Some("gamebanana") => DefaultPage::GameBanana,
            Some("ayakamods") => DefaultPage::AyakaMods,
            _ => DefaultPage::Mods,
        },
        close_to_tray: get_bool(ini, "Preferences", "close_to_tray", true),
        tray_memory_release: match ini.get("Preferences", "tray_memory_release").map(str::trim) {
            Some("never") => MemoryRelease::Never,
            Some("0") => MemoryRelease::Immediately,
            Some("10") => MemoryRelease::TenMinutes,
            Some("30") => MemoryRelease::ThirtyMinutes,
            _ => MemoryRelease::ThreeMinutes,
        },
        reopen_default_page: get_bool(ini, "Preferences", "reopen_default_page", false),
        background_follow_mouse: get_bool(ini, "Preferences", "background_follow_mouse", true),
        verify_mods_on_launch: get_bool(ini, "Preferences", "verify_mods_on_launch", true),
        minimize_after_game_launch: get_bool(ini, "Preferences", "minimize_after_game_launch", true),
        fps_counter_enabled: get_bool(ini, "Debug", "fps_counter", false) || fps_forced,
        split_layout: SplitLayout::read(ini),
        gamebanana_install_after_download: get_bool(
            ini,
            "Preferences",
            "gamebanana_install_after_download",
            false,
        ),
        gamebanana_username: ini
            .get("Preferences", "gamebanana_username")
            .map(|value| unquote(value).trim().to_owned())
            .unwrap_or_default(),
        gamebanana_show_new: get_bool(ini, "Preferences", "gamebanana_show_new", true),
        check_mod_updates: get_bool(ini, "Preferences", "check_mod_updates", true),
    }
}

pub fn update_config(current: &AppConfigData, patch: AppConfigPatch) -> Result<AppConfigData> {
    let path = &current.config_path;
    let original = current.read_config_file()?;
    let global = parse_ini(original.trim_start_matches('\u{feff}'), false)?;
    let mut ini = global.clone();
    let (game_raw, before) = current.game.read_ini()?;
    let mut local = before.clone();
    // 移动根目录前，先按磁盘上的原目录展开旧配置。
    if patch.game_directory.is_some() && !path_value(&local, "game_directory").is_empty() {
        migrate_game_paths(&mut local)?;
    }
    for (key, value) in [
        ("game_directory", patch.game_directory),
        ("launcher", patch.game_launcher),
        ("mods", patch.mods_directory),
        ("paks", patch.paks_directory),
        ("backups_directory", patch.backups_directory),
        ("workbench_mapping", patch.workbench_mapping),
        ("workbench_exports", patch.workbench_exports),
        (
            "last_asset_export_directory",
            patch.last_asset_export_directory,
        ),
    ] {
        if let Some(value) = value {
            let value = normalize_path_input(&value);
            validate_game_path(key, &value, false)?;
            local.set("Paths", key, value);
        }
    }
    migrate_game_paths(&mut local)?;
    if let Some(exe) = patch.bg_service_exe {
        ini.set("BgService", "exe_path", normalize_path_input(&exe));
    }
    if let Some(enabled) = patch.bg_exit_on_fullscreen {
        ini.set("BgService", "exit_on_fullscreen", if enabled { "1" } else { "0" });
    }
    remove_obsolete_keys(&mut ini);
    if let Some(aes) = patch.workbench_aes_key {
        local.set("Workbench", "aes_key", aes.trim());
    }
    if let Some(v) = patch.auto_use_last_packaging_path {
        ini.set(
            "Preferences",
            "auto_use_last_packaging_path",
            if v { "1" } else { "0" },
        );
    }
    if let Some(groups) = patch.exclusive_install_exempt_groups {
        local.set(
            "Categories",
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
    if let Some(enabled) = patch.random_on_launch_enabled {
        ini.set("Preferences", "random_on_launch_enabled", if enabled { "1" } else { "0" });
    }
    if let Some(page) = patch.default_page {
        let value = match page {
            DefaultPage::Mods => "mods",
            DefaultPage::Workbench => "workbench",
            DefaultPage::GameBanana => "gamebanana",
            DefaultPage::AyakaMods => "ayakamods",
        };
        ini.set("Preferences", "default_page", value);
    }
    if let Some(enabled) = patch.close_to_tray {
        ini.set("Preferences", "close_to_tray", if enabled { "1" } else { "0" });
    }
    if let Some(release) = patch.tray_memory_release {
        let minutes = release
            .delay()
            .map_or_else(|| "never".to_owned(), |d| (d.as_secs() / 60).to_string());
        ini.set("Preferences", "tray_memory_release", minutes);
    }
    if let Some(enabled) = patch.reopen_default_page {
        ini.set("Preferences", "reopen_default_page", if enabled { "1" } else { "0" });
    }
    if let Some(enabled) = patch.background_follow_mouse {
        ini.set(
            "Preferences",
            "background_follow_mouse",
            if enabled { "1" } else { "0" },
        );
    }
    if let Some(enabled) = patch.verify_mods_on_launch {
        ini.set("Preferences", "verify_mods_on_launch", if enabled { "1" } else { "0" });
    }
    if let Some(enabled) = patch.minimize_after_game_launch {
        ini.set("Preferences", "minimize_after_game_launch", if enabled { "1" } else { "0" });
    }
    if let Some(v) = patch.fps_counter_enabled {
        ini.set("Debug", "fps_counter", if v { "1" } else { "0" });
    }
    if let Some(v) = patch.gamebanana_install_after_download {
        ini.set(
            "Preferences",
            "gamebanana_install_after_download",
            if v { "1" } else { "0" },
        );
    }
    if let Some(username) = patch.gamebanana_username {
        let username = username.trim();
        ensure!(!username.contains(['\r', '\n']), "GameBanana 用户名不能包含换行符。");
        ini.set("Preferences", "gamebanana_username", username);
    }
    if let Some(check) = patch.check_mod_updates {
        ini.set("Preferences", "check_mod_updates", if check { "1" } else { "0" });
    }
    if let Some(show) = patch.gamebanana_show_new {
        ini.set("Preferences", "gamebanana_show_new", if show { "1" } else { "0" });
    }

    if let Some(change) = patch.split_layout {
        change.apply(&mut ini);
    }
    if let Some(category) = patch.last_category {
        local.set("Categories", "last_category", category);
    }
    if let Some(categories) = patch.categories {
        local.set("Categories", "names", categories.join(","));
    }
    let mut changes = Vec::new();
    if local != before {
        let target = current
            .game
            .path
            .as_deref()
            .context("找不到当前游戏的配置文件")?;
        changes.push(ConfigWrite::game(target, game_raw, &local));
    }
    if ini != global {
        changes.push(ConfigWrite::new(path, original, &ini));
    }
    ConfigWrite::commit(&changes)?;
    Ok(build_config_from_ini(
        &ini,
        &local,
        path.to_owned(),
        current.game.clone(),
    ))
}
