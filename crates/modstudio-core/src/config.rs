//! 通用设置保存到全局配置，路径、分类与密钥保存到当前游戏的配置。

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
mod storage;
pub use layout::{LayoutChange, SplitLayout};
use storage::{ConfigWrite, load_game_settings, set_game_field};

#[cfg(test)]
mod tests;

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
    pub backups_directory: Option<String>,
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

fn path_value(ini: &IniFile, key: &str) -> String {
    ini.get("Paths", key)
        .map(|v| unquote(v).trim().replace('\\', "/"))
        .unwrap_or_default()
}

fn resolve_game_path(root: &str, relative: &str) -> String {
    if root.is_empty() || relative.is_empty() {
        String::new()
    } else {
        format!("{}/{}", root.trim_end_matches('/'), relative)
    }
}

fn default_ini() -> IniFile {
    let mut ini = IniFile::default();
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

fn read_config_at(path: &Path) -> Result<String> {
    if !path.try_exists()? {
        let legacy = ntemm_home_dir().join("NteModManager.ini");
        let migrate = path == config_root().join("config.ini")
            && std::env::var_os("NTEMM_USER_DATA").is_none()
            && std::env::var_os("NTEMM_CONFIG").is_none()
            && legacy.try_exists()?;
        let content = if migrate {
            fs::read_to_string(&legacy)
                .context("读取旧配置失败")?
                .trim_start_matches('\u{feff}')
                .to_owned()
        } else {
            serialize_ini(&default_ini())
        };
        write_text_atomically(path, &content, None)?;
        if migrate {
            AppLogger::global().info("已读取原异环配置，保留旧文件。");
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
        let mut ini = parse_ini(raw.trim_start_matches('\u{feff}'), false)?;
        let last = unquote(ini.get("Preferences", "last_game").unwrap_or(""));
        let game = games
            .iter()
            .find(|g| g.id == last)
            .or_else(|| games.first())
            .context("没有可用的游戏规则")?;
        let mut changes = Vec::new();
        let global = ini.clone();
        let local = load_game_settings(&mut ini, games, game, &mut changes)?;
        let migrated = changes.len();
        if last != game.id {
            ini.set("Preferences", "last_game", &game.id);
        }
        if ini != global {
            changes.push(ConfigWrite::new(path, raw, &ini));
        }
        ConfigWrite::commit(&changes)?;
        if migrated > 0 {
            AppLogger::global().info(format!("已更新 {migrated} 款游戏的专属配置。"));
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
            &self.game.read_ini()?.1,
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

fn build_config_from_ini(
    ini: &IniFile,
    local: &IniFile,
    path: PathBuf,
    game: Arc<GameRules>,
) -> AppConfigData {
    let game_directory = path_value(local, "game_directory");
    let resolve = |relative: &str, legacy: &str| {
        if game_directory.is_empty() {
            path_value(local, legacy)
        } else {
            resolve_game_path(&game_directory, relative)
        }
    };
    let mods_directory = resolve(&game.mods, "mods_directory");
    let game_launcher = resolve(&game.launcher, "game_launcher");
    let mut backups_directory = path_value(local, "backups_directory");
    if backups_directory.is_empty() && game.id == "nte" {
        backups_directory = DEFAULT_BACKUPS_DIRECTORY.to_string();
    }
    let categories = split_list(local.get("Categories", "names").map(unquote).as_deref());
    let mut category_order = split_list(
        local
            .get("Categories", "mod_category_order")
            .or_else(|| local.get("Categories", "order"))
            .map(unquote)
            .as_deref(),
    );
    if category_order.is_empty() {
        category_order.clone_from(&categories);
    }
    let exclusive_install_exempt_groups = split_list(
        local
            .get("Categories", "exclusive_install_exempt_groups")
            .or_else(|| local.get("Categories", "exempt_groups"))
            .map(unquote)
            .as_deref(),
    );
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
        workbench_aes_key: local
            .get("Workbench", "aes_key")
            .map(unquote)
            .unwrap_or_default(),
        workbench_mapping: path_value(local, "workbench_mapping"),
        auto_use_last_packaging_path: get_bool(
            ini,
            "Preferences",
            "auto_use_last_packaging_path",
            true,
        ),
        exclusive_install_exempt_groups,
        categories,
        category_order,
        game,
        last_category: local
            .get("Categories", "last_category")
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
    let global = parse_ini(original.trim_start_matches('\u{feff}'), false)?;
    let mut ini = global.clone();
    let (game_raw, before) = current.game.read_ini()?;
    let mut local = before.clone();
    if let Some(dir) = patch.game_directory {
        let base = normalize_slashes(&dir);
        if !base.is_empty() {
            local.set("Paths", "game_directory", base);
            local.remove_key("Paths", "mods_directory");
            local.remove_key("Paths", "game_launcher");
        }
    }
    if let Some(backups_dir) = patch.backups_directory {
        local.set(
            "Paths",
            "backups_directory",
            normalize_slashes(&backups_dir),
        );
    }
    if let Some(exe) = patch.bg_service_exe {
        ini.set("BgService", "exe_path", normalize_slashes(&exe));
    }
    remove_obsolete_keys(&mut ini);
    if let Some(aes) = patch.workbench_aes_key {
        local.set("Workbench", "aes_key", aes.trim());
    }
    if let Some(mapping) = patch.workbench_mapping {
        local.set("Paths", "workbench_mapping", normalize_slashes(&mapping));
    }
    if let Some(v) = patch.auto_use_last_packaging_path {
        ini.set(
            "Preferences",
            "auto_use_last_packaging_path",
            if v { "1" } else { "0" },
        );
    }
    if let Some(groups) = patch.exclusive_install_exempt_groups {
        set_game_field(
            &mut local,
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
        local.set("Categories", "last_category", category);
    }
    if let Some(order) = patch.category_order {
        set_game_field(
            &mut local,
            "Categories",
            "mod_category_order",
            order.join(","),
        );
    }
    let mut changes = Vec::new();
    if local != before {
        let target = current
            .game
            .path
            .as_deref()
            .context("找不到当前游戏的配置文件")?;
        changes.push(ConfigWrite::new(target, game_raw, &local));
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
