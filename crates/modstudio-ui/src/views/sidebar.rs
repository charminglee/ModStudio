//! 统一墨黑半透明左侧边栏组件（完整对齐原版 `Sidebar.tsx` 布局、尺寸与角色 4 色呼吸边框特效）。
//!
//! 复用于三大主工作区：模组库（角色分类）、工作台（3 项工具）、设置（5 项分组）。

use std::sync::Arc;

use gpui_kit::component::StyledExt as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, ClickEvent, InteractiveElement as _, IntoElement, ParentElement as _, RenderImage,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div, img, px,
};

use crate::assets::svg_icon;
use crate::graphics::{CharacterWave, character_selection_overlay};
use crate::theme;

/// 侧栏单项图标来源。
#[derive(Clone)]
pub enum SidebarIcon {
    /// Lucide SVG 图标路径（例如 `"icons/blocks.svg"`）。
    Svg(&'static str),
    /// 角色圆形头像位图。
    Avatar(Arc<RenderImage>),
}

/// 侧栏行点击回调类型别名。
pub type SidebarClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// 侧栏渲染条目描述。
pub struct SidebarEntry {
    pub id: SharedString,
    pub label: SharedString,
    pub icon: SidebarIcon,
    pub count: Option<usize>,
    pub active: bool,
    /// 仅角色行携带 4 色调色盘；选中时渲染发光呼吸边框与点击波纹，而非朱红满底。
    pub palette: Option<[u32; 4]>,
    pub wave: Option<CharacterWave>,
    pub on_click: SidebarClickHandler,
}

/// 渲染原版统一墨黑左侧边栏（宽 `205px`、右边框 `3px solid #f3efe6`、`padding: 12px 10px`）。
pub fn render_sidebar(
    scroll_id: &'static str,
    items: Vec<SidebarEntry>,
    footer_items: Vec<SidebarEntry>,
    empty_message: Option<&'static str>,
    color_phase: f32,
) -> impl IntoElement + use<> {
    let has_items = !items.is_empty();
    let has_footer = !footer_items.is_empty();

    div()
        .w(px(205.0))
        .flex_shrink_0()
        .h_full()
        .flex()
        .flex_col()
        .px(px(10.0))
        .py(px(12.0))
        .bg(theme::surface_ink())
        .text_color(theme::paper())
        .border_r(px(3.0))
        .border_color(theme::paper())
        .child(
            div()
                .id(scroll_id)
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .children(
                    items
                        .into_iter()
                        .map(move |item| render_sidebar_row(item, color_phase)),
                )
                .when(!has_items, |col| {
                    col.when_some(empty_message, |c, msg| {
                        c.child(
                            div()
                                .px(px(12.0))
                                .py(px(20.0))
                                .text_size(px(14.0))
                                .text_color(theme::ink_muted())
                                .child(msg),
                        )
                    })
                }),
        )
        .when(has_footer, |nav| {
            nav.child(
                div()
                    .flex_shrink_0()
                    .mt(px(6.0))
                    .pt(px(6.0))
                    .flex()
                    .flex_col()
                    .children(
                        footer_items
                            .into_iter()
                            .map(move |item| render_sidebar_row(item, color_phase)),
                    ),
            )
        })
}

fn render_sidebar_row(entry: SidebarEntry, color_phase: f32) -> impl IntoElement + use<> {
    let is_character = entry.palette.is_some();
    let active = entry.active;
    let palette = entry.palette;
    let wave = entry.wave;
    let on_click = entry.on_click;

    let radius = if is_character { px(10.0) } else { px(6.0) };
    let normal_active_bg = if active && !is_character {
        theme::vermilion()
    } else {
        gpui_kit::transparent_black()
    };

    let icon_el = match entry.icon {
        SidebarIcon::Avatar(image) => div()
            .w(px(35.0))
            .h(px(35.0))
            .flex_shrink_0()
            .rounded_full()
            .overflow_hidden()
            .child(img(image).w(px(35.0)).h(px(35.0)))
            .into_any_element(),
        SidebarIcon::Svg(path) => div()
            .w(px(35.0))
            .h(px(35.0))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .child(svg_icon(path, 20.0, theme::paper()))
            .into_any_element(),
    };

    div()
        .id(entry.id)
        .relative()
        .h(px(48.0))
        .w_full()
        .flex_shrink_0()
        .px(px(8.0))
        .rounded(radius)
        .overflow_hidden()
        .cursor_pointer()
        .bg(normal_active_bg)
        .when(!active, |el| el.hover(|s| s.bg(theme::sidebar_hover())))
        .on_click(move |ev, window, cx| (on_click)(ev, window, cx))
        .when_some(palette.filter(|_| active), |el, pal| {
            el.child(character_selection_overlay(pal, color_phase, wave))
        })
        .child(
            div()
                .relative()
                .size_full()
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(icon_el)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(15.0))
                        .font_bold()
                        .text_color(theme::paper())
                        .child(entry.label),
                )
                .when_some(entry.count, |row, count| {
                    row.child(
                        div()
                            .pr(px(2.0))
                            .text_size(px(13.0))
                            .text_color(theme::paper())
                            .child(count.to_string()),
                    )
                }),
        )
}
