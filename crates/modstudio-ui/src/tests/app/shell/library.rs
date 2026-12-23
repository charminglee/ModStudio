use super::*;

#[gpui::test]

fn package_changes_mark_the_title_and_only_the_edited_child_until_restored(cx: &mut gpui::TestAppContext) {

    use std::fs;
    use std::path::PathBuf;

    use modstudio_mods::repository::{RepoPaths, import_folder};

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../.tmp")
        .join(format!("package-dots-{}", uuid::Uuid::new_v4()));

    let source = root.join("整合包");

    let paths = RepoPaths {
        backups_dir: root.join("备份"),
        mods_dir:    root.join("安装"),
    };

    for child in ["甲", "乙"] {

        let dir = source.join(child);

        fs::create_dir_all(&dir).unwrap();

        for ext in ["pak", "ucas", "utoc"] {

            fs::write(dir.join(format!("M.{ext}")), "abc").unwrap();
        }
    }

    assert!(import_folder(&paths, &source, None).success);

    let file = paths.backups_dir.join("整合包/乙/M.pak");

    fs::write(&file, "xyz").unwrap();

    fs::create_dir_all(paths.backups_dir.join("旧模组")).unwrap();

    let (window, cx) = TestWindow::open(cx);

    cx.simulate_resize(size(px(980.), px(720.)));

    cx.update(|_, c| c.background_executor().allow_parking());

    window.edit(cx, |app, _, c| {

        let config = &mut c.global_mut::<Session>().config;

        config.backups_directory = paths.backups_dir.display().to_string();

        config.mods_directory = paths.mods_dir.display().to_string();

        config.check_mod_updates = false;

        app.refresh_mod_library(None, c);
    });

    let wait_for_dot = |cx: &mut VisualTestContext, visible| {

        let deadline = std::time::Instant::now() + Duration::from_secs(10);

        loop {

            window.settle(cx);

            if cx.debug_bounds("mod-name-整合包").is_some()
                && cx.debug_bounds("mod-modified-整合包").is_some() == visible
            {

                break;
            }

            assert!(std::time::Instant::now() < deadline, "修改标记未刷新");

            std::thread::sleep(Duration::from_millis(2));
        }
    };

    wait_for_dot(cx, true);

    let dot = cx.debug_bounds("mod-modified-整合包").unwrap();

    let label = cx.debug_bounds("mod-name-整合包").unwrap();

    assert!(dot.size.width > px(0.) && dot.size.width == dot.size.height);

    assert!(dot.right() < label.left() && (dot.center().y - label.center().y).abs() <= px(1.));

    assert!(cx.debug_bounds("mod-name-旧模组").is_some());

    assert!(cx.debug_bounds("mod-modified-旧模组").is_none());

    cx.simulate_click(label.center(), Modifiers::default());

    window.settle(cx);

    assert!(cx.debug_bounds("drawer-modified").is_some());

    assert!(cx.debug_bounds("drawer-modified-甲").is_none());

    assert!(cx.debug_bounds("drawer-modified-乙").is_some());

    cx.simulate_keystrokes("escape");

    window.settle(cx);

    fs::write(&file, "abc").unwrap();

    let refresh = cx.debug_bounds("mod-rescan").unwrap();

    cx.simulate_click(refresh.center(), Modifiers::default());

    wait_for_dot(cx, false);

    fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn group_random_and_mod_exclusions_save_without_opening_or_selecting_the_card(cx: &mut gpui::TestAppContext) {
    use std::fs;
    use std::os::windows::fs::OpenOptionsExt;

    use modstudio_mods::logic::MANIFEST_FILE_NAME;
    use modstudio_mods::scanner::scan_for_display;

    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../.tmp")
        .join(format!("random-button-{}", uuid::Uuid::new_v4()));
    let backup = root.join("备份");
    let mods = root.join("Paks/~mods");
    for name in ["角色-A", "角色-A-白", "角色-A-失效", "场景-A", "角色-UI", "未分类"] {
        fs::create_dir_all(backup.join(name)).unwrap();
    }
    let (window, cx) = TestWindow::open(cx);
    cx.simulate_resize(size(px(940.), px(1050.)));
    cx.update(|_, cx| cx.background_executor().allow_parking());
    window.edit(cx, |app, _, c| {
        let config = &mut c.global_mut::<Session>().config;
        config.backups_directory = backup.display().to_string();
        config.mods_directory = mods.display().to_string();
        config.categories = vec!["角色".into(), "场景".into()];
        config.exclusive_install_exempt_groups = vec!["UI".into()];
        app.pages.library.update(c, |page, _| {
            page.selected_category = modstudio_mods::logic::ALL_CATEGORY.into();
            page.backups_unavailable = false;
            page.mods = scan_for_display(&backup, &mods).unwrap().items;
            let installed = page.mods.iter_mut().find(|m| m.name == "角色-A-白").unwrap();
            installed.installed = true;
            installed.installation = Some(modstudio_mods::Installation::NeedsRepair);
            page.mods.iter_mut().find(|m| m.name == "角色-A-失效").unwrap().invalid = true;
            page.mark_filter_changed();
        });
    });
    window.settle(cx);
    let group = "group-random-角色-A";
    let exclude = "mod-random-exclude-角色-A";
    let pin = "mod-random-pin-角色-A";
    let pin_white = "mod-random-pin-角色-A-白";
    let click = |id: &'static str, cx: &mut VisualTestContext| {
        let bounds = cx.debug_bounds(id).unwrap_or_else(|| panic!("未找到控件：{id}"));
        cx.simulate_click(bounds.center(), Modifiers::default());
        wait_for_mod_job(cx);
        window.settle(cx);
    };
    let scan = || scan_for_display(&backup, &mods).unwrap();
    let search = |value: &'static str, cx: &mut VisualTestContext| {
        window.edit(cx, |app, w, c| {
            let input = app.pages.library.read(c).search_input.clone();
            input.update(c, |input, c| input.set_value(value, w, c));
        });
        window.settle(cx);
    };
    let button = cx.debug_bounds(group).unwrap();
    let row = cx.debug_bounds("mod-row-角色-A").unwrap();
    assert_eq!(button.size.height, px(30.));
    assert!(button.size.width > button.size.height);
    assert!(button.bottom() < row.top() && button.center().x < row.center().x);
    assert!(cx.debug_bounds("group-random-场景-A").is_some());
    assert!(cx.debug_bounds("mod-row-角色-UI").is_some());
    assert!(cx.debug_bounds("mod-row-未分类").is_some());
    assert!(cx.debug_bounds("group-random-角色-UI").is_none());
    assert!(cx.debug_bounds("group-random-其他-其他").is_none());
    assert!(cx.debug_bounds(exclude).is_none());
    assert!(cx.debug_bounds(pin).is_none());
    let install = cx.debug_bounds("mod-act-角色-A").unwrap();
    search("白", cx);
    assert!(cx.debug_bounds("mod-row-角色-A").is_none());
    click(group, cx);
    search("", cx);
    assert_eq!(cx.debug_bounds(group), Some(button));
    assert!(scan().random_groups.contains("角色-A"));
    assert!(cx.debug_bounds("mod-random-exclude-角色-A-白").is_some());
    assert!(cx.debug_bounds(pin_white).is_some());
    assert!(cx.debug_bounds("mod-random-exclude-角色-A-失效").is_none());
    assert!(cx.debug_bounds("mod-random-pin-角色-A-失效").is_none());
    assert!(cx.debug_bounds("mod-random-exclude-场景-A").is_none());
    assert!(cx.debug_bounds("mod-random-pin-场景-A").is_none());
    assert!(cx.debug_bounds("mod-act-场景-A").is_some());
    assert!(cx.debug_bounds("mod-act-角色-A").is_none());
    assert!(cx.debug_bounds("mod-act-角色-A-白").is_none());
    assert!(cx.debug_bounds("mod-act-角色-A-失效").is_none());
    let block = cx.debug_bounds(exclude).unwrap();
    let pin_bounds = cx.debug_bounds(pin).unwrap();
    assert_eq!(block.top(), install.top());
    assert_eq!(pin_bounds.top(), install.top());
    assert_eq!(pin_bounds.right(), install.right());
    assert!(block.right() < pin_bounds.left());
    for excluded in [true, false, true] {
        click(exclude, cx);
        assert!(cx.debug_bounds("mod-act-角色-A").is_none());
        let saved = scan();
        assert_eq!(saved.items.iter().any(|item| item.random_excluded), excluded);
        cx.update(|_, c| {
            let page = window.app.read(c).pages.library.read(c);
            assert_eq!(page.mods.iter().find(|m| m.name == "角色-A").unwrap().random_excluded, excluded);
            assert!(!page.is_detail_open());
            assert!(page.selected_batch.is_empty());
        });
    }
    // 规则 A：已排除随机的模组仍可直接设为下次启用，且不改动排除状态；固定期间禁用排除按钮。
    click(pin, cx);
    assert_eq!(scan().random_next_launch.get("角色-A").map(String::as_str), Some("角色-A"));
    cx.update(|_, c| {
        let app = window.app.read(c);
        let page = app.pages.library.read(c);
        assert!(page.mods.iter().find(|m| m.name == "角色-A").unwrap().random_excluded);
        assert!(!page.is_detail_open());
        assert!(page.selected_batch.is_empty());
        assert!(app.toast.is_none());
    });
    // 开启固定后，行尾禁用随机按钮被禁用且不触发状态变更。
    let exclude_center = cx.debug_bounds(exclude).unwrap().center();
    cx.simulate_click(exclude_center, Modifiers::default());
    window.settle(cx);
    assert!(scan().items.iter().find(|m| m.name == "角色-A").unwrap().random_excluded);
    // 右键菜单中的禁用随机项同样在固定期间被禁用。
    let row_center = cx.debug_bounds("mod-row-角色-A").unwrap().center();
    cx.simulate_mouse_down(row_center, MouseButton::Right, Modifiers::default());
    cx.simulate_mouse_up(row_center, MouseButton::Right, Modifiers::default());
    window.settle(cx);
    let ctx_exclude_center = cx.debug_bounds("ctx-random-exclude").unwrap().center();
    cx.simulate_click(ctx_exclude_center, Modifiers::default());
    window.settle(cx);
    assert!(scan().items.iter().find(|m| m.name == "角色-A").unwrap().random_excluded);
    cx.simulate_keystrokes("escape");
    window.settle(cx);
    click(pin_white, cx);
    assert_eq!(scan().random_next_launch.get("角色-A").map(String::as_str), Some("角色-A-白"));
    click(pin_white, cx);
    assert!(scan().random_next_launch.is_empty());

    let check_install_actions =
        |id: &'static str, installed: bool, visible: bool, random_actions: bool, cx: &mut VisualTestContext| {
            let center = cx.debug_bounds(id).unwrap().center();

            cx.simulate_mouse_down(center, MouseButton::Right, Modifiers::default());

            cx.simulate_mouse_up(center, MouseButton::Right, Modifiers::default());

            window.settle(cx);

            assert_eq!(cx.debug_bounds("ctx-install").is_some(), visible, "{id}");

            assert_eq!(cx.debug_bounds("ctx-reinstall").is_some(), installed && visible, "{id}");

            assert_eq!(cx.debug_bounds("ctx-random-pin").is_some(), random_actions, "{id}");

            assert_eq!(cx.debug_bounds("ctx-random-exclude").is_some(), random_actions, "{id}");

            assert_eq!(cx.debug_bounds("ctx-open-ins").is_some(), installed, "{id}");

            if !visible && !random_actions {
                let link = cx.debug_bounds("ctx-link").unwrap();
                let gap = cx.debug_bounds("ctx-open-src").unwrap().top() - cx.debug_bounds("ctx-export").unwrap().bottom();
                assert_eq!(link.top() - cx.debug_bounds("ctx-rename").unwrap().bottom(), gap);
                assert_eq!(cx.debug_bounds("ctx-repack").unwrap().top() - link.bottom(), gap);
            }

            click("ctx-detail", cx);

            assert_eq!(cx.debug_bounds("d-act-primary").is_some(), visible, "{id}");

            assert_eq!(cx.debug_bounds("d-act-reins").is_some(), visible, "{id}");

            let repack = cx.debug_bounds("d-act-repack").unwrap();

            let more = cx.debug_bounds("d-act-more").unwrap();

            assert_eq!(repack.right() == more.right(), !visible, "{id}");

            cx.simulate_click(more.center(), Modifiers::default());
            window.settle(cx);
            assert_eq!(cx.debug_bounds("d-more-random-pin").is_some(), random_actions, "{id}");
            assert_eq!(cx.debug_bounds("d-more-random-exclude").is_some(), random_actions, "{id}");
            cx.simulate_keystrokes("escape");
            window.settle(cx);

            cx.simulate_keystrokes("escape");

            window.settle(cx);
        };

    check_install_actions("mod-row-角色-A", false, false, true, cx);

    check_install_actions("mod-row-角色-A-白", true, false, true, cx);

    check_install_actions("mod-row-角色-A-失效", false, false, false, cx);

    check_install_actions("mod-row-场景-A", false, true, false, cx);

    // 验证通过详情抽屉「更多操作」切换下次启用，固定期间禁用排除项，取消后恢复可用。
    let row_center = cx.debug_bounds("mod-row-角色-A").unwrap().center();
    cx.simulate_click(row_center, Modifiers::default());
    window.settle(cx);
    let more_center = cx.debug_bounds("d-act-more").unwrap().center();
    cx.simulate_click(more_center, Modifiers::default());
    window.settle(cx);
    click("d-more-random-pin", cx);
    assert_eq!(scan().random_next_launch.get("角色-A").map(String::as_str), Some("角色-A"));
    let more_center = cx.debug_bounds("d-act-more").unwrap().center();
    cx.simulate_click(more_center, Modifiers::default());
    window.settle(cx);
    let more_exclude_center = cx.debug_bounds("d-more-random-exclude").unwrap().center();
    cx.simulate_click(more_exclude_center, Modifiers::default());
    window.settle(cx);
    assert!(scan().items.iter().find(|m| m.name == "角色-A").unwrap().random_excluded);
    // 取消下次启用后恢复可用，连续切换排除验证详情快照已同步。
    click("d-more-random-pin", cx);
    assert!(scan().random_next_launch.is_empty());
    let more_center = cx.debug_bounds("d-act-more").unwrap().center();
    cx.simulate_click(more_center, Modifiers::default());
    window.settle(cx);
    click("d-more-random-exclude", cx);
    assert!(!scan().items.iter().find(|m| m.name == "角色-A").unwrap().random_excluded);
    let more_center = cx.debug_bounds("d-act-more").unwrap().center();
    cx.simulate_click(more_center, Modifiers::default());
    window.settle(cx);
    click("d-more-random-exclude", cx);
    assert!(scan().items.iter().find(|m| m.name == "角色-A").unwrap().random_excluded);
    let more_center = cx.debug_bounds("d-act-more").unwrap().center();
    cx.simulate_click(more_center, Modifiers::default());
    window.settle(cx);
    click("d-more-random-pin", cx);
    assert_eq!(scan().random_next_launch.get("角色-A").map(String::as_str), Some("角色-A"));
    cx.simulate_keystrokes("escape");
    window.settle(cx);

    let lock = fs::File::options()
        .read(true)
        .share_mode(1)
        .open(backup.join(MANIFEST_FILE_NAME))
        .unwrap();
    click(group, cx);
    assert!(scan().random_groups.contains("角色-A"));
    assert!(cx.debug_bounds(exclude).is_some());
    assert!(cx.debug_bounds(pin).is_some());
    drop(lock);
    click("toast-retry", cx);
    assert!(scan().random_groups.is_empty());
    assert!(scan().random_next_launch.is_empty());
    assert!(cx.debug_bounds(exclude).is_none());
    assert!(cx.debug_bounds(pin).is_none());
    assert_eq!(cx.debug_bounds("mod-act-角色-A"), Some(install));

    check_install_actions("mod-row-角色-A-白", true, true, false, cx);
    assert!(!mods.exists());
    fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn disabling_auto_minimize_keeps_the_window_active_and_shows_launch_warnings(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    window.edit(cx, |app, w, c| {
        c.global_mut::<Session>().config.minimize_after_game_launch = false;
        app.on_game_launched("已启动游戏启动器。".into(), None, w, c);
        assert!(!app.bg_suspended);
        let toast = app.toast.take().unwrap();
        assert!(toast.success && !toast.message.contains("最小化"));
        app.on_game_launched("已启动游戏启动器。".into(), Some("随机切换失败".into()), w, c);
        assert!(!app.bg_suspended && app.launch_warning.is_none());
        let toast = app.toast.take().unwrap();
        assert!(!toast.success && toast.message == "随机切换失败");
    });
}

