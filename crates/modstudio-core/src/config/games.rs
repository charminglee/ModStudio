use super::{ConfigWrite, migrate_game_paths, write_text_atomically};
use crate::ini::{IniFile, parse_ini, split_list, unquote};
use crate::logger::AppLogger;
use crate::paths::config_root;
use anyhow::{Context, Result, ensure};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub(super) const DEFAULT_GAME_ID: &str = "nte";

struct BuiltinGame {
    id: &'static str,
    ini: &'static str,
    logo: Option<&'static [u8]>,
    icon: Option<&'static [u8]>,
}

include!(concat!(env!("OUT_DIR"), "/games.rs"));

impl BuiltinGame {
    fn find(id: &str) -> Option<&'static Self> {
        BUILTINS.iter().find(|game| game.id == id)
    }

    fn rules(&self) -> GameRules {
        GameRules::parse(self.id, self.ini)
            .unwrap_or_else(|error| panic!("内置游戏「{}」的规则无效：{error:#}", self.id))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameRules {
    pub(super) path: Option<PathBuf>,
    pub id: String,
    pub name: String,
    pub theme: String,
    pub processes: Vec<String>,
    pub process_fragments: Vec<String>,
    pub format: String,
    pub rename_suffix: String,
    pub gamebanana_id: Option<u64>,
    pub ayakamods_url: Option<String>,
    pub project: String,
    pub engine: String,
    pub pak_version: String,
    pub morph_patch: String,
    pub default_mapping: String,
}

impl Default for GameRules {
    fn default() -> Self {
        BuiltinGame::find(DEFAULT_GAME_ID)
            .expect("缺少默认游戏的适配规则")
            .rules()
    }
}

impl GameRules {
    pub fn config_path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn parse(id: &str, raw: &str) -> Result<Self> {
        let mut ini = parse_ini(raw.trim_start_matches('\u{feff}'), true)?;
        migrate_game_paths(&mut ini)?;
        Self::from_ini(id, &ini)
    }

    pub(super) fn from_ini(id: &str, ini: &IniFile) -> Result<Self> {
        ensure!(
            !id.is_empty()
                && id.bytes().all(|b| b.is_ascii_lowercase()
                    || b.is_ascii_digit()
                    || matches!(b, b'_' | b'-')),
            "游戏目录名无效"
        );
        let get = |section, key| {
            unquote(ini.get(section, key).unwrap_or(""))
                .trim()
                .to_owned()
        };
        let list = |section, key| split_list(Some(&get(section, key)));
        let name = get("Game", "name");
        let theme = get("Game", "theme");
        ensure!(get("Game", "version") == "1", "不支持的适配规则版本");
        ensure!(!name.is_empty() && !theme.is_empty(), "游戏名称或主题为空");
        let filename = |key| -> Result<String> {
            let value = get("Workbench", key);
            ensure!(
                value.is_empty()
                    || (Path::new(&value).file_name() == Some(value.as_ref())
                        && !value.contains(['/', '\\', ':'])),
                "工作台字段无效：{key}"
            );
            Ok(value)
        };
        let ayaka = get("Community", "ayakamods_path");
        let ayakamods_url = (ayaka.starts_with("/games/")
            && !ayaka.contains("..")
            && ayaka
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"/-_.".contains(&b)))
        .then(|| format!("https://ayakamods.com{ayaka}"));
        let rename_suffix = get("Mods", "rename_suffix");
        ensure!(
            rename_suffix
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_')),
            "包文件后缀无效"
        );
        Ok(Self {
            path: None,
            id: id.to_owned(),
            name,
            theme,
            processes: list("Process", "names"),
            process_fragments: list("Process", "contains"),
            format: get("Mods", "format"),
            rename_suffix,
            gamebanana_id: get("Community", "gamebanana_id")
                .parse()
                .ok()
                .filter(|&v| v > 0),
            ayakamods_url,
            project: filename("project")?,
            engine: get("Workbench", "engine"),
            pak_version: get("Workbench", "pak_version"),
            morph_patch: get("Workbench", "morph_patch"),
            default_mapping: filename("default_mapping")?,
        })
    }

    pub(super) fn template(&self) -> &'static str {
        BuiltinGame::find(&self.id).map_or("", |game| game.ini)
    }

    pub fn builtin_logo(&self) -> Option<&'static [u8]> {
        BuiltinGame::find(&self.id)?.logo
    }

    pub fn builtin_icon(&self) -> Option<&'static [u8]> {
        BuiltinGame::find(&self.id)?.icon
    }

    pub(super) fn read_ini(&self) -> Result<(String, IniFile)> {
        let raw = match &self.path {
            Some(path) => fs::read_to_string(path)
                .with_context(|| format!("读取游戏配置失败：{}", path.display()))?,
            None => self.template().to_owned(),
        };
        let ini = parse_ini(raw.trim_start_matches('\u{feff}'), true)?;
        Ok((raw, ini))
    }

    pub(super) fn load_ini(&self) -> Result<IniFile> {
        let (raw, mut ini) = self.read_ini()?;
        if migrate_game_paths(&mut ini)?
            && let Some(path) = &self.path
        {
            ConfigWrite::commit(&[ConfigWrite::game(path, raw, &ini)])?;
            AppLogger::global().info(format!("已将游戏路径转换为绝对路径：{}", path.display()));
        }
        Ok(ini)
    }

    pub fn supports_library(&self) -> bool {
        self.format == "ue_iostore"
            && (!self.processes.is_empty() || !self.process_fragments.is_empty())
    }

    pub fn supports_packages(&self) -> bool {
        self.format == "ue_iostore"
            && self.engine == "UE5_6"
            && self.pak_version == "V11"
            && !self.project.is_empty()
            && matches!(self.morph_patch.as_str(), "nte" | "none")
    }

    pub fn data_dir(&self) -> PathBuf {
        self.path.as_deref().and_then(Path::parent).map_or_else(
            || config_root().join("games").join(&self.id),
            Path::to_owned,
        )
    }

    fn sort_key(&self) -> (bool, &str) {
        (self.id != DEFAULT_GAME_ID, &self.id)
    }

    pub fn builtins() -> Vec<Arc<Self>> {
        let mut rules: Vec<_> = BUILTINS.iter().map(|game| Arc::new(game.rules())).collect();
        rules.sort_by(|a, b| a.sort_key().cmp(&b.sort_key()));
        rules
    }

    pub fn discover(root: &Path) -> Result<Vec<Arc<Self>>> {
        let games = root.join("games");
        for game in BUILTINS {
            let path = games.join(game.id).join("game.ini");
            if !path.try_exists()? {
                let content = game.ini.replace("\r\n", "\n").replace('\n', "\r\n");
                write_text_atomically(&path, &content, None)?;
                AppLogger::global().info(format!("已创建游戏适配规则：{}", path.display()));
            }
        }
        let mut rules = Vec::new();
        for dir in fs::read_dir(&games)? {
            let dir = dir?;
            if !dir.file_type()?.is_dir() {
                continue;
            }
            let id = dir.file_name().to_string_lossy().into_owned();
            let path = dir.path().join("game.ini");
            if !path.is_file() {
                continue;
            }
            match fs::read_to_string(&path)
                .map_err(anyhow::Error::from)
                .and_then(|raw| Self::parse(&id, &raw))
            {
                Ok(mut game) => {
                    game.path = Some(path);
                    rules.push(Arc::new(game));
                }
                Err(error) => AppLogger::global().warning(format!(
                    "已跳过无效游戏规则「{}」：{error:#}",
                    path.display()
                )),
            }
        }
        rules.sort_by(|a, b| a.sort_key().cmp(&b.sort_key()));
        Ok(rules)
    }
}
