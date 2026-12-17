use super::code;

#[cfg(test)]
#[path = "../tests/stories/split.rs"]
mod tests;
use crate::app::Gallery;
use gpui::{Context, IntoElement, ParentElement as _, Pixels, Styled as _, div, px};
use modstudio_ui_kit::button::Button;
use modstudio_ui_kit::split::SplitPane;
use modstudio_ui_kit::theme::ResolvedTheme;

pub struct SplitStory {
    left: Pixels,
    upper: Pixels,
}

impl Default for SplitStory {
    fn default() -> Self {
        Self {
            left: px(180.0),
            upper: px(160.0),
        }
    }
}

impl SplitStory {
    pub fn render(&self, t: &ResolvedTheme, cx: &Context<Gallery>) -> impl IntoElement + use<> {
        let c = t.colors;
        let d = t.dimensions;
        let panel = |title: &'static str, detail: &'static str| {
            div()
                .size_full()
                .flex()
                .flex_col()
                .p(d.padding)
                .gap(d.gap)
                .bg(c.surface)
                .rounded(d.panel_radius)
                .border(d.border)
                .border_color(c.rule)
                .child(div().font_weight(t.typography.semibold).child(title))
                .child(
                    div()
                        .text_color(c.text_muted)
                        .text_size(t.typography.caption)
                        .child(detail),
                )
        };
        let right = SplitPane::vertical(
            "detail",
            panel("预览", "拖动横线调整高度，双击还原。"),
            panel("属性", "最小高度为 80 像素。"),
        )
        .first_size(self.upper)
        .reset_size(Self::default().upper)
        .minimums(px(96.0), px(80.0))
        .on_resize(cx.listener(|this, &height, _, cx| {
            this.split.upper = height;
            cx.notify();
        }));
        let main = SplitPane::horizontal(
            "workspace",
            panel("目录", "拖动右边缘调整宽度，双击还原。"),
            right,
        )
        .minimums(px(120.0), px(220.0))
        .first_size(self.left)
        .first_max(px(320.0))
        .edge_divider()
        .reset_size(Self::default().left)
        .on_resize(cx.listener(|this, &width, _, cx| {
            this.split.left = width;
            cx.notify();
        }));
        let left = f32::from(self.left);
        let upper = f32::from(self.upper);
        let sample = format!(
            r#"let right = SplitPane::vertical("detail", preview, properties)
    .first_size(px({upper:.1})).minimums(px(96.0), px(80.0))
    .reset_size(px(160.0))
    .on_resize(cx.listener(|this, &height, _, cx| {{
        this.split.upper = height;
        cx.notify();
    }}));
SplitPane::horizontal("workspace", tree, right)
    .first_size(px({left:.1})).minimums(px(120.0), px(220.0))
    .first_max(px(320.0)).edge_divider().reset_size(px(180.0))
    .on_resize(cx.listener(|this, &width, _, cx| {{
        this.split.left = width;
        cx.notify();
    }}));"#
        );
        div()
            .flex()
            .flex_col()
            .gap(d.gap * 2.0)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_color(c.text_muted)
                            .child(format!("目录宽度　{left:.0} px　　预览高度　{upper:.0} px")),
                    )
                    .child(
                        Button::new("reset-split")
                            .label("恢复默认布局")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.split = Self::default();
                                cx.notify();
                            })),
                    ),
            )
            .child(div().h(px(294.0)).w_full().child(main))
            .child(code(t, sample))
    }
}
