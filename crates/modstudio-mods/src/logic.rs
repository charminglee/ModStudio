//! 分类归属、二级名称分组、分类排序与整合包识别纯逻辑（100% 对齐旧版 shared 算法）。

use std::collections::HashMap;

use crate::{ModFileEntry, ModInfo, SubModInfo};

pub const ALL_CATEGORY: &str = "全部";
pub const OTHER_CATEGORY: &str = "其他";
pub const MANIFEST_FILE_NAME: &str = ".nte-mod-manager.json";

/// 清洗并去重普通分类列表（自动排除「全部」与「其他」）。
pub fn normalize_categories(categories: &[String]) -> Vec<String> {
    let mut normalized = Vec::new();
    for raw in categories {
        let name = raw.trim();
        if name.is_empty() || name == ALL_CATEGORY || name == OTHER_CATEGORY {
            continue;
        }
        if !normalized.iter().any(|existing| existing == name) {
            normalized.push(name.to_string());
        }
    }
    normalized
}

/// 按持久化排序结果重排分类，并把新增未排序分类按原顺序补齐在后。
pub fn ordered_categories(categories: &[String], requested_order: &[String]) -> Vec<String> {
    let mut ordered = Vec::new();
    for category in requested_order {
        if categories.iter().any(|c| c == category) && !ordered.iter().any(|c| c == category) {
            ordered.push(category.clone());
        }
    }
    for category in categories {
        if !ordered.iter().any(|c| c == category) {
            ordered.push(category.clone());
        }
    }
    ordered
}

fn parse_mod_name<'a>(mod_name: &'a str, categories: &[String]) -> Option<(&'a str, &'a str)> {
    let parts: Vec<&str> = mod_name.split('-').collect();
    if parts.len() != 2 && parts.len() != 3 {
        return None;
    }
    if parts.iter().any(|part| part.trim().is_empty()) {
        return None;
    }
    let category = parts[0].trim();
    if !categories.iter().any(|c| c == category) {
        return None;
    }
    Some((category, parts[1].trim()))
}

pub fn category_for_mod<'a>(mod_info: &'a ModInfo, categories: &[String]) -> &'a str {
    parse_mod_name(&mod_info.name, categories)
        .map(|(cat, _)| cat)
        .unwrap_or(OTHER_CATEGORY)
}

pub fn secondary_name_for_mod<'a>(mod_info: &'a ModInfo, categories: &[String]) -> &'a str {
    parse_mod_name(&mod_info.name, categories)
        .map(|(_, secondary)| secondary)
        .unwrap_or("")
}

pub fn count_by_category(mods: &[ModInfo], categories: &[String]) -> HashMap<String, usize> {
    let mut counts = HashMap::new();
    counts.insert(ALL_CATEGORY.to_string(), mods.len());
    for item in mods {
        let cat = category_for_mod(item, categories).to_string();
        *counts.entry(cat).or_insert(0) += 1;
    }
    counts
}

pub fn filter_by_category<'a>(
    mods: &'a [ModInfo],
    category: &str,
    categories: &[String],
) -> Vec<&'a ModInfo> {
    if category == ALL_CATEGORY {
        return mods.iter().collect();
    }
    mods.iter()
        .filter(|item| category_for_mod(item, categories) == category)
        .collect()
}

/// 按二级名称分组，组内保持原始扫描顺序。
pub struct ModGroup<'a> {
    pub secondary: String,
    pub mods: Vec<&'a ModInfo>,
}

pub fn group_by_secondary_name<'a>(
    mods: &[&'a ModInfo],
    categories: &[String],
) -> Vec<ModGroup<'a>> {
    let mut groups: Vec<ModGroup<'a>> = Vec::new();
    let mut index_by_name: HashMap<String, usize> = HashMap::new();
    for &item in mods {
        let sec = secondary_name_for_mod(item, categories);
        let key = if sec.is_empty() {
            OTHER_CATEGORY.to_string()
        } else {
            sec.to_string()
        };
        if let Some(&idx) = index_by_name.get(&key) {
            groups[idx].mods.push(item);
        } else {
            index_by_name.insert(key.clone(), groups.len());
            groups.push(ModGroup {
                secondary: key,
                mods: vec![item],
            });
        }
    }
    groups
}

fn contains_package(entry: &ModFileEntry) -> bool {
    if entry.directory {
        entry.children.iter().any(contains_package)
    } else {
        let lower = entry.name.to_ascii_lowercase();
        lower.ends_with(".pak") || lower.ends_with(".ucas") || lower.ends_with(".utoc")
    }
}

/// 根目录至少有两个一级目录含 `.pak`／`.ucas`／`.utoc` 资源时识别为整合包。
pub fn bundle_children(files: &[ModFileEntry], disabled: &[String]) -> Vec<SubModInfo> {
    let children: Vec<&ModFileEntry> = files
        .iter()
        .filter(|entry| entry.directory && contains_package(entry))
        .collect();
    if children.len() < 2 {
        return Vec::new();
    }
    children
        .into_iter()
        .map(|entry| SubModInfo {
            name: entry.name.clone(),
            size_bytes: entry.size_bytes,
            enabled: !disabled.iter().any(|name| name == &entry.name),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dummy_mod(name: &str) -> ModInfo {
        ModInfo {
            name: name.to_string(),
            source_path: String::new(),
            size_bytes: 0,
            files: Vec::new(),
            imported_at: String::new(),
            installed: false,
            installation: None,
            invalid: false,
            sub_mods: None,
        }
    }

    #[test]
    fn categorizes_and_groups_mods_consistently() {
        let cats = vec!["黑羽".to_string(), "薄荷".to_string()];
        let mods = [
            dummy_mod("黑羽-泳装-白"),
            dummy_mod("黑羽-泳装-黑"),
            dummy_mod("未归类模组"),
        ];
        assert_eq!(category_for_mod(&mods[0], &cats), "黑羽");
        assert_eq!(category_for_mod(&mods[2], &cats), OTHER_CATEGORY);

        let refs: Vec<&ModInfo> = mods.iter().collect();
        let groups = group_by_secondary_name(&refs, &cats);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].secondary, "泳装");
        assert_eq!(groups[0].mods.len(), 2);
        assert_eq!(groups[1].secondary, OTHER_CATEGORY);
    }

    #[test]
    fn identifies_bundle_with_two_or_more_package_folders() {
        let files = vec![
            ModFileEntry {
                name: "PartA".to_string(),
                size_bytes: 100,
                directory: true,
                children: vec![ModFileEntry {
                    name: "A_P.pak".to_string(),
                    size_bytes: 100,
                    directory: false,
                    children: Vec::new(),
                }],
            },
            ModFileEntry {
                name: "PartB".to_string(),
                size_bytes: 200,
                directory: true,
                children: vec![ModFileEntry {
                    name: "B_P.utoc".to_string(),
                    size_bytes: 200,
                    directory: false,
                    children: Vec::new(),
                }],
            },
        ];
        let subs = bundle_children(&files, &["PartB".to_string()]);
        assert_eq!(subs.len(), 2);
        assert!(subs[0].enabled);
        assert!(!subs[1].enabled);
    }
}