#[gpui::test]
fn launch_warning_is_shown_once_when_the_window_is_restored(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    window.edit(cx, |app, _, _| app.launch_warning = Some("随机切换失败".into()));
    for expected in [true, false] {
        cx.simulate_visibility_change(gpui::WindowVisibility::Hidden);
        cx.simulate_visibility_change(gpui::WindowVisibility::Visible);
        window.edit(cx, |app, _, _| {
            assert!(app.launch_warning.is_none());
            assert_eq!(
                app.toast
                    .take()
                    .is_some_and(|t| !t.success && t.message == "随机切换失败"),
                expected
            );
        });
    }
}

#[gpui::test]
fn launch_attempts_the_launcher_after_a_partial_random_failure(cx: &mut gpui::TestAppContext) {
    use std::fs;
    use std::os::windows::fs::OpenOptionsExt;

    use modstudio_mods::repository::{RandomSetting, RepoPaths, set_random_on_launch};

    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../.tmp")
        .join(format!("random-launch-{}", uuid::Uuid::new_v4()));
    let paths = RepoPaths {
        backups_dir: root.join("备份"),
        mods_dir:    root.join("Paks/~mods"),
    };
    fs::create_dir_all(&paths.mods_dir).unwrap();
    for name in ["角色-A", "角色-B"] {
        let dir = paths.backups_dir.join(name);
        fs::create_dir_all(&dir).unwrap();
        for ext in ["pak", "ucas", "utoc"] {
            fs::write(dir.join(format!("Mod_P.{ext}")), name).unwrap();
        }
        assert!(set_random_on_launch(&paths, &RandomSetting::Group(name.into()), true).success);
    }
    fs::remove_file(paths.backups_dir.join("角色-A/Mod_P.utoc")).unwrap();
    let launcher = root.join("test-launcher.exe");
    let (window, cx) = TestWindow::open(cx);
    cx.update(|_, cx| cx.background_executor().allow_parking());
    window.edit(cx, |app, w, c| {
        let config = &mut c.global_mut::<Session>().config;
        config.backups_directory = paths.backups_dir.display().to_string();
        config.mods_directory = paths.mods_dir.display().to_string();
        config.categories = vec!["角色".into()];
        config.game_launcher = launcher.display().to_string();
        let game = std::sync::Arc::make_mut(&mut config.game);
        game.processes = vec!["ModStudioTestGame.exe".into()];
        game.process_fragments.clear();
        app.handle_game_button(false, w, c);
        assert!(app.toast.as_ref().unwrap().message.contains("找不到游戏启动器"));
        assert!(c.global::<Session>().busy_activity.is_none());
    });
    assert!(!paths.mods_dir.join("角色-B").exists());

    // 允许检查路径，拒绝执行，用启动报错证明切换失败后仍尝试启动。
    let lock = fs::File::options()
        .write(true)
        .create_new(true)
        .share_mode(0)
        .open(&launcher)
        .unwrap();
    window.settle(cx);
    let launch = cx.debug_bounds("hdr-launch-game").unwrap();
    let installed = paths.mods_dir.join("角色-B");
    fs::create_dir(&installed).unwrap();
    window.edit(cx, |_, _, c| c.global_mut::<Session>().config.random_on_launch_enabled = false);
    cx.simulate_click(launch.center(), Modifiers::default());
    wait_for_mod_job(cx);
    assert!(installed.join("Mod_P.pak").is_file());
    assert!(!paths.mods_dir.join("角色-A").exists());
    window.edit(cx, |app, _, c| {
        let toast = app.toast.take().unwrap();
        assert!(toast.message.contains("启动游戏失败"), "{}", toast.message);
        assert!(!toast.message.contains("随机切换"));
        c.global_mut::<Session>().config.random_on_launch_enabled = true;
    });
    fs::remove_dir_all(&installed).unwrap();
    cx.simulate_click(launch.center(), Modifiers::default());
    wait_for_mod_job(cx);
    assert!(!paths.mods_dir.join("角色-A").exists());
    assert!(paths.mods_dir.join("角色-B/Mod_P.pak").is_file());
    cx.update(|_, c| {
        let app = window.app.read(c);
        let toast = app.toast.as_ref().unwrap();
        assert!(!toast.success);
        assert!(!app.bg_suspended && app.launch_warning.is_none());
        assert!(toast.message.contains("随机切换失败"), "{}", toast.message);
        assert!(toast.message.contains("角色-A"));
        assert!(toast.message.contains("启动游戏失败"), "{}", toast.message);
        assert!(!app.modal.is_open());
    });
    drop(lock);
    fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn running_game_retry_cancels_after_library_change(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    populate_library(&window, cx);
    window.edit(cx, |app, _, cx| {
        let config = &mut cx.global_mut::<Session>().config;
        config.backups_directory = "D:/Test/Backups".into();
        let game = std::sync::Arc::make_mut(&mut config.game);
        game.processes = vec![
            std::env::current_exe()
                .unwrap()
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned(),
        ];
        game.process_fragments.clear();
        app.pages.library.update(cx, |page, _| page.mods[0].installed = true);
        app.start_uninstall_mod("角色-组000-A".into(), cx);
        assert!(app.toast.as_ref().unwrap().retry.is_some());
        cx.global_mut::<Session>().config.backups_directory = "D:/Test/Other".into();
    });
    window.settle(cx);
    let toast = cx.debug_bounds("toast-dismiss").unwrap();
    let retry = cx.debug_bounds("toast-stop-game-retry").unwrap();
    let inset = cx.update(|_, cx| {
        let d = modstudio_ui_kit::theme::ThemeManager::current(cx).dimensions;
        d.gap * 2.0 + d.border
    });
    assert_eq!(toast.right() - retry.right(), inset);
    assert!(retry.top() > toast.top() && retry.bottom() < toast.bottom());
    cx.simulate_click(retry.center(), Modifiers::default());
    window.settle(cx);
    window.edit(cx, |app, _, cx| {
        assert!(cx.global::<Session>().busy_activity.is_none());
        assert_eq!(
            app.toast.as_ref().unwrap().message,
            "游戏或模组已变更，请重新操作。"
        );
    });
    assert!(cx.debug_bounds("toast-stop-game-retry").is_none());
    let retry = cx.debug_bounds("toast-retry").unwrap();
    window.edit(cx, |_, _, cx| {
        cx.global_mut::<Session>().config.backups_directory = "D:/Test/Backups".into();
    });
    cx.simulate_click(retry.center(), Modifiers::default());
    window.settle(cx);
    assert!(cx.debug_bounds("toast-stop-game-retry").is_some());
    assert!(cx.debug_bounds("toast-retry").is_none());
}

#[gpui::test]
fn batch_check_does_not_trigger_row_or_open_details(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    populate_library(&window, cx);
    for expected in [true, false] {
        let check = cx.debug_bounds("mod-check-角色-组000-A").unwrap();
        assert_eq!(check.size, size(px(22.0), px(22.0)));
        let edge = point(check.left() + px(1.0), check.center().y);
        cx.simulate_click(edge, Modifiers::default());
        cx.update(|_, c| {
            let library = window.app.read(c).pages.library.read(c);
            assert_eq!(library.selected_batch.contains("角色-组000-A"), expected);
            assert_eq!(library.batch_mode, expected);
            assert!(library.selected_mod_name.is_none());
        });
    }
}

#[gpui::test]
fn batch_buttons_stay_in_bounds_and_cancel_without_opening_a_row(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    cx.simulate_resize(size(px(940.), px(660.)));
    populate_library(&window, cx);
    let click = |id: &'static str, cx: &mut VisualTestContext| {
        let bounds = cx
            .debug_bounds(id)
            .unwrap_or_else(|| panic!("缺少按钮：{id}"));
        assert!(
            bounds.left() >= px(205.) && bounds.right() <= px(940.),
            "{id} {bounds:?}"
        );
        cx.simulate_click(bounds.center(), Modifiers::default());
        cx.run_until_parked();
    };
    click("mod-check-角色-组000-A", cx);
    click("batch-select-all", cx);
    let inv = cx.debug_bounds("batch-inv-trigger").unwrap();
    let inv_icon = cx.debug_bounds("batch-inv-trigger-icon").unwrap();
    let del = cx.debug_bounds("batch-del").unwrap();
    let del_icon = cx.debug_bounds("batch-del-icon").unwrap();
    assert_eq!(inv_icon.left() - inv.left(), del_icon.left() - del.left());
    assert!(inv_icon.center().x < inv.center().x);
    click("batch-inv-trigger", cx);
    cx.update(|_, c| {
        let app = window.app.read(c);
        assert_eq!(app.pages.library.read(c).selected_batch.len(), 100);
        assert!(app.top_overlay == Some(Overlay::BatchMenu));
    });
    cx.simulate_keystrokes("escape");
    window.settle(cx);
    click("batch-cancel", cx);
    cx.update(|_, c| {
        let app = window.app.read(c);
        assert!(app.top_overlay.is_none());
        assert!(app.pages.library.read(c).selected_batch.is_empty());
        assert!(!app.pages.library.read(c).is_detail_open());
    });
}

