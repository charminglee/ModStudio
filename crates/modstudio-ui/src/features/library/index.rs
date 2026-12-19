use super::format_imported_at;
use modstudio_core::cache::format_bytes;
use modstudio_mods::ModInfo;
use modstudio_mods::logic::{
    ALL_CATEGORY, OTHER_CATEGORY, category_for_mod, normalize_categories, secondary_name_for_mod,
};
use std::collections::{HashMap, HashSet};

/// 与一次扫描的模组按下标对应。分类规则变化时一起重建，筛选和换色复用。
#[derive(Debug, Default)]
pub(super) struct LibraryIndex {
    pub categories_raw: Vec<String>,
    pub normalized: Vec<String>,
    pub category_counts: HashMap<String, usize>,
    pub groups: Vec<String>,
    pub shared_group_names: HashSet<String>,
    pub items: Vec<IndexedMod>,
}

#[derive(Debug)]
pub(super) struct IndexedMod {
    pub category: String,
    pub group: usize,
    pub search: String,
    pub meta_line: String,
    pub bundle_badge: Option<String>,
}

impl LibraryIndex {
    pub fn new(mods: &[ModInfo], categories: &[String]) -> Self {
        let normalized = normalize_categories(categories);
        let mut category_counts = HashMap::from([(ALL_CATEGORY.to_owned(), mods.len())]);
        let mut groups = Vec::new();
        let mut group_ids = HashMap::new();
        let mut seen = HashSet::new();
        let mut shared_group_names = HashSet::new();
        let mut items = Vec::with_capacity(mods.len());
        for item in mods {
            let category = category_for_mod(item, &normalized);
            *category_counts.entry(category.to_owned()).or_default() += 1;
            let secondary = match secondary_name_for_mod(item, &normalized) {
                "" => OTHER_CATEGORY,
                name => name,
            };
            let group = *group_ids.entry((category, secondary)).or_insert_with(|| {
                if !seen.insert(secondary) {
                    shared_group_names.insert(secondary.to_owned());
                }
                groups.push(secondary.to_owned());
                groups.len() - 1
            });
            items.push(IndexedMod {
                category: category.to_owned(),
                group,
                search: item.name.to_lowercase(),
                meta_line: format!(
                    "{}  ·  {}",
                    format_bytes(item.size_bytes),
                    format_imported_at(&item.imported_at)
                ),
                bundle_badge: item
                    .sub_mods
                    .as_ref()
                    .filter(|s| !s.is_empty())
                    .map(|subs| format!("整合包  ·  {} 个子模组", subs.len())),
            });
        }
        Self {
            categories_raw: categories.to_vec(),
            normalized,
            category_counts,
            groups,
            shared_group_names,
            items,
        }
    }
}
