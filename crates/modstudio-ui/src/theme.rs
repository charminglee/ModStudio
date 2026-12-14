//! 暖白、朱红、墨黑半透明视觉令牌（沿用自原应用设计规范）。

use gpui_kit::{Hsla, Rgba, rgb, rgba};

/// 暖白纸面底色（`#f3efe6`）。
pub fn paper() -> Hsla {
    rgb(0xf3efe6).into()
}

/// 暖白半透明内容底色，允许底层背景图穿透（`#f3efe6 / 62%`）。
pub fn surface_paper() -> Hsla {
    rgba(0xf3efe69e).into()
}

/// 米白高可读卡片与控件底色（`#fffcf6 / 90%`）。
pub fn surface_cream() -> Hsla {
    rgba(0xfffcf6e6).into()
}

/// 墨黑前景色（`#20201e`）。
pub fn ink() -> Hsla {
    rgb(0x20201e).into()
}

/// 墨黑半透明面板底色（`#20201e / 76%`）。
pub fn surface_ink() -> Hsla {
    rgba(0x20201ec2).into()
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

/// 次要正文色（`#625b51`）。
pub fn muted_ink() -> Hsla {
    rgb(0x625b51).into()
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
