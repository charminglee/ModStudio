use super::*;
use gpui::TestAppContext;

#[gpui::test]
fn scan_reconciles_batch_items_and_discards_stale_popups(cx: &mut TestAppContext) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    cx.update(|cx| {
        gpui::init(cx);
        Session::start(runtime.handle().clone(), cx);
    });
    let config = AppConfigData::default();
    let (page, cx) = cx.add_window_view(|w, c| LibraryPage::new(&config, w, c));
    cx.update(|_, cx| {
        page.update(cx, |page, cx| {
            let now = cx.background_executor().now();
            let scan = |names: &[&str]| {
                let scan = LibraryScan {
                    items: names
                        .iter()
                        .map(|name| ModInfo {
                            name: (*name).into(),
                            source_path: String::new(),
                            files: vec![],
                            size_bytes: 0,
                            source_url: None,
                            archive_md5: None,
                            gamebanana: None,
                            imported_at: String::new(),
                            installed: false,
                            installation: None,
                            invalid: false,
                            random_excluded: false,
                            sub_mods: None,
                        })
                        .collect(),
                    warnings: Vec::new(),
                    random_groups: BTreeSet::new(),
                    random_next_launch: BTreeMap::new(),
                };
                let index = LibraryIndex::new(&scan.items, &config.categories);
                Ok((scan, index))
            };
            page.apply_scan(&config, scan(&["保留", "过期"]), cx);
            page.selected_batch.extend(["保留".into(), "过期".into()]);
            page.sync_batch_presence(now);
            page.open_context_menu("过期".into(), 0., 0., now);
            page.apply_scan(&config, scan(&["保留"]), cx);
            assert!(!page.is_context_menu_open());
            assert_eq!(page.batch_bar_presence.value().unwrap().as_ref(), ["保留"]);
            page.toggle_batch_invalid_menu(now);
            page.open_detail("保留".into(), now, cx);
            page.toggle_detail_more(now);
            page.apply_scan(&config, Err(anyhow::anyhow!("模拟目录不可读")), cx);
            assert!(page.backups_unavailable);
            assert!(page.selected_batch.is_empty());
            assert!(page.batch_bar_presence.value().is_none());
            assert!(!page.is_batch_invalid_menu_open());
            assert!(!page.is_detail_open());
            assert!(!page.is_detail_more_open());
        })
    });
}

