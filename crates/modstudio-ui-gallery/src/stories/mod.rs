mod button;
mod category;
mod dropdown;
mod feedback;
mod form;
mod motion;
mod split;

pub use button::ButtonStory;
pub use category::CategoryStory;
pub use dropdown::DropdownStory;
pub use feedback::FeedbackStory;
pub use form::FormStory;
pub use motion::MotionStory;
pub use split::SplitStory;

use gpui::{Div, Hsla, IntoElement, ParentElement as _, Styled as _, div, px};
use modstudio_ui_kit::theme::ResolvedTheme;

fn panel(theme: &ResolvedTheme, title: &'static str) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(theme.dimensions.padding)
        .bg(theme.colors.surface)
        .border(theme.dimensions.border)
        .border_color(theme.colors.rule)
        .rounded(theme.dimensions.panel_radius)
        .p(px(16.0))
        .child(
            div()
                .text_size(theme.typography.base)
                .font_weight(theme.typography.bold)
                .child(title),
        )
}

fn code(theme: &ResolvedTheme, sample: String) -> Div {
    div()
        .bg(theme.colors.inverse)
        .text_color(theme.colors.canvas)
        .rounded(theme.dimensions.panel_radius)
        .p(px(16.0))
        .font_family(theme.typography.mono_family)
        .line_height(theme.typography.line_height)
        .text_size(theme.typography.mono)
        .child(sample)
}

fn hex(color: Hsla) -> String {
    let c = color.to_rgb();
    let byte = |v: f32| (v * 255.0).round() as u8;
    format!("#{:02X}{:02X}{:02X}", byte(c.r), byte(c.g), byte(c.b))
}

pub fn foundation(t: &ResolvedTheme) -> impl IntoElement + use<> {
    let c = t.colors;
    let d = t.dimensions;
    let ty = t.typography;
    let colors = [
        ("纸面", c.canvas),
        ("卡片", c.surface),
        ("正文", c.text),
        ("辅助文字", c.text_muted),
        ("主色", c.accent),
        ("成功", c.success),
        ("警告", c.warning),
        ("危险", c.danger),
    ];
    let swatches = colors.chunks(4).map(|row| {
        div()
            .flex()
            .gap(d.padding)
            .children(row.iter().map(|&(name, color)| {
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .gap(d.compact_gap)
                    .child(
                        div()
                            .h(d.control_height)
                            .bg(color)
                            .rounded(d.control_radius)
                            .border(d.border)
                            .border_color(c.rule),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .flex_wrap()
                            .gap(px(2.0))
                            .child(div().font_weight(ty.semibold).child(name))
                            .child(
                                div()
                                    .font_family(ty.mono_family)
                                    .text_size(ty.mono)
                                    .text_color(c.text_muted)
                                    .child(hex(color)),
                            ),
                    )
            }))
    });
    let dimensions = [
        ("控件高度", d.control_height),
        ("图标", d.icon),
        ("间距", d.gap),
        ("区块间距", d.block_gap),
        ("标签圆角", d.badge_radius),
        ("控件圆角", d.control_radius),
        ("面板圆角", d.panel_radius),
        ("对话框圆角", d.dialog_radius),
    ];
    let motion = [
        ("快速", t.motion.fast),
        ("标准", t.motion.normal),
        ("舒缓", t.motion.slow),
        ("主题", t.motion.theme),
        ("背景", t.motion.background),
    ];
    div()
        .flex()
        .flex_col()
        .gap(d.padding)
        .child(panel(t, "语义色").gap(d.gap).children(swatches))
        .child(
            div()
                .flex()
                .gap(d.padding)
                .child(
                    panel(t, "文字层级")
                        .flex_1()
                        .gap(d.compact_gap)
                        .child(
                            div()
                                .text_size(ty.heading)
                                .font_weight(ty.bold)
                                .child("模组库"),
                        )
                        .child(
                            div()
                                .text_size(ty.section_heading)
                                .font_weight(ty.semibold)
                                .child("已安装"),
                        )
                        .child(
                            div()
                                .text_size(ty.body)
                                .line_height(ty.body_line)
                                .child("管理已安装的模组和资源。"),
                        )
                        .child(
                            div()
                                .text_size(ty.label)
                                .line_height(ty.label_line)
                                .font_weight(ty.medium)
                                .child("筛选与排序"),
                        )
                        .child(
                            div()
                                .text_size(ty.caption)
                                .text_color(c.text_muted)
                                .child(ty.family),
                        )
                        .child(
                            div()
                                .font_family(ty.mono_family)
                                .text_size(ty.mono)
                                .child("Mod Studio  ／  NTE"),
                        )
                        .child(
                            div()
                                .text_size(ty.hint)
                                .text_color(c.text_muted)
                                .child(format!(
                                    "正文　{} px　行高　{} px",
                                    f32::from(ty.body),
                                    f32::from(ty.body_line)
                                )),
                        )
                        .child(div().text_size(ty.caption).text_color(c.text_muted).child(
                            format!("背景遮罩不透明度　{:.0}％", c.background_mask.a * 100.0),
                        )),
                )
                .child(
                    panel(t, "控件尺寸")
                        .flex_1()
                        .gap(d.compact_gap)
                        .text_size(ty.label)
                        .line_height(ty.line_height)
                        .children(dimensions.into_iter().map(|(name, value)| {
                            div()
                                .flex()
                                .justify_between()
                                .items_center()
                                .child(name)
                                .child(
                                    div()
                                        .font_family(ty.mono_family)
                                        .text_color(c.text_muted)
                                        .child(format!("{} px", f32::from(value))),
                                )
                        })),
                ),
        )
        .child(
            panel(t, "动效时长")
                .gap(d.gap)
                .child(
                    div()
                        .flex()
                        .children(motion.into_iter().map(|(label, motion)| {
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .gap(d.compact_gap)
                                .child(
                                    div()
                                        .text_color(c.text_muted)
                                        .text_size(ty.caption)
                                        .child(label),
                                )
                                .child(
                                    div()
                                        .font_family(ty.mono_family)
                                        .font_weight(ty.bold)
                                        .child(format!("{} ms", motion.duration.as_millis())),
                                )
                        })),
                ),
        )
}
