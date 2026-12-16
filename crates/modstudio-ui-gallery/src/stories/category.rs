use std::time::Instant;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, div, px,
};
use modstudio_ui_kit::category::Ripple;
use modstudio_ui_kit::navigation::NavigationItem;
use modstudio_ui_kit::theme::ResolvedTheme;
use modstudio_ui_kit::tokens::CategoryPaint;

use super::{code, panel};
use crate::app::Gallery;

#[derive(Default)]
pub struct CategoryStory {
    selected: usize,
    ripple: Option<Ripple>,
    name: Option<&'static str>,
}

impl CategoryStory {
    pub fn render(&self, t: &ResolvedTheme, cx: &Context<Gallery>) -> impl IntoElement + use<> {
        let c = t.colors;
        let d = t.dimensions;
        let cycle = t
            .categories()
            .find(|(key, _)| Some(*key) == self.name)
            .or_else(|| t.categories().next());
        let items = [
            ("标准样式", None),
            ("静态色", Some(CategoryPaint::Static(c.warning))),
            (
                "渐变色",
                Some(CategoryPaint::Gradient(c.highlight, c.accent)),
            ),
            ("循环色", cycle.map(|(_, paint)| paint)),
        ];
        let examples = [
            r#"NavigationItem::new("standard", "标准样式").selected(true);"#,
            "let paint = CategoryPaint::Static(colors.warning);",
            "let paint = CategoryPaint::Gradient(\n    colors.highlight, colors.accent,\n);",
            "",
        ];
        let sample = match self.selected {
            0 => examples[0].to_owned(),
            3 => format!(
                "if let Some(paint) = theme.category(\"{}\") {{\n    let item = NavigationItem::new(\"preview\", \"分类\")\n        .selected(true).category(paint, None);\n}}",
                cycle.map_or("", |(name, _)| name)
            ),
            i => format!(
                "{}\nlet item = NavigationItem::new(\"preview\", \"分类\")\n        .selected(true).category(paint, None);",
                examples[i]
            ),
        };
        let buttons = items.into_iter().enumerate().map(|(idx, (label, paint))| {
            let item = NavigationItem::new(format!("paint-{idx}"), label)
                .selected(self.selected == idx)
                .when_some(paint, |el, paint| el.category(paint, self.ripple))
                .on_select(cx.listener(move |this, &origin, _, cx| {
                    this.category.selected = idx;
                    this.category.ripple = paint.map(|_| Ripple {
                        origin,
                        start: Instant::now(),
                    });
                    cx.notify();
                }));
            div().flex_1().min_w_0().child(item)
        });
        let palettes = t.categories().enumerate().map(|(i, (name, paint))| {
            let active =
                self.selected == 3 && self.name.or(cycle.map(|(key, _)| key)) == Some(name);
            div()
                .id(("palette", i))
                .w(px(138.0))
                .px(d.gap)
                .h(d.control_height)
                .rounded(d.control_radius)
                .cursor_pointer()
                .focusable()
                .tab_stop(true)
                .flex()
                .items_center()
                .justify_between()
                .gap(d.gap)
                .hover(|s| s.bg(c.muted))
                .focus_visible(|s| s.border_1().border_color(c.focus))
                .when(active, |el| el.bg(c.highlight))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.category.selected = 3;
                    this.category.name = Some(name);
                    this.category.ripple = None;
                    cx.notify();
                }))
                .child(div().text_size(t.typography.caption).child(name))
                .child(div().flex().gap(px(2.0)).children((0..4).map(|idx| {
                    div()
                        .size(px(12.0))
                        .rounded_full()
                        .bg(paint.stops(idx as f32 * 0.25)[0])
                })))
        });
        div()
            .flex()
            .flex_col()
            .gap(px(20.0))
            .child(
                div()
                    .bg(c.inverse)
                    .text_color(c.canvas)
                    .rounded(d.panel_radius)
                    .p(d.padding)
                    .flex()
                    .gap(d.gap)
                    .children(buttons),
            )
            .child(
                panel(t, "主题分类配色")
                    .child(div().flex().flex_wrap().gap(d.gap).children(palettes)),
            )
            .child(code(t, sample))
    }
}
