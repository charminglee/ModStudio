//! 无损 INI 解析、序列化与保留注释的原位更新器（100% 对齐旧版 ini.ts 语义）。

use std::collections::HashMap;

use anyhow::{Result, bail};

/// 保持插入顺序的节内键值映射。
pub type IniSection = Vec<(String, String)>;

/// 保持节顺序与键顺序的 INI 文档结构（空字符串节名 `""` 表示匿名顶层键）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IniFile {
    sections: Vec<(String, IniSection)>,
}

impl IniFile {
    pub fn get(&self, section: &str, key: &str) -> Option<&str> {
        let entries = self.section(section)?;
        entries
            .iter()
            .rev()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    pub fn section(&self, section: &str) -> Option<&[(String, String)]> {
        self.sections
            .iter()
            .find(|(name, _)| name == section)
            .map(|(_, entries)| entries.as_slice())
    }

    pub fn set(&mut self, section: &str, key: &str, value: impl Into<String>) {
        let value = value.into();
        if let Some((_, entries)) = self.sections.iter_mut().find(|(name, _)| name == section) {
            if let Some((_, existing)) = entries.iter_mut().find(|(k, _)| k == key) {
                *existing = value;
            } else {
                entries.push((key.to_string(), value));
            }
        } else {
            self.sections
                .push((section.to_string(), vec![(key.to_string(), value)]));
        }
    }

    pub fn remove_key(&mut self, section: &str, key: &str) {
        if let Some((_, entries)) = self.sections.iter_mut().find(|(name, _)| name == section) {
            entries.retain(|(k, _)| k != key);
        }
    }

    pub fn has_section(&self, section: &str) -> bool {
        self.sections.iter().any(|(name, _)| name == section)
    }

    pub fn sections(&self) -> &[(String, IniSection)] {
        &self.sections
    }
}

fn parse_section_header(line: &str) -> Option<&str> {
    let inner = line.strip_prefix('[')?.strip_suffix(']')?;
    Some(inner.trim())
}

/// 解析 INI 文本；`strict = true` 时遇到无效行返回中文错误信息。
pub fn parse_ini(text: &str, strict: bool) -> Result<IniFile> {
    let mut doc = IniFile::default();
    let mut current_section = String::new();

    for (index, raw_line) in text.lines().enumerate() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if let Some(section) = parse_section_header(line) {
            if strict && section.is_empty() {
                bail!("第 {} 行节名不能为空。", index + 1);
            }
            current_section = section.to_string();
            if !doc.has_section(&current_section) {
                doc.sections.push((current_section.clone(), Vec::new()));
            }
            continue;
        }
        let Some((raw_key, raw_value)) = line.split_once('=') else {
            if strict {
                bail!("第 {} 行格式无效，请使用 [节名] 或 键=值。", index + 1);
            }
            continue;
        };
        let key = raw_key.trim();
        if key.is_empty() {
            if strict {
                bail!("第 {} 行格式无效，请使用 [节名] 或 键=值。", index + 1);
            }
            continue;
        }
        doc.set(&current_section, key, raw_value.trim());
    }
    Ok(doc)
}

fn format_value(value: &str) -> String {
    let needs_quote = value.starts_with([';', '#', ' ', '\t'])
        || value.ends_with([';', ' ', '\t'])
        || value.contains('\n');
    if needs_quote {
        serde_json::to_string(value).unwrap_or_else(|_| format!("\"{value}\""))
    } else {
        value.to_string()
    }
}

/// 将结构化 INI 序列化为 CRLF 文本。
pub fn serialize_ini(ini: &IniFile) -> String {
    let mut lines = Vec::new();
    if let Some(anonymous) = ini.section("")
        && !anonymous.is_empty()
    {
        for (k, v) in anonymous {
            lines.push(format!("{k}={}", format_value(v)));
        }
        lines.push(String::new());
    }
    for (name, entries) in ini.sections() {
        if name.is_empty() || entries.is_empty() {
            continue;
        }
        lines.push(format!("[{name}]"));
        for (k, v) in entries {
            lines.push(format!("{k}={}", format_value(v)));
        }
        lines.push(String::new());
    }
    lines.join("\r\n")
}

