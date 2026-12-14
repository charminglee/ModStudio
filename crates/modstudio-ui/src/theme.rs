//! 暖白、朱红、墨黑半透明视觉令牌（完整对齐原应用设计规范）。

use gpui_kit::{Hsla, Rgba, rgb, rgba};

/// 暖白纸面底色（`#f3efe6`）。
pub fn paper() -> Hsla {
    rgb(0xf3efe6).into()
}

/// 暖白半透明内容底色，允许底层背景图穿透（`#f3efe6 / 52%`）。
pub fn surface_paper() -> Hsla {
    rgba(0xf3efe685).into()
}

/// 米白高可读卡片与控件底色（`#fffcf6 / 92%`）。
pub fn surface_cream() -> Hsla {
    rgba(0xfffcf6eb).into()
}

/// 纯米白弹层与详情面板底色（`#fffcf6 / 95%`）。
pub fn surface_panel() -> Hsla {
    rgba(0xfffcf6f2).into()
}

/// 墨黑前景色（`#20201e`）。
pub fn ink() -> Hsla {
    rgb(0x20201e).into()
}

/// 墨黑半透明面板底色，用于顶栏与左侧角色侧栏（`#20201e / 72%`）。
pub fn surface_ink() -> Hsla {
    rgba(0x20201eb8).into()
}

/// 墨黑侧栏深选中态底色。
pub fn surface_ink_hover() -> Hsla {
    rgba(0xfffcf622).into()
}

/// 朱红主强调色（`#ce3e35`）。
pub fn vermilion() -> Hsla {
    rgb(0xce3e35).into()
}

/// 浅桃红选中态底色（`#f4e3de`）。
pub fn peach() -> Hsla {
    rgb(0xf4e3de).into()
}

/// 细分割线与边框色（`#d4ccbf`）。
pub fn rule() -> Hsla {
    rgb(0xd4ccbf).into()
}

/// 模组卡片描边色（`#886b50 / 45%`）。
pub fn card_border() -> Hsla {
    rgba(0x886b5073).into()
}

/// 次要正文色（`#625b51`）。
pub fn muted_ink() -> Hsla {
    rgb(0x625b51).into()
}

/// 墨黑底上的次要浅色字（`#c4b9ae`）。
pub fn ink_muted() -> Hsla {
    rgb(0xc4b9ae).into()
}

/// 已安装成功绿（`#33614d`）。
pub fn success() -> Hsla {
    rgb(0x33614d).into()
}

/// 已安装浅绿底色（`#dceee5`）。
pub fn success_soft() -> Hsla {
    rgb(0xdceee5).into()
}

/// 警告琥珀色（`#9a5c1d`）。
pub fn warning() -> Hsla {
    rgb(0x9a5c1d).into()
}

/// 警告浅底色（`#f6ebd8`）。
pub fn warning_soft() -> Hsla {
    rgb(0xf6ebd8).into()
}

/// 生成指定透明度的暖白背景遮罩色（0.0～1.0）。
pub fn background_mask(opacity: f32) -> Hsla {
    let alpha = opacity.clamp(0.0, 1.0);
    Rgba {
        r: 243.0 / 255.0,
        g: 239.0 / 255.0,
        b: 230.0 / 255.0,
        a: alpha,
    }
    .into()
}
