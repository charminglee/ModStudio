//! 统一墨黑半透明左侧边栏组件（完整对齐原版 `Sidebar.tsx` 布局、360ms 入场、240ms 选中高亮滑块与角色 4 色呼吸边框特效）。
//!
//! 复用于三大主工作区：模组库（角色分类）、工作台（3 项工具）、设置（4 个分区）。

use modstudio_core::config::SplitLayout;
use modstudio_core::window_state::MIN_WINDOW_WIDTH;
use nyui::components::{NavList, NavigationItem, SplitPane, Surface};
use nyui::gpui::prelude::FluentBuilder as _;
use nyui::gpui::{
    Context,
    EventEmitter,
    InteractiveElement as _,
    IntoElement,
    ParentElement as _,
    StatefulInteractiveElement as _,
    Styled as _,
    div,
    px,
};

use super::Session;
use crate::motion::{content_in_offset_y, fade};

pub(crate) struct SidebarResize(pub u16);

pub(crate) fn sidebar_layout<T: EventEmitter<SidebarResize>+'static>(
    id: &'static str,
    sidebar: impl IntoElement,
    content: impl IntoElement,
    cx: &Context<T>,
) -> SplitPane {
    let default = f32::from(SplitLayout::default().sidebar_width);
    let width = Session::config(cx).split_layout.sidebar_width;
    SplitPane::horizontal(id, sidebar, content)
        .first_size(px(f32::from(width)))
        .minimums(px(f32::from(SplitLayout::SIDEBAR_MIN)), px(MIN_WINDOW_WIDTH - default))
        .first_max(px(f32::from(SplitLayout::SIDEBAR_MAX)))
        .edge_divider()
        .reset_size(px(default))
        .on_resize(cx.listener(move |_, &size, _, cx| {
            let next = f32::from(size).round() as u16;
            if next != width {
                cx.emit(SidebarResize(next));
            }
        }))
}

pub fn render_sidebar(
    scroll_id: &'static str,
    items: Vec<NavigationItem>,
    footer_items: Vec<NavigationItem>,
    empty_message: Option<&'static str>,
    enter_progress: f32,
    cx: &nyui::gpui::App,
) -> impl IntoElement+use<> {
    let theme = &crate::themes::current(cx);
    let ty = theme.typography;
    let d = theme.dimensions;
    let has_items = !items.is_empty();
    let has_footer = !footer_items.is_empty();

    let inverse = |item: NavigationItem| {
        item.surface(Surface::Inverse)
            .icon_size(d.navigation_icon)
            .label_style(ty.emphasis, ty.bold)
    };
    let enter_alpha = fade(enter_progress);
    let enter_offset_x = -content_in_offset_y(enter_progress);
    let colors = theme.colors;
    div()
        .debug_selector(|| "sidebar".into())
        .w_full()
        .flex_shrink_0()
        .h_full()
        .px(d.control_gap)
        .py(d.block_gap)
        .bg(colors.inverse_surface)
        .font_family(ty.family)
        .text_color(colors.canvas)
        .border_r(d.border * 3.)
        .border_color(colors.canvas)
        .flex()
        .flex_col()
        .child(
            div()
                .relative()
                .left(px(enter_offset_x))
                .opacity(enter_alpha)
                .flex_1()
                .min_h_0()
                .w_full()
                .flex()
                .flex_col()
                .child(
                    div()
                        .id(scroll_id)
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .child(NavList::new("sidebar-navigation").items(items.into_iter().map(inverse)))
                        .when(!has_items, |col| {
                            col.when_some(empty_message, |c, msg| {
                                c.child(
                                    div()
                                        .px(d.block_gap)
                                        .py(px(20.0))
                                        .text_size(ty.body)
                                        .text_color(colors.inverse_text_muted)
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
                            .child(NavList::new("sidebar-footer").items(footer_items.into_iter().map(inverse))),
                    )
                }),
        )
}