#[gpui::test]
fn index_matches_category_search_status_and_grouping_rules(cx: &mut TestAppContext) {
    use modstudio_mods::logic::{count_by_category, filter_by_category, group_by_secondary_name};
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    cx.update(|cx| {
        gpui::init(cx);
        Session::start(runtime.handle().clone(), cx);
    });
    let mut config = AppConfigData {
        categories: vec!["角色".into(), "场景".into()],
        ..AppConfigData::default()
    };
    let (page, cx) = cx.add_window_view(|w, c| LibraryPage::new(&config, w, c));
    cx.update(|_, cx| {
        page.update(cx, |page, cx| {
            let now = cx.background_executor().now();
            page.mods = [
                "角色-甲-Z",
                "角色-乙-A",
                "场景-甲-a",
                "角色-甲-A",
                "未分类",
                "角色--A",
                "角色-其他",
                "场景-星空",
            ]
            .into_iter()
            .enumerate()
            .map(|(i, name)| ModInfo {
                name: name.into(),
                source_path: String::new(),
                files: vec![],
                size_bytes: 512,
                source_url: None,
                archive_md5: None,
                gamebanana: None,
                imported_at: "2026-12-16T12:20:00".into(),
                installed: i % 2 == 0,
                installation: None,
                invalid: i % 3 == 0,
                random_excluded: false,
                sub_mods: None,
            })
            .collect();
            let updated = page.mods[0].name.clone();
            page.versions.insert(updated.clone(), crate::app::updates::VersionState::Ready("1 → 2".into()));
            for categories in [
                config.categories.clone(),
                vec![" 场景 ".into(), "场景".into()],
            ] {
                config.categories = categories;
                let normalized = normalize_categories(&config.categories);
                for category in [ALL_CATEGORY, "角色", "场景", OTHER_CATEGORY] {
                    page.selected_category = category.into();
                    for query in ["", "a", "无匹配"] {
                        let searched: Vec<_> =
                            filter_by_category(&page.mods, category, &normalized)
                                .into_iter()
                                .filter(|m| m.name.to_lowercase().contains(query))
                                .cloned()
                                .collect();
                        for status in [
                            StatusFilter::All,
                            StatusFilter::Installed,
                            StatusFilter::NotInstalled,
                            StatusFilter::Invalid,
                            StatusFilter::Updates,
                        ] {
                            page.status_filter = status;
                            page.ensure_derived_cache(
                                &config,
                                ThemeManager::current(cx),
                                query,
                                now,
                            );
                            assert_eq!(
                                page.index.category_counts,
                                count_by_category(&page.mods, &normalized)
                            );
                            let cache = &page.cache;
                            assert_eq!(cache.count_all, searched.len());
                            assert_eq!(cache.count_updates, searched.iter().filter(|m| m.name == updated).count());
                            assert_eq!(
                                cache.count_installed,
                                searched.iter().filter(|m| m.installed).count()
                            );
                            assert_eq!(
                                cache.count_invalid,
                                searched.iter().filter(|m| m.invalid).count()
                            );
                            assert_eq!(
                                cache.count_not_installed,
                                searched
                                    .iter()
                                    .filter(|m| !m.installed && !m.invalid)
                                    .count()
                            );
                            let matches: Vec<_> = searched
                                .iter()
                                .filter(|item| match status {
                                    StatusFilter::All => true,
                                    StatusFilter::Updates => item.name == updated,
                                    StatusFilter::Installed => item.installed,
                                    StatusFilter::Invalid => item.invalid,
                                    StatusFilter::NotInstalled => !item.invalid && !item.installed,
                                })
                                .collect();
                            let groups = group_by_secondary_name(&matches, &normalized);
                            assert_eq!(cache.rows.len(), matches.len());
                            let mut rows = cache.rows.iter();
                            for (g, group) in groups.iter().enumerate() {
                                for (i, item) in group.mods.iter().enumerate() {
                                    let row = rows.next().unwrap();
                                    assert_eq!(row.name, item.name);
                                    assert_eq!(page.mods[row.source].name, item.name);
                                    assert_eq!(
                                        page.index.groups[page.index.items[row.source].group],
                                        group.secondary
                                    );
                                    assert_eq!((row.group, row.position), (g, i));
                                    assert_eq!(row.heading, category != OTHER_CATEGORY && i == 0);
                                    assert_eq!(row.last, i + 1 == group.mods.len());
                                }
                            }
                        }
                    }
                }
            }
        });
    });
}

