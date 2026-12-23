use gpui::prelude::FluentBuilder as _;
use gpui::{Context, IntoElement, ParentElement as _, Styled as _, div, px};
use modstudio_ui_kit::button::{Button, ButtonSize, ButtonVariant};
use modstudio_ui_kit::theme::ResolvedTheme;

#[cfg(test)]
#[path = "../tests/stories/button.rs"]
mod tests;

use super::{code, panel};
use crate::app::Gallery;

const VARIANTS: [(ButtonVariant, &str); 4] = [
    (ButtonVariant::Primary, "主要"),
    (ButtonVariant::Secondary, "次要"),
    (ButtonVariant::Danger, "危险"),
    (ButtonVariant::Inverse, "深底"),
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum State {
    #[default]
    Ready,
    Disabled,
    Loading,
    Refreshing,
}

#[derive(Default)]
pub struct ButtonStory {
    variant: ButtonVariant,
    size: ButtonSize,
    state: State,
    clicks: usize,
    matrix_collapsed: bool,
}

impl ButtonStory {
    pub fn render(&self, t: &ResolvedTheme, cx: &Context<Gallery>) -> impl IntoElement + use<> {
        let choices = div().flex().flex_wrap().gap(t.dimensions.gap).children(
            VARIANTS
                .into_iter()
                .enumerate()
                .map(|(i, (variant, label))| {
                    Button::new(("variant", i))
                        .label(label)
                        .size(ButtonSize::Small)
                        .toggled(variant == self.variant)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.button.variant = variant;
                            cx.notify();
                        }))
                }),
        );
        let sizes = div().flex().gap(t.dimensions.gap).children(
            [(ButtonSize::Small, "小"), (ButtonSize::Medium, "中")]
                .into_iter()
                .enumerate()
                .map(|(i, (size, label))| {
                    Button::new(("size", i))
                        .label(label)
                        .size(ButtonSize::Small)
                        .toggled(size == self.size)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.button.size = size;
                            cx.notify();
                        }))
                }),
        );
        let states = div().flex().gap(t.dimensions.gap).children(
            [
                (State::Ready, "常规"),
                (State::Disabled, "禁用"),
                (State::Loading, "加载"),
                (State::Refreshing, "旋转"),
            ]
            .into_iter()
            .enumerate()
            .map(|(i, (state, label))| {
                Button::new(("state", i))
                    .label(label)
                    .size(ButtonSize::Small)
                    .toggled(state == self.state)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.button.state = state;
                        cx.notify();
                    }))
            }),
        );
        let disabled = self.state == State::Disabled;
        let loading = self.state == State::Loading;
        let spinning = self.state == State::Refreshing;
        let preview = Button::new("apply")
            .label("应用更改")
            .icon("icons/refresh-cw.svg")
            .spin_icon(spinning)
            .variant(self.variant)
            .size(self.size)
            .disabled(disabled)
            .loading(loading)
            .on_click(cx.listener(|this, _, _, cx| {
                this.button.clicks += 1;
                cx.notify();
            }));
        let source = format!(
            r#"Button::new("apply")
    .label("应用更改")
    .icon("icons/refresh-cw.svg")
    .spin_icon({spinning})
    .variant(ButtonVariant::{:?})
    .size(ButtonSize::{:?})
    .disabled({disabled})
    .loading({loading})"#,
            self.variant, self.size
        );
        div()
            .flex()
            .flex_col()
            .gap(px(20.0))
            .child(
                panel(t, "属性").child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(20.0))
                        .child(choices)
                        .child(sizes)
                        .child(states)
                        .child(
                            Button::new("toggle-matrix")
                                .disclosure("按钮状态矩阵", !self.matrix_collapsed)
                                .icon(if self.matrix_collapsed {
                                    "icons/chevron-down.svg"
                                } else {
                                    "icons/chevron-up.svg"
                                })
                                .label(if self.matrix_collapsed {
                                    "展开矩阵"
                                } else {
                                    "收起矩阵"
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.button.matrix_collapsed = !this.button.matrix_collapsed;
                                    cx.notify();
                                })),
                        ),
                ),
            )
            .child(
                div()
                    .flex()
                    .gap(px(20.0))
                    .child(
                        panel(t, "交互预览")
                            .flex_1()
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .when(self.variant == ButtonVariant::Inverse, |row| {
                                        row.bg(t.colors.inverse_header)
                                            .rounded(t.dimensions.control_radius)
                                            .py(t.dimensions.gap)
                                    })
                                    .child(preview),
                            )
                            .child(
                                div()
                                    .text_color(t.colors.text_muted)
                                    .child(format!("已触发 {} 次", self.clicks)),
                            ),
                    )
                    .child(code(t, source).flex_1()),
            )
            .children((!self.matrix_collapsed).then(|| {
                panel(t, "状态矩阵").children(VARIANTS.into_iter().enumerate().map(
                    |(i, (variant, label))| {
                        div()
                            .flex()
                            .items_center()
                            .gap(t.dimensions.padding)
                            .when(variant == ButtonVariant::Inverse, |row| {
                                row.bg(t.colors.inverse_header)
                                    .text_color(t.colors.inverse_heading)
                                    .rounded(t.dimensions.control_radius)
                                    .py(t.dimensions.gap)
                            })
                            .child(div().w(px(64.0)).pl(t.dimensions.gap).child(label))
                            .child(
                                Button::new(("regular", i))
                                    .label("常规")
                                    .variant(variant)
                                    .size(self.size),
                            )
                            .child(
                                Button::new(("disabled", i))
                                    .label("禁用")
                                    .variant(variant)
                                    .size(self.size)
                                    .disabled(true),
                            )
                            .child(
                                Button::new(("loading", i))
                                    .label("加载")
                                    .variant(variant)
                                    .size(self.size)
                                    .loading(true),
                            )
                    },
                ))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(t.dimensions.padding)
                        .child(div().w(px(64.0)).pl(t.dimensions.gap).child("开关"))
                        .child(
                            Button::new("toggle-off")
                                .label("关闭")
                                .size(self.size)
                                .toggled(false),
                        )
                        .child(
                            Button::new("toggle-on")
                                .label("开启")
                                .size(self.size)
                                .toggled(true),
                        )
                        .child(
                            Button::new("toggle-disabled")
                                .label("禁用")
                                .size(self.size)
                                .toggled(true)
                                .disabled(true),
                        )
                        .child(
                            Button::new("toggle-loading")
                                .label("加载")
                                .size(self.size)
                                .toggled(true)
                                .loading(true),
                        ),
                )
            }))
    }
}