/// 将结构化设置写回原始 INI 文本，保留未修改行、注释与空行。
pub fn update_ini_text(original: &str, next: &IniFile) -> String {
    let before = parse_ini(original, false).unwrap_or_default();
    let mut pending: Vec<(String, Vec<(String, String)>)> = next.sections().to_vec();
    let mut last_line: HashMap<String, usize> = HashMap::new();
    let mut current_section = String::new();

    let raw_lines: Vec<&str> = if original.is_empty() {
        Vec::new()
    } else {
        original
            .split('\n')
            .map(|line| line.trim_end_matches('\r'))
            .collect()
    };

    let mut processed: Vec<Option<String>> = Vec::with_capacity(raw_lines.len());
    for (index, raw) in raw_lines.iter().enumerate() {
        let trimmed = raw.trim();
        if let Some(header) = parse_section_header(trimmed) {
            current_section = header.to_string();
            last_line.insert(current_section.clone(), index);
            if next.has_section(&current_section) {
                processed.push(Some((*raw).to_string()));
            } else {
                processed.push(None);
            }
            continue;
        }
        if trimmed.is_empty() || trimmed.starts_with(';') || trimmed.starts_with('#') {
            processed.push(Some((*raw).to_string()));
            continue;
        }
        let Some((raw_key, _)) = trimmed.split_once('=') else {
            processed.push(Some((*raw).to_string()));
            continue;
        };
        let key = raw_key.trim();
        if key.is_empty() {
            processed.push(Some((*raw).to_string()));
            continue;
        }
        let Some(next_value) = next.get(&current_section, key) else {
            processed.push(None);
            continue;
        };

        last_line.insert(current_section.clone(), index);
        if let Some((_, entries)) = pending.iter_mut().find(|(s, _)| s == &current_section) {
            entries.retain(|(k, _)| k != key);
        }
        if before.get(&current_section, key) == Some(next_value) {
            processed.push(Some((*raw).to_string()));
        } else if let Some(eq_pos) = raw.find('=') {
            let prefix = &raw[..=eq_pos];
            let rest = &raw[eq_pos + 1..];
            let indent_len = rest.len() - rest.trim_start().len();
            let indent = &rest[..indent_len];
            processed.push(Some(format!(
                "{prefix}{indent}{}",
                format_value(next_value)
            )));
        } else {
            processed.push(Some(format!("{key}={}", format_value(next_value))));
        }
    }

    let mut insertions: HashMap<isize, Vec<String>> = HashMap::new();
    let mut new_sections: Vec<String> = Vec::new();
    for (section_name, entries) in pending {
        if entries.is_empty() {
            continue;
        }
        let props: Vec<String> = entries
            .into_iter()
            .map(|(k, v)| format!("{k}={}", format_value(&v)))
            .collect();
        if let Some(&idx) = last_line.get(&section_name) {
            insertions.entry(idx as isize).or_default().extend(props);
        } else if !section_name.is_empty() {
            new_sections.push(format!("[{section_name}]"));
            new_sections.extend(props);
            new_sections.push(String::new());
        } else {
            insertions.entry(-1).or_default().extend(props);
        }
    }

    let mut out = Vec::new();
    if let Some(leading) = insertions.remove(&-1) {
        out.extend(leading);
    }
    for (index, maybe_line) in processed.into_iter().enumerate() {
        if let Some(line) = maybe_line {
            out.push(line);
        }
        if let Some(extra) = insertions.remove(&(index as isize)) {
            out.extend(extra);
        }
    }
    if !new_sections.is_empty() {
        if out.last().is_some_and(|line| !line.is_empty()) {
            out.push(String::new());
        }
        out.extend(new_sections);
    }

    out.join("\r\n")
}

/// 按逗号分割配置列表并去除空白项。
pub fn split_list(value: Option<&str>) -> Vec<String> {
    let Some(raw) = value else {
        return Vec::new();
    };
    raw.split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_string)
        .collect()
}

/// 去除首尾成对引号。
pub fn unquote(value: &str) -> String {
    if value.len() >= 2 && value.starts_with('"') && value.ends_with('"') {
        serde_json::from_str::<String>(value)
            .unwrap_or_else(|_| value[1..value.len() - 1].to_string())
    } else {
        value.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_comments_and_updates_modified_keys_in_place() {
        let original = "; 顶部注释\r\n[Paths]\r\nmods_directory = E:/Game/~mods\r\npython_executable = E:/py/python.exe\r\n\r\n[Preferences]\r\nrestore_last_category=0\r\n";
        let mut parsed = parse_ini(original, true).unwrap();
        parsed.set("Preferences", "restore_last_category", "1");
        parsed.set("BgService", "enabled", "1");

        let updated = update_ini_text(original, &parsed);
        assert!(updated.contains("; 顶部注释"));
        assert!(updated.contains("python_executable = E:/py/python.exe"));
        assert!(updated.contains("restore_last_category=1"));
        assert!(updated.contains("[BgService]\r\nenabled=1"));
    }
}
