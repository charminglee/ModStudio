use crate::ini::IniFile;
use serde::{Deserialize, Serialize};

const SECTION: &str = "SplitPane";
const VERSION: &str = "1";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SplitLayout {
    pub sidebar_width: u16,
    pub assets_tree_width: u16,
    pub spine_bones_width: u16,
}

impl Default for SplitLayout {
    fn default() -> Self {
        Self {
            sidebar_width: 205,
            assets_tree_width: 320,
            spine_bones_width: 280,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub enum LayoutChange {
    Sidebar(u16),
    AssetsTree(u16),
    SpineBones(u16),
    ResetWorkbench,
}

impl SplitLayout {
    pub const SIDEBAR_MIN: u16 = 160;
    pub const SIDEBAR_MAX: u16 = 400;
    pub const TREE_MIN: u16 = 200;
    pub const BONES_MIN: u16 = 256;
    const MAX: u16 = 7680;

    pub(super) fn read(ini: &IniFile) -> Self {
        let default = Self::default();
        if ini.get(SECTION, "version") != Some(VERSION) {
            return default;
        }
        let width = |key, range: std::ops::RangeInclusive<u16>, fallback| {
            ini.get(SECTION, key)
                .and_then(|s| s.trim().parse::<u16>().ok())
                .filter(|value| range.contains(value))
                .unwrap_or(fallback)
        };
        Self {
            sidebar_width: width(
                "sidebar_width",
                Self::SIDEBAR_MIN..=Self::SIDEBAR_MAX,
                default.sidebar_width,
            ),
            assets_tree_width: width(
                "assets_tree_width",
                Self::TREE_MIN..=Self::MAX,
                default.assets_tree_width,
            ),
            spine_bones_width: width(
                "spine_bones_width",
                Self::BONES_MIN..=Self::MAX,
                default.spine_bones_width,
            ),
        }
    }

    pub(super) fn write(self, ini: &mut IniFile) {
        ini.set(SECTION, "version", VERSION);
        ini.set(SECTION, "sidebar_width", self.sidebar_width.to_string());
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
            Self::Sidebar(width) => {
                layout.sidebar_width =
                    width.clamp(SplitLayout::SIDEBAR_MIN, SplitLayout::SIDEBAR_MAX)
            }
            Self::AssetsTree(width) => {
                layout.assets_tree_width = width.clamp(SplitLayout::TREE_MIN, SplitLayout::MAX)
            }
            Self::SpineBones(width) => {
                layout.spine_bones_width = width.clamp(SplitLayout::BONES_MIN, SplitLayout::MAX)
            }
            Self::ResetWorkbench => {
                layout = SplitLayout {
                    sidebar_width: layout.sidebar_width,
                    ..SplitLayout::default()
                }
            }
        }
        layout.write(ini);
    }
}
