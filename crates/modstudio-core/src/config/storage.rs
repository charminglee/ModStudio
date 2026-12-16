use super::{GameRules, path_value, resolve_game_path, write_text_atomically};
use crate::ini::{IniFile, update_ini_text};
use crate::logger::AppLogger;
use anyhow::{Context, Result};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub(super) struct ConfigWrite {
    path: PathBuf,
    original: String,
    next: String,
}

impl ConfigWrite {
    pub(super) fn new(path: &Path, original: String, ini: &IniFile) -> Self {
        let text = original.trim_start_matches('\u{feff}');
        let mut next = update_ini_text(text, ini);
        if text.len() != original.len() {
            next.insert(0, '\u{feff}');
        }
        Self {
            path: path.to_owned(),
            original,
            next,
        }
    }

    // 先保存游戏文件，再移除全局旧值。回滚同样检查磁盘版本，避免覆盖外部编辑。
    pub(super) fn commit(changes: &[Self]) -> Result<()> {
        for (index, change) in changes.iter().enumerate() {
            if change.original == change.next {
                continue;
            }
            if let Err(error) =
                write_text_atomically(&change.path, &change.next, Some(&change.original))
            {
                AppLogger::global().error(format!(
                    "保存配置失败：{}，{error:#}",
                    change.path.display()
                ));
                for saved in changes[..index].iter().rev() {
                    if saved.original != saved.next
                        && let Err(rollback) =
                            write_text_atomically(&saved.path, &saved.original, Some(&saved.next))
                    {
                        AppLogger::global().error(format!(
                            "回滚配置失败：{}，{rollback:#}",
                            saved.path.display()
                        ));
                    }
                }
                return Err(error);
            }
        }
        Ok(())
    }
}

pub(super) fn set_game_field(
    ini: &mut IniFile,
    section: &str,
    key: &str,
    value: impl Into<String>,
) {
    match key {
        "mod_category_order" => ini.remove_key("Categories", "order"),
        "exclusive_install_exempt_groups" => ini.remove_key("Categories", "exempt_groups"),
        _ => {}
    }
    ini.set(section, key, value);
}

// 同时兼容原版异环的分节布局和多游戏版本的 [Game.<id>]。
fn destination<'a>(section: &'a str, key: &str) -> Option<(&'a str, &'static str)> {
    let (legacy, target) = match key {
        "game_directory" | "mods_directory" | "game_launcher" | "backups_directory"
        | "workbench_mapping" => ("Paths", "Paths"),
        "aes_key" => ("Workbench", "Workbench"),
        "names" => ("Categories", "Categories"),
        "mod_category_order" | "last_category" | "exclusive_install_exempt_groups" => {
            ("Preferences", "Categories")
        }
        _ => return None,
    };
    let id = if section == legacy {
        "nte"
    } else {
        section.strip_prefix("Game.")?
    };
    Some((id, target))
}

// 只有能从同一安装目录无损还原时，才删除旧版绝对路径。
fn migrate_game_paths(ini: &mut IniFile, game: &GameRules) {
    let paths = [
        ("mods_directory", &game.mods),
        ("game_launcher", &game.launcher),
    ];
    if paths.iter().all(|(key, _)| ini.get("Paths", key).is_none()) {
        return;
    }
    let mut root = path_value(ini, "game_directory");
    let infer_root = root.is_empty();
    for (key, relative) in paths {
        let absolute = path_value(ini, key);
        let absolute = absolute.trim_end_matches('/');
        if absolute.is_empty() {
            continue;
        }
        if root.is_empty()
            && !relative.is_empty()
            && let Some(prefix) = Path::new(absolute)
                .ancestors()
                .nth(Path::new(relative).components().count())
            && prefix.is_absolute()
        {
            root = prefix.to_string_lossy().into_owned();
        }
        if !resolve_game_path(&root, relative).eq_ignore_ascii_case(absolute) {
            AppLogger::global().warning(format!(
                "「{}」的旧路径与适配规则不符，已保留原配置，请在设置中核对游戏安装目录。",
                game.name
            ));
            return;
        }
    }
    if infer_root && !root.is_empty() {
        ini.set("Paths", "game_directory", root);
    }
    for (key, _) in paths {
        ini.remove_key("Paths", key);
    }
}

pub(super) fn load_game_settings(
    global: &mut IniFile,
    games: &[Arc<GameRules>],
    current: &GameRules,
    changes: &mut Vec<ConfigWrite>,
) -> Result<IniFile> {
    let mut retained = IniFile::default();
    let mut pending = std::collections::BTreeMap::new();
    for (section, fields) in global.sections() {
        for (key, value) in fields {
            if let Some((id, target)) = destination(section, key)
                && let Some(game) = games.iter().find(|g| g.id == id && g.path.is_some())
            {
                let (_, fields) = pending
                    .entry(id)
                    .or_insert_with(|| (game.as_ref(), Vec::new()));
                fields.push((target, key, value));
            } else {
                retained.set(section, key, value);
            }
        }
    }
    let migrating = !pending.is_empty();
    if current.path.is_some() {
        pending
            .entry(&current.id)
            .or_insert_with(|| (current, Vec::new()));
    }
    let mut selected = None;
    for (_, (game, fields)) in pending {
        let (original, mut local) = game.read_ini()?;
        let before = local.clone();
        for (section, key, value) in fields {
            set_game_field(&mut local, section, key, value);
        }
        migrate_game_paths(&mut local, game);
        if local != before {
            let path = game.path.as_deref().context("找不到游戏配置文件")?;
            changes.push(ConfigWrite::new(path, original, &local));
        }
        if game.id == current.id {
            selected = Some(local);
        }
    }
    if migrating {
        *global = retained;
    }
    match selected {
        Some(ini) => Ok(ini),
        None => Ok(current.read_ini()?.1),
    }
}
