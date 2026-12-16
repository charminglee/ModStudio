//! 全局配置共用一份 INI，游戏专属路径、分类和密钥按标识分区。

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::ini::{IniFile, parse_ini, serialize_ini, split_list, unquote, update_ini_text};
use crate::logger::AppLogger;
use crate::paths::{config_file_path, config_root, ntemm_home_dir};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

mod games;
pub use games::GameRules;
mod layout;
pub use layout::{LayoutChange, SplitLayout};

#[cfg(test)]
mod tests;

pub const DEFAULT_GAME_DIRECTORY: &str = "E:/Neverness To Everness";
pub const DEFAULT_BACKUPS_DIRECTORY: &str = "E:/NteMod/Backups";

/// 应用完整配置快照（与原 Electron 版 NteModManager.ini 字段兼容）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppConfigData {
    pub config_path: PathBuf,
    #[serde(skip)]
    pub game: Arc<GameRules>,
    pub game_directory: String,
    pub mods_directory: String,
    pub backups_directory: String,
    pub game_launcher: String,
    pub bg_service_exe: String,
    pub workbench_aes_key: String,
    pub workbench_mapping: String,
    pub auto_use_last_packaging_path: bool,
    pub exclusive_install_exempt_groups: Vec<String>,
    pub categories: Vec<String>,
    pub category_order: Vec<String>,
    pub last_category: String,
    pub restore_last_category: bool,
    pub fps_counter_enabled: bool,
    #[serde(default)]
    pub split_layout: SplitLayout,
    pub gamebanana_install_after_download: bool,
}

/// 设置界面增量修改补丁，未指定字段保持原值不变。
#[derive(Debug, Clone, Default)]
pub struct AppConfigPatch {
    pub last_category: Option<String>,
    pub category_order: Option<Vec<String>>,
    pub game_directory: Option<String>,
    pub mods_directory: Option<String>,
    pub backups_directory: Option<String>,
    pub game_launcher: Option<String>,
    pub bg_service_exe: Option<String>,
    pub workbench_aes_key: Option<String>,
    pub workbench_mapping: Option<String>,
    pub auto_use_last_packaging_path: Option<bool>,
    pub exclusive_install_exempt_groups: Option<Vec<String>>,
    pub restore_last_category: Option<bool>,
    pub fps_counter_enabled: Option<bool>,
    pub split_layout: Option<LayoutChange>,
    pub gamebanana_install_after_download: Option<bool>,
}

fn normalize_slashes(path: &str) -> String {
    path.trim()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_string()
}

/// 由模组目录或启动器路径反推游戏安装目录。
fn derive_game_directory(game: &GameRules, mods_directory: &str, game_launcher: &str) -> String {
    let mods = mods_directory.replace('\\', "/");
    let mods_suffix = format!("/{}", game.mods).to_ascii_lowercase();
    if !game.mods.is_empty() && mods.to_ascii_lowercase().ends_with(&mods_suffix) {
        return mods[..mods.len() - mods_suffix.len()].to_string();
    }
    let launcher = game_launcher.replace('\\', "/");
    let launcher_suffix = format!("/{}", game.launcher).to_ascii_lowercase();
    if !game.launcher.is_empty() && launcher.to_ascii_lowercase().ends_with(&launcher_suffix) {
        return launcher[..launcher.len() - launcher_suffix.len()].to_string();
    }
    match launcher.rfind('/') {
        Some(idx) if idx > 0 => launcher[..idx].to_string(),
        _ => String::new(),
    }
}

fn default_ini() -> IniFile {
    let mut ini = IniFile::default();
    ini.set("Game.nte", "game_directory", DEFAULT_GAME_DIRECTORY);
    ini.set("Game.nte", "backups_directory", DEFAULT_BACKUPS_DIRECTORY);
    ini.set("Preferences", "last_game", "nte");
    ini.set("BgService", "exe_path", "");
    ini.set("Preferences", "auto_use_last_packaging_path", "1");
    ini.set("Preferences", "gamebanana_install_after_download", "0");
    ini.set("Preferences", "restore_last_category", "0");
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
                crate::logger::AppLogger::global().warning("配置文件暂时被占用，正在重试保存。");
                std::thread::sleep(Duration::from_millis(delay));
            }
        }
    }
}