#[gpui::test]
fn library_keeps_query_selection_and_scroll_when_revisited(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    populate_library(&window, cx);
    let library = cx.update(|_, c| window.app.read(c).pages.library.clone());
    window.edit(cx, |_, w, c| {
        library
            .read(c)
            .search_input
            .clone()
            .update(c, |input, c| input.set_value("组0", w, c));
    });
    let check = cx.debug_bounds("mod-check-角色-组000-A").unwrap();
    cx.simulate_click(check.center(), Modifiers::default());
    let row = cx.debug_bounds("mod-row-角色-组000-A").unwrap();
    cx.simulate_event(ScrollEvent {
        position: row.center(),
        delta: ScrollDelta::Lines(point(0., -30.)),
        ..Default::default()
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("mod-row-角色-组000-A").is_none());
    for page in [AppPage::Logs, AppPage::Mods, AppPage::Logs, AppPage::Mods] {
        window.edit(cx, |a, w, c| {
            a.dispatch(crate::app::navigation::AppIntent::Navigate(page), w, c)
        });
        cx.update(|_, c| {
            let app = window.app.read(c);
            assert_eq!(library, app.pages.library);
            let lib = library.read(c);
            assert_eq!(lib.search_input.read(c).value().as_str(), "组0");
            assert!(lib.selected_batch.contains("角色-组000-A"));
        });
        assert!(cx.debug_bounds("mod-row-角色-组000-A").is_none());
    }
}

#[gpui::test]
fn virtual_list_scrolls_and_filters(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    populate_library(&window, cx);
    cx.simulate_resize(size(px(1152.), px(800.)));
    cx.run_until_parked();
    let row = cx.debug_bounds("mod-row-角色-组000-A").unwrap();
    assert!(row.right() >= px(1152. - 22.), "{row:?}");
    assert!(cx.debug_bounds("mod-row-角色-组099-A").is_none());
    cx.simulate_event(ScrollEvent {
        position: row.center(),
        delta: ScrollDelta::Lines(point(0., -30.)),
        ..Default::default()
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("mod-row-角色-组000-A").is_none());
    window.edit(cx, |a, w, c| {
        a.pages
            .library
            .read(c)
            .search_input
            .clone()
            .update(c, |input, c| input.set_value("099", w, c))
    });
    assert!(cx.debug_bounds("mod-row-角色-组099-A").is_some());
}

#[gpui::test]
fn long_wheel_scroll_uses_estimated_heights_after_layout_and_resize(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    cx.simulate_resize(size(px(1152.), px(800.)));
    populate_library(&window, cx);
    window.settle(cx);
    for (start, expected) in [
        ("mod-row-角色-组000-A", "mod-row-角色-组013-A"),
        ("mod-row-角色-组013-A", "mod-row-角色-组025-A"),
    ] {
        let row = cx.debug_bounds(start).unwrap();
        cx.simulate_event(ScrollEvent {
            position: row.center(),
            delta: ScrollDelta::Pixels(point(px(0.), px(-1440.))),
            ..Default::default()
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds(expected).is_some());
        assert!(cx.debug_bounds("mod-row-角色-组099-A").is_none());
        cx.simulate_resize(size(px(1000.), px(800.)));
        window.settle(cx);
    }
}

#[gpui::test]
fn large_single_group_virtualizes_rows_and_preserves_rescan_anchor(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    cx.simulate_resize(size(px(1152.), px(800.)));
    populate_library(&window, cx);
    window.edit(cx, |app, _, c| {
        app.pages.library.update(c, |page, _| {
            let sample = page.mods[0].clone();
            page.mods = (0..5000)
                .map(|i| modstudio_mods::ModInfo {
                    name: format!("角色-同组-{i:04}"),
                    ..sample.clone()
                })
                .collect();
            page.mark_filter_changed();
        });
    });
    window.settle(cx);
    let first = cx.debug_bounds("mod-row-角色-同组-0000").unwrap();
    for id in ["mod-row-角色-同组-0100", "mod-row-角色-同组-4999"] {
        assert!(cx.debug_bounds(id).is_none());
    }
    cx.simulate_event(ScrollEvent {
        position: first.center(),
        delta: ScrollDelta::Pixels(point(px(0.), px(-620.))),
        ..Default::default()
    });
    cx.run_until_parked();
    let id = "mod-row-角色-同组-0011";
    let before = cx.debug_bounds(id).unwrap();
    assert!(cx.debug_bounds("mod-row-角色-同组-0000").is_none());
    window.edit(cx, |app, _, c| {
        app.pages.library.update(c, |page, _| {
            let mut inserted = page.mods[0].clone();
            inserted.name = "角色-同组-新增".into();
            page.mods.insert(0, inserted);
            page.mark_filter_changed();
        });
    });
    window.settle(cx);
    assert_eq!(cx.debug_bounds(id).unwrap().top(), before.top());
}

#[gpui::test]
fn context_menu_blocks_input_and_escape_closes_one_layer(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    populate_library(&window, cx);
    let row = cx.debug_bounds("mod-row-角色-组000-A").unwrap();
    cx.simulate_mouse_down(row.center(), MouseButton::Right, Modifiers::default());
    cx.simulate_mouse_up(row.center(), MouseButton::Right, Modifiers::default());
    cx.update(|_, c| {
        assert!(
            window
                .app
                .read(c)
                .pages
                .library
                .read(c)
                .is_context_menu_open()
        )
    });
    window.settle(cx);
    assert!(cx.debug_bounds("ctx-detail").is_some());
    assert!(cx.debug_bounds("ctx-source").is_none());
    window.take_hits(cx);
    let outside = point(px(32.), px(540.));
    cx.simulate_event(ScrollEvent {
        position: outside,
        delta: ScrollDelta::Lines(point(0., -1.)),
        ..Default::default()
    });
    cx.simulate_mouse_down(outside, MouseButton::Right, Modifiers::default());
    cx.simulate_mouse_up(outside, MouseButton::Right, Modifiers::default());
    cx.update(|_, c| {
        assert!(
            !window
                .app
                .read(c)
                .pages
                .library
                .read(c)
                .is_context_menu_open()
        )
    });
    assert_eq!(window.take_hits(cx), 0);
    window.edit(cx, |a, _, c| {
        a.pages.library.update(c, |page, c| {
            page.mods[0].source_url = Some("https://gamebanana.com/mods/123".into());
            page.open_context_menu(
                "角色-组000-A".into(),
                200.,
                160.,
                c.background_executor().now(),
            )
        })
    });
    window.settle(cx);
    let detail = cx.debug_bounds("ctx-detail").unwrap();
    let original = cx.debug_bounds("ctx-source").unwrap();
    assert!(detail.bottom() <= original.top());
    assert!(original.bottom() <= cx.debug_bounds("ctx-select").unwrap().top());
    cx.simulate_click(detail.center(), Modifiers::default());
    cx.update(|_, c| {
        assert_eq!(
            window
                .app
                .read(c)
                .pages
                .library
                .read(c)
                .selected_mod_name
                .as_deref(),
            Some("角色-组000-A")
        )
    });
    window.settle(cx);
    let rename = cx.debug_bounds("drawer-rename-mod").unwrap();
    let link = cx.debug_bounds("drawer-mod-source").unwrap();
    assert_eq!(link.size, rename.size);
    assert_eq!(link.top(), rename.top());
    assert!(link.left() >= rename.right());
    let more = cx.debug_bounds("d-act-more").unwrap();
    let source = cx.debug_bounds("d-act-open-ins").unwrap();
    let primary = cx.debug_bounds("d-act-primary").unwrap();
    assert_eq!(more.size, source.size);
    assert!(more.left() > source.right());
    assert_eq!(source.left(), primary.left());
    assert_eq!(more.right(), primary.right());
    cx.simulate_click(more.center(), Modifiers::default());
    window.settle(cx);
    assert!(cx.debug_bounds("d-more-source").is_none());
    assert!(cx.debug_bounds("d-more-replace").is_some());
    cx.update(|_, c| {
        assert!(
            window
                .app
                .read(c)
                .pages
                .library
                .read(c)
                .is_detail_more_open()
        )
    });
    cx.simulate_keystrokes("escape");
    cx.update(|_, c| {
        assert!(
            window.app.read(c).pages.library.read(c).is_detail_open()
                && !window
                    .app
                    .read(c)
                    .pages
                    .library
                    .read(c)
                    .is_detail_more_open()
        )
    });
}

#[gpui::test]
fn enter_renames_with_committed_text_only(cx: &mut gpui::TestAppContext) {
    use std::fs;

    use gpui::EntityInputHandler as _;
    use modstudio_mods::scanner::scan_mod_library;

    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../.tmp")
        .join(format!("rename-enter-{}", uuid::Uuid::new_v4()));
    let backup = root.join("备份");
    let mods = root.join("安装");
    fs::create_dir_all(backup.join("旧名称")).unwrap();
    let (window, cx) = TestWindow::open(cx);
    cx.update(|_, c| c.background_executor().allow_parking());
    window.edit(cx, |app, w, c| {
        let config = &mut c.global_mut::<Session>().config;
        config.backups_directory = backup.display().to_string();
        config.mods_directory = mods.display().to_string();
        app.pages.library.update(c, |page, _| {
            page.mods = scan_mod_library(&backup, &mods).unwrap();
            page.mark_filter_changed();
        });
        app.open_modal_with_text(
            ActiveModal::RenameMod {
                mod_name: "旧名称".into(),
            },
            " ",
            w,
            c,
        );
    });
    cx.simulate_keystrokes("enter");
    window.edit(cx, |app, w, c| {
        assert!(app.modal.is_open());
        app.modal.text_input.update(c, |input, c| {
            input.replace_and_mark_text_in_range(None, "xin", Some(3..3), w, c);
            assert!(input.is_composing());
        });
    });
    let enter = gpui::KeyDownEvent {
        keystroke: gpui::Keystroke::parse("enter").unwrap(),
        is_held: false,
        prefer_character_input: false,
    };
    cx.simulate_event(enter.clone());
    window.edit(cx, |app, w, c| {
        assert!(app.modal.is_open());
        app.modal.text_input.update(c, |input, c| {
            assert!(input.is_composing());
            input.replace_text_in_range(None, "新名称", w, c);
        });
    });
    cx.simulate_keystrokes("shift-enter ctrl-enter");
    cx.simulate_event(gpui::KeyDownEvent { is_held: true, ..enter });
    cx.update(|_, c| assert!(window.app.read(c).modal.is_open()));
    cx.simulate_keystrokes("enter");
    wait_for_mod_job(cx);
    cx.update(|_, c| assert!(!window.app.read(c).modal.is_open()));
    assert!(backup.join("新名称").is_dir());
    assert!(!backup.join("旧名称").exists());
    fs::remove_dir_all(root).unwrap();
}

#[gpui::test]
fn cancelling_after_install_choices_preserves_selection(cx: &mut gpui::TestAppContext) {
    let (window, cx) = TestWindow::open(cx);
    window.edit(cx, |a, _, c| {
        use modstudio_mods::operations::{BatchInstall, InstallConflict, InstallScope};
        let names: Vec<_> = (0..7).map(|i| format!("角色-组{}-{i}", i / 2)).collect();
        a.pages.library.update(c, |page, _| {
            page.selected_batch = names.iter().cloned().collect()
        });
        a.install_batch(
            BatchInstall {
                conflicts: names
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .enumerate()
                    .map(|(idx, items)| InstallConflict {
                        category: "角色".into(),
                        group: format!("组{idx}"),
                        selected: None,
                        candidates: items.iter().map(|name| (name.clone(), false)).collect(),
                    })
                    .collect(),
                scope: InstallScope::Selected(names),
            },
            c,
        );
    });
    for selector in ["install-choice-1", "install-choice-next"] {
        let bounds = cx.debug_bounds(selector).unwrap();
        cx.simulate_click(bounds.center(), Modifiers::default());
        cx.run_until_parked();
    }
    cx.simulate_keystrokes("enter");
    window.edit(cx, |a, _, _| {
        let Some(ActiveModal::InstallChoice { request, selection }) = a.modal.active_mut() else {
            panic!()
        };
        assert_eq!(request.pending().unwrap().0, 1);
        assert_eq!(request.conflicts[0].selected.as_deref(), Some("角色-组0-1"));
        assert!(selection.is_none());
    });
    let bounds = cx.debug_bounds("install-choice-0").unwrap();
    cx.simulate_click(bounds.center(), Modifiers::default());
    cx.simulate_keystrokes("enter");
    window.edit(cx, |a, _, _| {
        let Some(ActiveModal::InstallChoice { request, selection }) = a.modal.active_mut() else {
            panic!()
        };
        assert_eq!(request.pending().unwrap().0, 2);
        assert_eq!(request.conflicts[1].selected.as_deref(), Some("角色-组1-2"));
        assert!(selection.is_none());
    });
    cx.simulate_keystrokes("escape");
    window.edit(cx, |a, _, c| {
        assert!(!a.modal.is_open() && c.global::<Session>().busy_activity.is_none());
        assert_eq!(a.pages.library.read(c).selected_batch.len(), 7);
    });
}

#[gpui::test]
fn context_menu_copies_mod_name_and_path_in_separate_group_above_delete(
    cx: &mut gpui::TestAppContext,
) {
    let (window, cx) = TestWindow::open(cx);
    populate_library(&window, cx);
    let expected_path = r"D:\Backups\角色-组000-A";
    window.edit(cx, |a, _, c| {
        a.pages.library.update(c, |page, _| {
            page.mods[0].source_path = expected_path.into();
        })
    });
    let open_menu = |cx: &mut VisualTestContext| {
        window.edit(cx, |a, _, c| {
            a.pages.library.update(c, |page, c| {
                page.open_context_menu(
                    "角色-组000-A".into(),
                    200.,
                    160.,
                    c.background_executor().now(),
                )
            })
        });
        window.settle(cx);
    };

    open_menu(cx);
    let invalid = cx.debug_bounds("ctx-invalid").unwrap();
    let copy_name = cx.debug_bounds("ctx-copy-name").unwrap();
    let copy_path = cx.debug_bounds("ctx-copy-path").unwrap();
    let delete = cx.debug_bounds("ctx-delete").unwrap();
    assert!(invalid.bottom() < copy_name.top());
    assert!(copy_name.bottom() <= copy_path.top());
    assert!(copy_path.bottom() < delete.top());
    assert!(copy_name.top() - invalid.bottom() > copy_path.top() - copy_name.bottom());
    assert!(delete.top() - copy_path.bottom() > copy_path.top() - copy_name.bottom());

    cx.simulate_click(copy_name.center(), Modifiers::default());
    window.settle(cx);
    cx.update(|_, c| {
        assert!(!window.app.read(c).pages.library.read(c).is_context_menu_open());
        assert_eq!(
            c.read_from_clipboard().and_then(|item| item.text()).as_deref(),
            Some("角色-组000-A")
        );
    });

    open_menu(cx);
    let copy_path = cx.debug_bounds("ctx-copy-path").unwrap();
    cx.simulate_click(copy_path.center(), Modifiers::default());
    window.settle(cx);
    cx.update(|_, c| {
        assert!(!window.app.read(c).pages.library.read(c).is_context_menu_open());
        assert_eq!(
            c.read_from_clipboard().and_then(|item| item.text()).as_deref(),
            Some(expected_path)
        );
    });

    window.edit(cx, |a, _, c| {
        a.pages.library.update(c, |page, c| {
            let now = c.background_executor().now();
            page.open_detail("角色-组000-A".into(), now, c);
            page.toggle_detail_more(now);
        })
    });
    window.settle(cx);
    let invalid = cx.debug_bounds("d-more-invalid").unwrap();
    let copy_name = cx.debug_bounds("d-more-copy-name").unwrap();
    let copy_path = cx.debug_bounds("d-more-copy-path").unwrap();
    let delete = cx.debug_bounds("d-more-delete").unwrap();
    assert!(invalid.bottom() < copy_name.top());
    assert!(copy_name.bottom() <= copy_path.top());
    assert!(copy_path.bottom() < delete.top());
    assert!(copy_name.top() - invalid.bottom() > copy_path.top() - copy_name.bottom());
    assert!(delete.top() - copy_path.bottom() > copy_path.top() - copy_name.bottom());

    cx.simulate_click(copy_name.center(), Modifiers::default());
    window.settle(cx);
    cx.update(|_, c| {
        assert!(!window.app.read(c).pages.library.read(c).is_detail_more_open());
        assert_eq!(
            c.read_from_clipboard().and_then(|item| item.text()).as_deref(),
            Some("角色-组000-A")
        );
    });

    window.edit(cx, |a, _, c| {
        a.pages.library.update(c, |page, c| {
            page.toggle_detail_more(c.background_executor().now());
        })
    });
    window.settle(cx);
    let copy_path = cx.debug_bounds("d-more-copy-path").unwrap();
    cx.simulate_click(copy_path.center(), Modifiers::default());
    window.settle(cx);
    cx.update(|_, c| {
        assert!(!window.app.read(c).pages.library.read(c).is_detail_more_open());
        assert_eq!(
            c.read_from_clipboard().and_then(|item| item.text()).as_deref(),
            Some(expected_path)
        );
    });
}

#[gpui::test]
fn gamebanana_detail_drawer_widens_and_renders_description_while_unlinked_stays_unchanged(
    cx: &mut gpui::TestAppContext,
) {
    use std::fs;
    use std::path::PathBuf;
    use std::rc::Rc;

    use modstudio_community::GameBananaMod;
    use modstudio_core::release::GameBananaRelease;
    use modstudio_mods::manifest::{Manifest, save_manifest};
    use modstudio_mods::repository::RepoPaths;
    use modstudio_mods::repository::updates::set_association;

    use crate::features::library::LibraryPage;

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../.tmp")
        .join(format!("drawer-desc-{}", uuid::Uuid::new_v4()));
    let paths = RepoPaths {
        backups_dir: root.join("备份"),
        mods_dir:    root.join("安装"),
    };
    for name in ["角色-未关联", "角色-其他来源", "角色-网址关联", "角色-版本关联"] {
        fs::create_dir_all(paths.backups_dir.join(name)).unwrap();
    }
    let mut manifest = Manifest::default();
    manifest.mods.entry("角色-其他来源".into()).or_default().source_url =
        Some("https://ayakamods.com/mods/99".into());
    manifest.mods.entry("角色-网址关联".into()).or_default().source_url =
        Some("https://gamebanana.com/mods/202".into());
    manifest.mods.entry("角色-版本关联".into()).or_default().gamebanana = Some(GameBananaRelease {
        mod_id: 303,
        ..Default::default()
    });
    assert!(save_manifest(&paths.backups_dir, &manifest).success);

    let (window, cx) = TestWindow::open(cx);
    cx.simulate_resize(size(px(1280.), px(900.)));
    cx.update(|_, c| c.background_executor().allow_parking());
    window.edit(cx, |app, _, c| {
        let config = &mut c.global_mut::<Session>().config;
        config.backups_directory = paths.backups_dir.display().to_string();
        config.mods_directory = paths.mods_dir.display().to_string();
        config.categories = vec!["角色".into()];
        config.check_mod_updates = false;
        app.refresh_mod_library(None, c);
    });
    let wait_scan = |cx: &mut VisualTestContext, predicate: &dyn Fn(&LibraryPage) -> bool| {
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        loop {
            window.settle(cx);
            if cx.update(|_, c| predicate(window.app.read(c).pages.library.read(c))) {
                break;
            }
            assert!(std::time::Instant::now() < deadline, "等待模组库扫描超时");
            std::thread::sleep(Duration::from_millis(2));
        }
    };
    wait_scan(cx, &|page| page.mods.len() == 4);

    let open_mod = |name: &'static str, cx: &mut VisualTestContext| {
        window.edit(cx, |app, _, c| {
            app.pages.library.update(c, |page, c| {
                page.open_detail(name.into(), c.background_executor().now(), c);
            });
        });
        window.settle(cx);
    };

    // 未关联模组与非 GameBanana 链接保持 440px 宽度且不展示模组介绍。
    for name in ["角色-未关联", "角色-其他来源"] {
        open_mod(name, cx);
        let panel = cx.debug_bounds("mod-detail-drawer-panel").unwrap();
        assert_eq!(panel.size.width, px(440.), "{name}");
        assert!(cx.debug_bounds("drawer-description-section").is_none(), "{name}");
    }

    // 关联 GameBanana（source_url）后加宽 100px 到 540px，未命中缓存时显示加载状态。
    open_mod("角色-网址关联", cx);
    let wide_panel = cx.debug_bounds("mod-detail-drawer-panel").unwrap();
    assert_eq!(wide_panel.size.width, px(540.));
    assert!(cx.debug_bounds("drawer-description-section").is_some());
    assert!(cx.debug_bounds("drawer-description-loading").is_some());
    assert!(cx.debug_bounds("drawer-desc-trans").is_none());

    // 同步来自主壳的社区详情后立即展示富文本介绍与翻译按钮，并支持剧透折叠切换和滚区滚动。
    let long_paragraphs = "<p>Detailed mod overview paragraph for drawer scrolling.</p>".repeat(16);
    window.edit(cx, |app, _, c| {
        app.accept_update_profile(
            Rc::new(GameBananaMod {
                id:          202,
                name:        "Example Mod".into(),
                description: format!(
                    "<p>Hello GameBanana mod description.</p><details><summary>Notes</summary><p>Hidden details.</p></details>{long_paragraphs}"
                ),
                ..Default::default()
            }),
            c,
        );
    });
    window.settle(cx);
    assert!(cx.debug_bounds("drawer-description-loading").is_none());
    assert!(cx.debug_bounds("drawer-description-body").is_some());
    assert!(cx.debug_bounds("drawer-desc-trans").is_some());
    let before_body = cx.debug_bounds("drawer-description-body").unwrap();
    let spoiler = cx.debug_bounds("spoiler-drawer-desc-1").unwrap();
    cx.simulate_click(spoiler.center(), Modifiers::default());
    window.settle(cx);
    let after_body = cx.debug_bounds("drawer-description-body").unwrap();
    assert!(after_body.size.height > before_body.size.height);
    let section_before_scroll = cx.debug_bounds("drawer-description-section").unwrap();
    cx.simulate_event(ScrollEvent {
        position: wide_panel.center(),
        delta: ScrollDelta::Pixels(point(px(0.), px(-240.))),
        ..Default::default()
    });
    window.settle(cx);
    let section_after_scroll = cx.debug_bounds("drawer-description-section").unwrap();
    assert!(section_after_scroll.top() < section_before_scroll.top());

    // 通过 gamebanana 字段关联且介绍为空时，宽度仍为 540px，展示空介绍提示且不显示翻译按钮。
    window.edit(cx, |app, _, c| {
        app.accept_update_profile(
            Rc::new(GameBananaMod {
                id:          303,
                name:        "Empty Description Mod".into(),
                description: String::new(),
                ..Default::default()
            }),
            c,
        );
    });
    open_mod("角色-版本关联", cx);
    assert_eq!(cx.debug_bounds("mod-detail-drawer-panel").unwrap().size.width, px(540.));
    assert!(cx.debug_bounds("drawer-description-empty").is_some());
    assert!(cx.debug_bounds("drawer-desc-trans").is_none());

    // 解除关联并重扫后，抽屉立即恢复 440px 并移除模组介绍。
    let linked_item = cx.update(|_, c| {
        window
            .app
            .read(c)
            .pages
            .library
            .read(c)
            .mods
            .iter()
            .find(|item| item.name == "角色-版本关联")
            .cloned()
            .unwrap()
    });
    set_association(&paths, &linked_item, None).unwrap();
    window.edit(cx, |app, _, c| app.refresh_mod_library(None, c));
    wait_scan(cx, &|page| {
        page.mods
            .iter()
            .find(|item| item.name == "角色-版本关联")
            .is_some_and(|item| item.gamebanana.is_none() && item.source_url.is_none())
    });
    assert_eq!(cx.debug_bounds("mod-detail-drawer-panel").unwrap().size.width, px(440.));
    assert!(cx.debug_bounds("drawer-description-section").is_none());

    fs::remove_dir_all(root).unwrap();
}
