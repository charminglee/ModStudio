use super::*;

fn dummy_mod(name: &str) -> ModInfo {
    ModInfo {
        name: name.to_string(),
        source_path: String::new(),
        size_bytes: 0,
        files: Vec::new(),
        source_url: None,
        archive_md5: None,
        gamebanana: None,
        imported_at: String::new(),
        installed: false,
        installation: None,
        invalid: false,
        random_excluded: false,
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
        dummy_mod("薄荷-泳装"),
    ];
    assert_eq!(category_for_mod(&mods[0], &cats), "黑羽");
    assert_eq!(category_for_mod(&mods[2], &cats), OTHER_CATEGORY);

    let refs: Vec<&ModInfo> = mods.iter().collect();
    let groups = group_by_secondary_name(&refs, &cats);
    assert_eq!(groups.len(), 3);
    assert_eq!(groups[0].secondary, "泳装");
    assert_eq!(groups[0].mods.len(), 2);
    assert_eq!(groups[1].secondary, OTHER_CATEGORY);
    assert_eq!(groups[2].secondary, "泳装");
    assert_eq!(groups[2].mods, [&mods[3]]);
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
