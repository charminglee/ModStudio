//! 启动主题选择与尚待迁移的页面样式。

use gpui_kit::{App, Hsla, Rgba, rgb, rgba};
pub use modstudio_ui_kit::motion::mix_color as lerp_hsla;
use modstudio_ui_kit::theme::{NTE, ThemeManager, ThemeRegistry};

pub fn install_for_last_game(cx: &mut App) {
    // 当前唯一游戏为 NTE，启动主题与是否恢复上次分类相互独立。
    ThemeManager::install(ThemeRegistry::builtins(), NTE, cx).expect("无法应用 NTE 主题");
}

/// 暖白纸面底色（`--paper: #f3efe6`）。
pub fn paper() -> Hsla {
    rgb(0xf3efe6).into()
}

/// 纯米白底色（`--cream: #fffcf6`）。
pub fn cream() -> Hsla {
    rgb(0xfffcf6).into()
}

/// 暖白半透明内容底色（`--surface-paper: rgb(243 239 230 / 40%)`）。
pub fn surface_paper() -> Hsla {
    rgba(0xf3efe666).into()
}

/// 米白半透明卡片底色（`--surface-cream: rgb(255 252 246 / 60%)`）。
pub fn surface_cream() -> Hsla {
    rgba(0xfffcf699).into()
}

/// 模组行常态底色（`rgb(255 252 246 / 40%)`）。
pub fn mod_row_bg() -> Hsla {
    rgba(0xfffcf666).into()
}

/// 模组行悬停底色（`rgb(244 237 226 / 60%)`）。
pub fn mod_row_hover() -> Hsla {
    rgba(0xf4ede299).into()
}

/// 模组行选中／激活底色（`rgb(244 227 222 / 62%)`）。
pub fn mod_row_active() -> Hsla {
    rgba(0xf4e3de9e).into()
}

/// 米白实色面板底色（用于工作台卡片、Toast 等）。
pub fn surface_panel() -> Hsla {
    cream()
}

/// 墨黑前景色（`--ink: #20201e`）。
pub fn ink() -> Hsla {
    rgb(0x20201e).into()
}

/// 墨黑半透明面板底色（`--surface-ink: rgb(32 32 30 / 65%)`）。
pub fn surface_ink() -> Hsla {
    rgba(0x20201ea6).into()
}

/// 顶部导航未选中悬停底色（`#393832`）。
pub fn nav_hover() -> Hsla {
    rgb(0x393832).into()
}

/// 侧栏行未选中悬停底色（`#35342f`）。
pub fn sidebar_hover() -> Hsla {
    rgb(0x35342f).into()
}

/// 标题栏 6 键常规悬停底色（`#ffffff20`）。
pub fn window_control_hover() -> Hsla {
    rgba(0xffffff20).into()
}

/// 品牌条底部细线色（`#65635b`）。
pub fn brand_strip_border() -> Hsla {
    rgb(0x65635b).into()
}

/// 朱红主强调色（`--vermilion: #ce3e35`）。
pub fn vermilion() -> Hsla {
    rgb(0xce3e35).into()
}

/// 朱红悬停微暗色。
pub fn vermilion_hover() -> Hsla {
    rgba(0xce3e35e6).into()
}

/// 浅桃红选中态底色（`--peach: #f4e3de`）。
pub fn peach() -> Hsla {
    rgb(0xf4e3de).into()
}

/// 次级米灰胶囊底色（筛选按钮未选中 `#e7dfd1`）。
pub fn sand_pill() -> Hsla {
    rgb(0xe7dfd1).into()
}

/// 细分割线与边框色（`--rule: #d4ccbf`）。
pub fn rule() -> Hsla {
    rgb(0xd4ccbf).into()
}

/// 通用控件描边色（`hsl(38 14% 70%)` ≈ `#bdb5a7`）。
pub fn border_control() -> Hsla {
    rgb(0xbdb5a7).into()
}

/// 模组分组与卡片实色描边（`--mod-card-border: #886b50`）。
pub fn card_border() -> Hsla {
    rgb(0x886b50).into()
}

/// 次要正文色（`#655c50`）。
pub fn muted_ink() -> Hsla {
    rgb(0x655c50).into()
}

/// 表单帮助说明深暖灰（`#514a42`）。
pub fn help_ink() -> Hsla {
    rgb(0x514a42).into()
}

