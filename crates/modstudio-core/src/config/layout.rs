use crate::ini::IniFile;
use serde::{Deserialize, Serialize};

const SECTION: &str = "SplitPane";
const VERSION: &str = "1";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SplitLayout {
    pub assets_tree_width: u16,
    pub spine_bones_width: u16,
}

impl Default for SplitLayout {
    fn default() -> Self {
        Self {
            assets_tree_width: 320,
            spine_bones_width: 280,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub enum LayoutChange {
    AssetsTree(u16),
    SpineBones(u16),
    Reset,
}

impl SplitLayout {
    pub const TREE_MIN: u16 = 200;
    pub const BONES_MIN: u16 = 256;
    const MAX: u16 = 7680;

    pub(super) fn read(ini: &IniFile) -> Self {
        let default = Self::default();
        if ini.get(SECTION, "version") != Some(VERSION) {
            return default;
        }
        let width = |key, minimum, fallback| {
            ini.get(SECTION, key)
                .and_then(|s| s.trim().parse::<u16>().ok())
                .filter(|value| (minimum..=Self::MAX).contains(value))
                .unwrap_or(fallback)
        };
        Self {
            assets_tree_width: width(
                "assets_tree_width",
                Self::TREE_MIN,
                default.assets_tree_width,
            ),
            spine_bones_width: width(
                "spine_bones_width",
                Self::BONES_MIN,
                default.spine_bones_width,
            ),
        }
    }

    pub(super) fn write(self, ini: &mut IniFile) {
        ini.set(SECTION, "version", VERSION);
        ini.set(
            SECTION,
            "assets_tree_width",
            self.assets_tree_width.to_string(),
        );
        ini.set(
            SECTION,
            "spine_bones_width",
            self.spine_bones_width.to_string(),
        );
    }
}

impl LayoutChange {
    pub(super) fn apply(self, ini: &mut IniFile) {
        let mut layout = SplitLayout::read(ini);
        match self {
            Self::AssetsTree(width) => {
                layout.assets_tree_width = width.clamp(SplitLayout::TREE_MIN, SplitLayout::MAX)
            }
            Self::SpineBones(width) => {
                layout.spine_bones_width = width.clamp(SplitLayout::BONES_MIN, SplitLayout::MAX)
            }
            Self::Reset => layout = SplitLayout::default(),
        }
        layout.write(ini);
    }
}
