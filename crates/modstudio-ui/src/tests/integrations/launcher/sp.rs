use super::*;

#[test]
fn matches_versioned_window_only_inside_the_selected_installation() {
    let launcher = Path::new(r"E:\SilverPalaceLauncherCN\Launcher.exe");
    for path in [
        r"E:\SilverPalaceLauncherCN\1.2.8.2416\SilverPalaceLauncherCN.exe",
        r"e:\silverpalacelaunchercn\2.0.11.9\SilverPalaceLauncherCN.exe",
    ] {
        assert!(matches_installation(launcher, Path::new(path)));
    }
    for path in [
        r"E:\SilverPalaceLauncherCN\1.2.8.2416\SilverPalaceMonitorCN.exe",
        r"E:\AnotherGame\1.2.8.2416\SilverPalaceLauncherCN.exe",
        r"E:\SilverPalaceLauncherCN\SilverPalaceLauncherCN.exe",
        r"E:\SilverPalaceLauncherCN\old\SilverPalaceLauncherCN.exe",
        r"E:\SilverPalaceLauncherCN\1.2.b.2416\SilverPalaceLauncherCN.exe",
    ] {
        assert!(!matches_installation(launcher, Path::new(path)));
    }
}

#[test]
fn recognizes_only_explicit_game_start_labels() {
    assert!(start_label("开始游戏"));
    assert!(start_label("启 动 游 戏"));
    for label in [
        "",
        "游戏运行中",
        "更新游戏",
        "预约游戏",
        "下载游戏",
        "登录",
        "开始游戏前请确认",
        "开始下载",
    ] {
        assert!(!start_label(label));
    }
}

#[test]
fn matches_the_primary_button_across_display_scales_and_excludes_adjacent_controls() {
    assert_eq!(button_point(0, 0, 0, 0), None);
    assert_eq!(button_point(1024, 768, 881, 616), None);
    for scale in [100, 125, 150, 200] {
        let width = 1296 * scale / 100;
        let height = 736 * scale / 100;
        let x = 1115 * scale / 100;
        let y = 590 * scale / 100;
        assert_eq!(
            button_point(width, height, x + 3, y - 2),
            Some(LPARAM(((y << 16) | x) as isize))
        );
        assert_eq!(button_point(width, height, 956 * scale / 100, y), None);
        assert_eq!(button_point(width, height, x, height / 2), None);
        assert_eq!(button_point(width, height, width / 2, y), None);
    }
}