/// 墨黑底上的次要浅色字（`#c2b9aa`）。
pub fn ink_muted() -> Hsla {
    rgb(0xc2b9aa).into()
}

/// 已安装成功绿（`#376552`）。
pub fn success() -> Hsla {
    rgb(0x376552).into()
}

/// 已安装浅绿底色（`#dceee5`）。
pub fn success_soft() -> Hsla {
    rgb(0xdceee5).into()
}

/// 失效／警告琥珀色（`#9b5c0b`）。
pub fn warning() -> Hsla {
    rgb(0x9b5c0b).into()
}

/// 警告浅底色（`#f6ebd8`）。
pub fn warning_soft() -> Hsla {
    rgb(0xf6ebd8).into()
}

/// 危险红（`hsl(4 61% 45%)` ≈ `#b93028`）。
pub fn destructive() -> Hsla {
    rgb(0xb93028).into()
}

/// 暗暖墨弹层／抽屉主体背景（`#272623`）。
pub fn dark_panel() -> Hsla {
    rgb(0x272623).into()
}

/// 暗暖墨弹层／抽屉顶部栏背景（`#302d28`）。
pub fn dark_header() -> Hsla {
    rgb(0x302d28).into()
}

/// 暗暖墨弹层页脚背景（`#24231f`）。
pub fn dark_footer() -> Hsla {
    rgb(0x24231f).into()
}

/// 暗暖墨外框描边（`#82796c`）。
pub fn dark_border() -> Hsla {
    rgb(0x82796c).into()
}

/// 暗暖墨内部分割线（`#59544c`）。
pub fn dark_rule() -> Hsla {
    rgb(0x59544c).into()
}

/// 暗暖墨内部面板框线（`#726c61`）。
pub fn dark_panel_border() -> Hsla {
    rgb(0x726c61).into()
}

/// 暗暖墨章节小标题左侧装饰条色（`#ce725a`）。
pub fn section_accent() -> Hsla {
    rgb(0xce725a).into()
}

/// 弹层遮罩色（`rgb(17 16 14 / 78%)`）。
pub fn dialog_overlay() -> Hsla {
    rgba(0x11100ec7).into()
}

/// 抽屉轻遮罩色（`rgb(0 0 0 / 28%)`）。
pub fn drawer_overlay() -> Hsla {
    rgba(0x00000047).into()
}

/// 生成原版墨黑背景遮罩色（`.background-mask { background: var(--ink); opacity: ... }`）。
pub fn background_mask(opacity: f32) -> Hsla {
    let alpha = opacity.clamp(0.0, 1.0);
    Rgba {
        r: 32.0 / 255.0,
        g: 32.0 / 255.0,
        b: 30.0 / 255.0,
        a: alpha,
    }
    .into()
}

/// 将 24 位 RGB 转为 `Rgba`。
pub fn rgb_with_alpha(hex: u32, alpha: f32) -> Hsla {
    let r = ((hex >> 16) & 0xff) as f32 / 255.0;
    let g = ((hex >> 8) & 0xff) as f32 / 255.0;
    let b = (hex & 0xff) as f32 / 255.0;
    Rgba {
        r,
        g,
        b,
        a: alpha.clamp(0.0, 1.0),
    }
    .into()
}

/// 菜单项悬停前景色（`--accent-foreground: #9b2720`）。
pub fn menu_accent_fg() -> Hsla {
    rgb(0x9b2720).into()
}

/// 菜单危险项悬停底色（`hsl(var(--destructive) / 15%)`）。
pub fn menu_destructive_hover() -> Hsla {
    rgb_with_alpha(0xb93028, 0.15)
}

/// 模组包裹图标边框色（`#655f54`）。
pub fn mod_package_border() -> Hsla {
    rgb(0x655f54).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lerp_hsla_interpolates_linearly_in_rgba_space() {
        let a = cream();
        let b = vermilion();
        let mid = Rgba::from(lerp_hsla(a, b, 0.5));
        let ra = Rgba::from(a);
        let rb = Rgba::from(b);
        assert!((mid.r - (ra.r + rb.r) * 0.5).abs() < 0.01);
        assert!((mid.g - (ra.g + rb.g) * 0.5).abs() < 0.01);
        assert!((mid.b - (ra.b + rb.b) * 0.5).abs() < 0.01);
        assert!((mid.a - 1.0).abs() < 0.01);
    }
}
