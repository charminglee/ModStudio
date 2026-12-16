use super::write_text_atomically;
use crate::ini::{IniFile, update_ini_text};
use crate::logger::AppLogger;
use anyhow::Result;
use std::path::{Path, PathBuf};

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

    pub(super) fn game(path: &Path, original: String, ini: &IniFile) -> Self {
        let mut write = Self::new(path, original, ini);
        for old in [
            "; game_directory 填游戏安装根目录，launcher、mods 和 paks 均相对于它。",
            "; launcher、mods 和 paks 相对于游戏安装目录，其余路径填写本机绝对路径。",
            "; 以下路径都相对于用户选择的游戏安装目录。",
        ] {
            let header = format!("{old}\r\n[Paths]");
            if write.next.contains(&header) {
                write.next = write.next.replace(
                    &header,
                    "; 各项独立填写绝对路径，属性映射文件留空时使用默认映射。\r\n[Paths]",
                );
                break;
            }
        }
        write
    }

    // 先保存游戏文件，再保存全局设置。回滚同样检查磁盘版本，避免覆盖外部编辑。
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