fn import_legacy_config(raw: &str) -> Result<String> {
    let raw = raw.trim_start_matches('\u{feff}');
    let mut ini = IniFile::default();
    for (section, fields) in parse_ini(raw, false)?.sections() {
        for (key, value) in fields {
            let target = match (section.as_str(), key.as_str()) {
                (
                    "Paths",
                    "game_directory" | "mods_directory" | "game_launcher" | "backups_directory"
                    | "workbench_mapping",
                )
                | ("Workbench", "aes_key")
                | ("Categories", "names")
                | (
                    "Preferences",
                    "mod_category_order" | "last_category" | "exclusive_install_exempt_groups",
                ) => "Game.nte",
                _ => section,
            };
            ini.set(target, key, value);
        }
    }
    ini.set("Preferences", "last_game", "nte");
    Ok(update_ini_text(raw, &ini))
}

fn read_config_at(path: &Path) -> Result<String> {
    if !path.try_exists()? {
        let legacy = ntemm_home_dir().join("NteModManager.ini");
        let migrate = path == config_root().join("config.ini")
            && std::env::var_os("NTEMM_USER_DATA").is_none()
            && std::env::var_os("NTEMM_CONFIG").is_none()
            && legacy.try_exists()?;
        let content = if migrate {
            import_legacy_config(&fs::read_to_string(&legacy).context("读取旧配置失败")?)?
        } else {
            serialize_ini(&default_ini())
        };
        write_text_atomically(path, &content, None)?;
        if migrate {
            AppLogger::global().info("已将原配置导入全局配置，保留旧文件。");
        }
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

fn get_bool(ini: &IniFile, section: &str, key: &str, fallback: bool) -> bool {
    match ini.get(section, key).map(str::trim) {
        Some("1") => true,
        Some("0") => false,
        Some(v) if v.eq_ignore_ascii_case("true") => true,
        Some(v) if v.eq_ignore_ascii_case("false") => false,
        _ => fallback,
    }
}

fn get_list(ini: &IniFile, section: &str, key: &str, fallback: &[String]) -> Vec<String> {
    match ini.get(section, key) {
        Some(raw) => split_list(Some(&unquote(raw))),
        None => fallback.to_vec(),
    }
}

impl Default for AppConfigData {
    fn default() -> Self {
        Self::defaults(Arc::default())
    }
}

impl AppConfigData {
    pub fn defaults(game: Arc<GameRules>) -> Self {
        build_config_from_ini(&default_ini(), config_file_path(), game)
    }

    /// 从候选游戏中恢复上次选择，指定单款游戏时原子写回选择。
    pub fn load(path: &Path, games: &[Arc<GameRules>]) -> Result<Self> {
        let raw = read_config_at(path)?;
        let mut ini = parse_ini(&raw, false)?;
        let last = unquote(ini.get("Preferences", "last_game").unwrap_or(""));
        let game = games
            .iter()
            .find(|g| g.id == last)
            .or_else(|| games.first())
            .context("没有可用的游戏规则")?;
        if last != game.id {
            ini.set("Preferences", "last_game", &game.id);
            write_text_atomically(path, &update_ini_text(&raw, &ini), Some(&raw))?;
        }
        Ok(build_config_from_ini(&ini, path.to_owned(), game.clone()))
    }

    pub fn read_config_file(&self) -> Result<String> {
        read_config_at(&self.config_path)
    }

    pub fn reload(&self) -> Result<Self> {
        Ok(build_config_from_ini(
            &parse_ini(&self.read_config_file()?, false)?,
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
        Path::new(&self.game_directory).is_absolute()
            && !self.game.paks.is_empty()
            && !self.game.project.is_empty()
            && self.game.engine == "UE5_6"
    }
}

// 显式指定旧 INI 时兼容原节名，其他游戏只读自己的区段。
fn game_section(ini: &IniFile, game: &GameRules) -> Option<String> {
    let section = format!("Game.{}", game.id);
    (game.id != "nte" || ini.has_section(&section)).then_some(section)
}

fn build_config_from_ini(ini: &IniFile, path: PathBuf, game: Arc<GameRules>) -> AppConfigData {
    let section = game_section(ini, &game);
    let section = section.as_deref();
    let paths = section.unwrap_or("Paths");
    let preferences = section.unwrap_or("Preferences");
    let get_path = |key| {
        ini.get(paths, key)
            .map(|v| unquote(v).trim().replace('\\', "/"))
            .unwrap_or_default()
    };
    let mods = get_path("mods_directory");
    let launcher = get_path("game_launcher");
    let mut game_directory = get_path("game_directory");
    if game_directory.is_empty() {
        game_directory = derive_game_directory(&game, &mods, &launcher);
    }
    if game_directory.is_empty() && game.id == "nte" && !ini.has_section(paths) {
        game_directory = DEFAULT_GAME_DIRECTORY.to_owned();
    }
    let resolve = |explicit: String, relative: &str| {
        if !explicit.is_empty() || game_directory.is_empty() || relative.is_empty() {
            explicit
        } else {
            format!("{}/{}", game_directory.trim_end_matches('/'), relative)
        }
    };
    let mods_directory = resolve(mods, &game.mods);
    let game_launcher = resolve(launcher, &game.launcher);
    let mut backups_directory = get_path("backups_directory");
    if backups_directory.is_empty() && game.id == "nte" {
        backups_directory = DEFAULT_BACKUPS_DIRECTORY.to_string();
    }
    let fps_forced = std::env::var("NTEMM_FPS").is_ok_and(|v| v.trim() == "1");

    AppConfigData {
        config_path: path,
        game_directory,
        mods_directory,
        backups_directory,
        game_launcher,
        bg_service_exe: ini
            .get("BgService", "exe_path")
            .map(|v| unquote(v).trim().replace('\\', "/"))
            .unwrap_or_default(),
        workbench_aes_key: ini
            .get(section.unwrap_or("Workbench"), "aes_key")
            .map(unquote)
            .unwrap_or_default(),
        workbench_mapping: get_path("workbench_mapping"),
        auto_use_last_packaging_path: get_bool(
            ini,
            "Preferences",
            "auto_use_last_packaging_path",
            true,
        ),
        exclusive_install_exempt_groups: get_list(
            ini,
            preferences,
            "exclusive_install_exempt_groups",
            &game.exempt_groups,
        ),
        categories: get_list(
            ini,
            section.unwrap_or("Categories"),
            "names",
            &game.categories,
        ),
        category_order: get_list(ini, preferences, "mod_category_order", &game.order),
        game,
        last_category: ini
            .get(preferences, "last_category")
            .map(|v| unquote(v).trim().to_string())
            .unwrap_or_default(),
        restore_last_category: get_bool(ini, "Preferences", "restore_last_category", false),
        fps_counter_enabled: get_bool(ini, "Debug", "fps_counter", false) || fps_forced,
        split_layout: SplitLayout::read(ini),
        gamebanana_install_after_download: get_bool(
            ini,
            "Preferences",
            "gamebanana_install_after_download",
            false,
        ),
    }
}

pub fn update_config(current: &AppConfigData, patch: AppConfigPatch) -> Result<AppConfigData> {
    let path = &current.config_path;
    let original = current.read_config_file()?;
    let mut ini = parse_ini(&original, false)?;
    let section = game_section(&ini, &current.game);
    let section = section.as_deref();
    let paths = section.unwrap_or("Paths");
    let preferences = section.unwrap_or("Preferences");
    if let Some(dir) = patch.game_directory {
        let base = normalize_slashes(&dir);
        if !base.is_empty() {
            ini.set(paths, "game_directory", base);
            ini.remove_key(paths, "mods_directory");
            ini.remove_key(paths, "game_launcher");
        }
    }
    if let Some(mods_dir) = patch.mods_directory {
        ini.set(paths, "mods_directory", normalize_slashes(&mods_dir));
    }
    if let Some(backups_dir) = patch.backups_directory {
        ini.set(paths, "backups_directory", normalize_slashes(&backups_dir));
    }
    if let Some(launcher) = patch.game_launcher {
        ini.set(paths, "game_launcher", normalize_slashes(&launcher));
    }
    if let Some(exe) = patch.bg_service_exe {
        ini.set("BgService", "exe_path", normalize_slashes(&exe));
    }
    remove_obsolete_keys(&mut ini);
    if let Some(aes) = patch.workbench_aes_key {
        ini.set(section.unwrap_or("Workbench"), "aes_key", aes.trim());
    }
    if let Some(mapping) = patch.workbench_mapping {
        ini.set(paths, "workbench_mapping", normalize_slashes(&mapping));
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
            preferences,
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
    if let Some(v) = patch.gamebanana_install_after_download {
        ini.set(
            "Preferences",
            "gamebanana_install_after_download",
            if v { "1" } else { "0" },
        );
    }

    if let Some(change) = patch.split_layout {
        change.apply(&mut ini);
    }
    if let Some(category) = patch.last_category {
        ini.set(preferences, "last_category", category);
    }
    if let Some(order) = patch.category_order {
        ini.set(preferences, "mod_category_order", order.join(","));
    }
    let next_text = update_ini_text(&original, &ini);
    write_text_atomically(path, &next_text, Some(&original))?;
    Ok(build_config_from_ini(
        &parse_ini(&next_text, false)?,
        path.to_owned(),
        current.game.clone(),
    ))
}
