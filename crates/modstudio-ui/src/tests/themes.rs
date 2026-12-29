use std::time::Duration;

use nyui::components::HighlightPaint;
use nyui::gpui::base::Theme;
use nyui::gpui::{self, TestAppContext, px, rgb};
use nyui::theme::{ThemeId, ThemeManager};

use crate::themes;

#[test]
fn game_palettes_preserve_role_cycles_and_product_colors() {
    let registry = themes::registry();
    let nte = registry.get(&"NTE".into()).unwrap();
    let sp = registry.get(&"SP".into()).unwrap();
    let warm = themes::resolve(&nte);
    let cool = themes::resolve(&sp);
    assert_eq!(warm.dimensions, cool.dimensions);
    for (core, product) in [(&nte, &warm), (&sp, &cool)] {
        assert_eq!(core.metrics.icon_size, px(15.));
        assert_eq!(core.metrics.spacing.md, px(8.));
        assert_eq!(core.metrics.spacing.xs, px(4.));
        assert_eq!(core.colors.accent, product.colors.accent);
        assert_eq!(core.colors.on_accent, product.colors.on_accent);
        assert_eq!(core.colors.inverse_border, product.colors.inverse_border);
        assert_eq!(core.colors.on_inverse, product.colors.canvas);
    }
    assert_eq!(nte.colors.canvas, rgb(0xF3EFE6).into());
    assert_eq!(nte.colors.accent, rgb(0xCE3E35).into());
    assert_eq!(sp.colors.canvas, rgb(0xE6E6EC).into());
    assert_eq!(sp.colors.focus, rgb(0xB08A3E).into());
    assert_ne!(sp.colors.accent, sp.colors.focus);
    assert_eq!(warm.motion.accent_pop.duration, Duration::from_millis(280));
    assert_eq!(cool.motion.accent_pop.duration, Duration::from_millis(320));
    assert_eq!(nte.motion.cycle, Duration::from_secs(6));
    assert_eq!(sp.motion.cycle, Duration::from_secs(7));
    assert_eq!(nte.motion.ripple.duration, Duration::from_millis(620));
    assert_eq!(sp.motion.ripple.duration, Duration::from_millis(680));

    for name in [
        "娜娜莉",
        "九原",
        "薄荷",
        "伊洛伊",
        "安魂曲",
        "主角",
        "哈尼娅",
        "哈索尔",
        "小吱",
        "早雾",
        "明音凛",
        "曳尔沐",
        "残虹",
        "法帝娅",
        "浔",
        "海月",
        "灵可",
        "真红",
        "达芙蒂尔",
        "黑羽",
    ] {
        assert!(matches!(warm.category(name), Some(HighlightPaint::Cycle(_))));
        assert_eq!(cool.category(name), None);
    }
    for name in ["侦探", "阿芙", "厄什栗", "灰姑娘"] {
        assert!(matches!(cool.category(name), Some(HighlightPaint::Cycle(_))));
        assert_eq!(warm.category(name), None);
    }
}

#[gpui::test]
fn game_themes_blend_and_project_together_in_both_directions(cx: &mut TestAppContext) {
    cx.update(|cx| {
        nyui::init(nyui::UiConfig::new(themes::registry(), themes::DEFAULT_THEME), cx).unwrap();
        cx.set_reduce_motion(false);
    });
    let window = cx.add_empty_window();
    for id in [ThemeId::from("SP"), ThemeId::from("NTE")] {
        let (from, to) = window.update(|_, cx| {
            let from = themes::current(cx);
            let target = ThemeManager::registry(cx).get(&id).unwrap();
            assert_eq!(target.motion.theme.duration, Duration::from_millis(500));
            ThemeManager::switch_to(&id, cx).unwrap();
            assert_eq!(ThemeManager::target(cx), id);
            (from, themes::resolve(&target))
        });
        window.update(|window, cx| {
            cx.background_executor().advance_clock(Duration::from_millis(250));
            window.simulate_next_frame(cx);
            let frame = themes::current(cx);
            let core = ThemeManager::current(cx);
            let base = &Theme::global(cx).tokens;
            assert_ne!(frame.colors.row_selected, from.colors.row_selected);
            assert_ne!(frame.colors.row_selected, to.colors.row_selected);
            assert_ne!(frame.colors.background_mask, from.colors.background_mask);
            assert_ne!(frame.colors.background_mask, to.colors.background_mask);
            assert_eq!(core.colors.inverse_surface, frame.colors.inverse_panel);
            assert_eq!(core.syntax.keyword, frame.colors.syntax_keyword);
            assert_eq!(base.colors.primary, frame.colors.accent);
            assert_eq!(base.colors.selection, frame.colors.selection);
            assert_eq!(base.shadow.lg, frame.elevation.overlay_shadow);
            assert_eq!(base.radius.sm, frame.dimensions.control_radius);
            cx.background_executor().advance_clock(Duration::from_millis(250));
            window.simulate_next_frame(cx);
            assert_eq!(ThemeManager::current(cx).id, id);
            assert_eq!(themes::current(cx).colors, to.colors);
        });
    }
}
