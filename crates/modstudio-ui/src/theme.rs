//! 暖白、朱红、墨黑半透明视觉令牌与 20 角色调色盘（严格对齐原版 `index.css` 与 `character-palettes.ts`）。

use gpui_kit::component::theme::Theme;
use gpui_kit::{App, Hsla, Rgba, px, rgb, rgba};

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

/// 完整复刻原版 `character-palettes.ts` 的 20 角色 4 色调色盘。
pub fn character_palette(category: &str) -> Option<[u32; 4]> {
    match category {
        "娜娜莉" => Some([0xf56b85, 0xbf254c, 0xfff1e4, 0xa298a7]),
        "九原" => Some([0x9789ec, 0x645b7a, 0xf0d8cf, 0x8b879b]),
        "薄荷" => Some([0x62d5e1, 0x1e8faa, 0x89feff, 0xd8aeb8]),
        "伊洛伊" => Some([0x71d6b7, 0x65938c, 0xbcdbc7, 0xa8727f]),
        "安魂曲" => Some([0xdc76aa, 0xad0b39, 0xd8d3eb, 0x917686]),
        "主角" => Some([0xc3c1cc, 0x7a7283, 0xe5e5ea, 0x9a98a7]),
        "哈尼娅" => Some([0xda65ac, 0xbf4b8f, 0xf597d8, 0xd0c0bf]),
        "哈索尔" => Some([0xf5e2d9, 0x908e8f, 0xdfdee0, 0xb0b2b7]),
        "小吱" => Some([0xc27a98, 0xa9637f, 0xe3aec0, 0x8f92a1]),
        "早雾" => Some([0x97b4ce, 0xbd3436, 0xfdece2, 0xc6c1cb]),
        "明音凛" => Some([0xd8967a, 0x8c8897, 0xfcdfbb, 0xc0896f]),
        "曳尔沐" => Some([0x8793b5, 0x726f8c, 0xd8deee, 0xf4e0da]),
        "残虹" => Some([0xc1c7dc, 0x8489a1, 0xf8e6e2, 0x7f7983]),
        "法帝娅" => Some([0x987cc2, 0x7d1240, 0xe6d5e0, 0x7152a4]),
        "浔" => Some([0xc57578, 0x8d7779, 0xf6e3df, 0xd2a5aa]),
        "海月" => Some([0xea84ad, 0x5d67aa, 0xffdce6, 0x89577e]),
        "灵可" => Some([0x7ecabe, 0xc774aa, 0xf0c3e0, 0x76a4ac]),
        "真红" => Some([0xdc5b9a, 0x575b7c, 0xf6dcdd, 0x9d5582]),
        "达芙蒂尔" => Some([0x6d94d5, 0x254394, 0xa1cbee, 0xe0d1d4]),
        "黑羽" => Some([0xdcb55d, 0x697c8a, 0xf0d4bd, 0x9d7326]),
        _ => None,
    }
}

/// 按 6 秒 4 色关键帧循环插值采样角色发光边框颜色（`phase` 为 `[0, 1)`）。
pub fn sample_character_color(palette: [u32; 4], phase: f32, alpha: f32) -> Hsla {
    let scaled = phase.rem_euclid(1.0) * 4.0;
    let idx = (scaled.floor() as usize) % 4;
    let next = (idx + 1) % 4;
    let local_t = scaled - scaled.floor();
    // ease-in-out 平滑过渡
    let smooth = local_t * local_t * (3.0 - 2.0 * local_t);

    let c0 = palette[idx];
    let c1 = palette[next];
    let r = lerp(
        ((c0 >> 16) & 0xff) as f32,
        ((c1 >> 16) & 0xff) as f32,
        smooth,
    ) / 255.0;
    let g = lerp(((c0 >> 8) & 0xff) as f32, ((c1 >> 8) & 0xff) as f32, smooth) / 255.0;
    let b = lerp((c0 & 0xff) as f32, (c1 & 0xff) as f32, smooth) / 255.0;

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

/// 在 RGBA 空间线性插值两个 `Hsla` 颜色（避免暖白与朱红在 HSL 色环上绕经绿色）。
pub fn lerp_hsla(a: Hsla, b: Hsla, t: f32) -> Hsla {
    let t = t.clamp(0.0, 1.0);
    if t <= 0.0 {
        return a;
    }
    if t >= 1.0 {
        return b;
    }
    let ra = Rgba::from(a);
    let rb = Rgba::from(b);
    Rgba {
        r: lerp(ra.r, rb.r, t),
        g: lerp(ra.g, rb.g, t),
        b: lerp(ra.b, rb.b, t),
        a: lerp(ra.a, rb.a, t),
    }
    .into()
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// 在应用启动时覆盖 `gpui-component` 全局主题色板与圆角，使所有内置控件天然贴合原版 NTEMM 设计系统。
pub fn apply_ntemm_theme(cx: &mut App) {
    Theme::update(cx, |theme| {
        theme.font_family = "Microsoft YaHei UI".into();
        theme.mono_font_family = "Consolas".into();
        theme.radius = px(6.0);
        theme.radius_lg = px(8.0);

        let c = &mut theme.colors;
        c.background = paper();
        c.foreground = ink();
        c.border = border_control();
        c.input = rgb(0x3a3a37).into();
        c.ring = vermilion();
        c.accent = peach();
        c.accent_foreground = rgb(0x9b2720).into();
        c.muted = rgb(0xe7e2d8).into();
        c.muted_foreground = muted_ink();
        c.selection = rgba(0xce3e3540).into();

        c.primary = vermilion();
        c.primary_hover = vermilion_hover();
        c.primary_active = rgb(0xb3322a).into();
        c.primary_foreground = cream();

        c.button_primary = vermilion();
        c.button_primary_hover = vermilion_hover();
        c.button_primary_active = rgb(0xb3322a).into();
        c.button_primary_foreground = cream();

        c.secondary = cream();
        c.secondary_hover = sand_pill();
        c.secondary_active = rgb(0xdad0bf).into();
        c.secondary_foreground = ink();

        c.button = cream();
        c.button_hover = sand_pill();
        c.button_active = rgb(0xdad0bf).into();
        c.button_foreground = ink();

        c.button_secondary = cream();
        c.button_secondary_hover = sand_pill();
        c.button_secondary_active = rgb(0xdad0bf).into();
        c.button_secondary_foreground = ink();

        c.danger = destructive();
        c.danger_hover = rgba(0xb93028e6).into();
        c.danger_active = rgb(0x9f2720).into();
        c.danger_foreground = cream();
        c.button_danger = destructive();
        c.button_danger_hover = rgba(0xb93028e6).into();
        c.button_danger_active = rgb(0x9f2720).into();
        c.button_danger_foreground = cream();

        c.success = success();
        c.success_foreground = cream();
        c.warning = warning();
        c.warning_foreground = cream();

        c.popover = cream();
        c.popover_foreground = ink();
        c.switch = rgba(0x20201e26).into();
        c.switch_thumb = rgb(0xffffff).into();
    });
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
