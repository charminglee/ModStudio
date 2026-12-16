use gpui::TestAppContext;
use gpui::component::theme::Theme;
use modstudio_ui_kit::theme::{ThemeId, ThemeManager};
use std::time::Duration;

const NTE: ThemeId = ThemeId("NTE");
const SP: ThemeId = ThemeId("SP");

#[gpui::test]
fn registered_game_themes_switch_smoothly(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui::init(cx);
        let registry = crate::themes::registry();
        let nte = registry.get(NTE).unwrap();
        assert_eq!(nte.categories().len(), 20);
        assert!(nte.category("娜娜莉").unwrap().is_animated());
        let sp = registry.get(SP).unwrap();
        assert_eq!(sp.dimensions, nte.dimensions);
        assert_eq!(sp.categories().len(), 4);
        assert!(sp.category("侦探").unwrap().is_animated());
        assert_ne!(sp.colors.accent, sp.colors.focus);
        ThemeManager::install(registry, NTE, cx).unwrap();
    });
    let cx = cx.add_empty_window();
    cx.update(|window, cx| {
        ThemeManager::switch_to(SP, window, cx).unwrap();
        assert_eq!(ThemeManager::target(cx), SP);
        cx.background_executor()
            .advance_clock(Duration::from_secs(1));
        window.simulate_next_frame(cx);
        let current = ThemeManager::current(cx);
        assert_eq!(current.id, SP);
        assert_eq!(Theme::global(cx).colors.primary, current.colors.accent);
        assert_eq!(Theme::global(cx).radius, current.dimensions.control_radius);
    });
}
