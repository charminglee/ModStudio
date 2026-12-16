use modstudio_ui_kit::theme::{ThemeId, ThemeRegistry};

include!(concat!(env!("OUT_DIR"), "/themes.rs"));

pub const DEFAULT_THEME: ThemeId = ThemeId("NTE");

pub fn registry() -> ThemeRegistry {
    let mut registry = ThemeRegistry::default();
    for definition in DEFINITIONS {
        registry.register(definition()).expect("游戏主题注册失败");
    }
    registry
}