#[test]
fn mod_install_path_targets_mod_directory() {
    assert_eq!(
        mod_install_path(r"D:\SpLocalContent\Content\Paks\WindowsClient", "可交互地图"),
        PathBuf::from(r"D:\SpLocalContent\Content\Paks\WindowsClient\可交互地图"),
    );
    assert_eq!(
        mod_install_path(r"D:\SpLocalContent\Content\Paks\WindowsClient\", "可交互地图"),
        PathBuf::from(r"D:\SpLocalContent\Content\Paks\WindowsClient\可交互地图"),
    );
    assert!(mod_install_path("", "可交互地图").as_os_str().is_empty());
    assert!(
        mod_install_path(r"D:\SpLocalContent\Content\Paks\WindowsClient", "")
            .as_os_str()
            .is_empty()
    );
}

#[gpui::test]
fn obsolete_description_reads_and_gif_cleanup_follow_drawer_lifecycle(cx: &mut TestAppContext) {
    use std::sync::Arc;

    use gpui::RenderImage;
    use image::{Frame, RgbaImage};
    use smallvec::smallvec;

    use super::description::DescriptionReadKey;
    use crate::features::community::{CachedCommunityImage, DetailRequest};

    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    cx.update(|cx| {
        gpui::init(cx);
        Session::start(runtime.handle().clone(), cx);
    });
    let config = AppConfigData::default();
    let (page, cx) = cx.add_window_view(|w, c| LibraryPage::new(&config, w, c));
    let gif_weak = cx.update(|_, cx| {
        page.update(cx, |page, cx| {
            let now = cx.background_executor().now();
            page.show(cx);
            page.mods = vec![
                ModInfo {
                    name:            "关联甲".into(),
                    source_path:     String::new(),
                    files:           vec![],
                    size_bytes:      0,
                    source_url:      Some("https://gamebanana.com/mods/101".into()),
                    archive_md5:     None,
                    gamebanana:      None,
                    imported_at:     String::new(),
                    installed:       false,
                    installation:    None,
                    invalid:         false,
                    random_excluded: false,
                    sub_mods:        None,
                },
                ModInfo {
                    name:            "关联乙".into(),
                    source_path:     String::new(),
                    files:           vec![],
                    size_bytes:      0,
                    source_url:      Some("https://gamebanana.com/mods/202".into()),
                    archive_md5:     None,
                    gamebanana:      None,
                    imported_at:     String::new(),
                    installed:       false,
                    installation:    None,
                    invalid:         false,
                    random_excluded: false,
                    sub_mods:        None,
                },
            ];
            page.open_detail("关联甲".into(), now, cx);
            page.request_description_read(
                DescriptionReadKey::Profile,
                async { Ok(101_u64) },
                cx,
                |_, _, _| panic!("已切换模组的旧介绍请求不应回写"),
            );
            page.request_description_read(
                DescriptionReadKey::Translation("description"),
                async { Ok(()) },
                cx,
                |_, _, _| panic!("已清除的翻译请求不应回写"),
            );
            page.detail_description
                .translations
                .entry("description")
                .or_default()
                .loading = true;
            page.clear_description_translation_cache();
            assert!(!page.detail_description.translations["description"].loading);

            page.request_description_read(
                DescriptionReadKey::Image("https://images.gamebanana.com/img/a.png".into()),
                async { Ok(()) },
                cx,
                |_, _, _| panic!("已清除的图片请求不应回写"),
            );
            page.clear_description_image_cache(cx);

            // 切换到关联乙后取消关联甲的介绍请求，仅保留关联乙的读取。
            page.open_detail("关联乙".into(), now, cx);
            page.request_description_read(
                DescriptionReadKey::Profile,
                async { Ok(202_u64) },
                cx,
                |page, id, _| {
                    page.detail_description.request = DetailRequest::Ready(Rc::new(GameBananaMod {
                        id:          id.unwrap(),
                        description: "<p>Loaded</p>".into(),
                        ..Default::default()
                    }));
                },
            );
            let gif = CachedCommunityImage {
                image:  Arc::new(RenderImage::new(smallvec![Frame::new(RgbaImage::new(1, 1))])),
                width:  1,
                height: 1,
                is_gif: true,
            };
            let weak = Arc::downgrade(&gif.image);
            page.detail_description
                .images
                .insert("https://images.gamebanana.com/img/anim.gif".into(), Some(gif));
            weak
        })
    });
    runtime.block_on(tokio::task::yield_now());
    cx.run_until_parked();
    cx.update(|_, cx| {
        page.update(cx, |page, cx| {
            assert!(page.detail_description.pending.is_empty());
            assert!(matches!(
                &page.detail_description.request,
                DetailRequest::Ready(detail) if detail.id == 202
            ));
            let now = cx.background_executor().now();
            page.detail_description.request = DetailRequest::Error("网络超时".into());
            page.retry_detail_description(cx);
            assert!(matches!(page.detail_description.request, DetailRequest::Loading));
            page.detail_description.request = DetailRequest::Error("网络超时".into());
            page.close_detail(now, cx);
            assert!(!page.detail_description.images.contains_key("https://images.gamebanana.com/img/anim.gif"));
            // 退场未结束时重新打开同一个失败的模组会重置为加载态重试，而切到其他已缓存模组会直接命中缓存。
            page.accept_gamebanana_profile(Rc::new(GameBananaMod {
                id:          101,
                description: "<p>Cached</p>".into(),
                ..Default::default()
            }));
            page.open_detail("关联甲".into(), now, cx);
            assert!(matches!(
                &page.detail_description.request,
                DetailRequest::Ready(detail) if detail.id == 101
            ));
            page.close_detail(now, cx);
        });
    });
    cx.run_until_parked();
    assert!(gif_weak.upgrade().is_none());
}
