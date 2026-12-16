use gpui::{ClickEvent, canvas};
use std::{cell::Cell, rc::Rc, time::Instant};

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, div, point, px,
};
use modstudio_ui_kit::category::{CategoryEffect, Ripple};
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
            "标准样式沿用主题选中底色，不添加特效。",
            "let paint = CategoryPaint::Static(colors.warning);",
            "let paint = CategoryPaint::Gradient(\n    colors.highlight, colors.accent,\n);",
            "",
        ];
        let sample = match self.selected {
            0 => examples[0].to_owned(),
            3 => format!(
                "if let Some(paint) = theme.category(\"{}\") {{\n    let effect = CategoryEffect::new(paint);\n}}",
                cycle.map_or("", |(name, _)| name)
            ),
            i => format!("{}\nlet effect = CategoryEffect::new(paint);", examples[i]),
        };
        let buttons = items.into_iter().enumerate().map(|(idx, (label, paint))| {
            let active = self.selected == idx;
            let origin = Rc::new(Cell::new(point(px(0.0), px(0.0))));
            let capture = origin.clone();
            div()
                .id(("paint", idx))
                .debug_selector(|| format!("paint-{idx}"))
                .flex()
                .items_center()
                .justify_center()
                .flex_1()
                .h(px(48.0))
                .focusable()
                .tab_stop(true)
                .cursor_pointer()
                .relative()
                .overflow_hidden()
                .rounded(d.panel_radius)
                .focus_visible(|style| style.border_1().border_color(c.canvas))
                .when(active && paint.is_none(), |el| el.bg(c.accent))
                .when(!active, |el| el.hover(|s| s.bg(c.surface.opacity(0.1))))
                .when_some(paint.filter(|_| active), |el, paint| {
                    el.child(CategoryEffect::new(paint).ripple(self.ripple))
                })
                .child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, _, _, _| capture.set(bounds.origin),
                    )
                    .absolute()
                    .inset_0(),
                )
                .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                    this.category.selected = idx;
                    this.category.ripple = paint.map(|_| Ripple {
                        origin: match ev {
                            ClickEvent::Keyboard(key) => key.bounds.center(),
                            _ => ev.position(),
                        } - origin.get(),
                        start: Instant::now(),
                    });
                    cx.notify();
                }))
                .child(div().relative().child(label))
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
