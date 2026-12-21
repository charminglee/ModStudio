//! 统一墨黑半透明左侧边栏组件（完整对齐原版 `Sidebar.tsx` 布局、360ms 入场、240ms 选中高亮滑块与角色 4 色呼吸边框特效）。
//!
//! 复用于三大主工作区：模组库（角色分类）、工作台（3 项工具）、设置（4 个分区）。

use super::Session;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Instant;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Bounds, Context, EventEmitter, InteractiveElement as _, IntoElement, ParentElement as _,
    Pixels, StatefulInteractiveElement as _, Styled as _, canvas, div, px,
};
use modstudio_core::config::SplitLayout;
use modstudio_core::window_state::MIN_WINDOW_WIDTH;
use modstudio_ui_kit::motion::{NavHighlightState, content_in_offset_y, fade};
use modstudio_ui_kit::navigation::NavigationItem;
use modstudio_ui_kit::split::SplitPane;
use modstudio_ui_kit::theme::ThemeManager;

#[derive(Default)]
struct SidebarBoundsCollector {
    container: Option<Bounds<Pixels>>,
    scroll_viewport: Option<Bounds<Pixels>>,
    rows: HashMap<gpui_kit::SharedString, (Bounds<Pixels>, bool)>,
}

impl SidebarBoundsCollector {
    fn relative_rect(&self, id: &str) -> Option<(f32, f32, f32, f32)> {
        let base = self.container?;
        let &(row, in_scroll) = self.rows.get(id)?;
        let bx = f32::from(base.origin.x);
        let by = f32::from(base.origin.y);
        let x = f32::from(row.origin.x) - bx;
        let mut top = f32::from(row.origin.y) - by;
        let mut bottom = top + f32::from(row.size.height);
        if in_scroll && let Some(vp) = self.scroll_viewport {
            let vp_top = f32::from(vp.origin.y) - by;
            let vp_bottom = vp_top + f32::from(vp.size.height);
            top = top.clamp(vp_top, vp_bottom);
            bottom = bottom.clamp(vp_top, vp_bottom);
        }
        let w = f32::from(row.size.width);
        let h = (bottom - top).max(0.0);
        if w > 0.5 && h > 0.5 {
            Some((x, top, w, h))
        } else {
            None
        }
    }
}

/// 侧栏朱红选中高亮滑块状态（跨帧记录每个普通侧栏项的真实位置并做 240ms 平滑滑动）。
pub struct SidebarMotionState {
    bounds: Rc<RefCell<SidebarBoundsCollector>>,
    highlight: NavHighlightState,
}

impl Default for SidebarMotionState {
    fn default() -> Self {
        Self::new()
    }
}

impl SidebarMotionState {
    pub fn new() -> Self {
        Self {
            bounds: Rc::new(RefCell::new(SidebarBoundsCollector::default())),
            highlight: NavHighlightState::default(),
        }
    }

    pub fn advance(&mut self, now: Instant) -> bool {
        self.highlight.advance(now)
    }

    pub fn is_active(&self, now: Instant) -> bool {
        self.highlight.is_active(now)
    }

    fn sync_and_sample(
        &mut self,
        active_plain_id: Option<&str>,
        now: Instant,
        motion: modstudio_ui_kit::motion::Motion,
    ) -> Option<(f32, f32, f32, f32)> {
        let rect = active_plain_id.and_then(|id| self.bounds.borrow().relative_rect(id));
        self.highlight
            .sync_target(active_plain_id, rect, motion, now);
        self.highlight.sample(now)
    }
}

pub(crate) struct SidebarResize(pub u16);

pub(crate) fn sidebar_layout<T: EventEmitter<SidebarResize> + 'static>(
    id: &'static str,
    sidebar: impl IntoElement,
    content: impl IntoElement,
    cx: &Context<T>,
) -> SplitPane {
    let default = f32::from(SplitLayout::default().sidebar_width);
    let width = Session::config(cx).split_layout.sidebar_width;
    SplitPane::horizontal(id, sidebar, content)
        .first_size(px(f32::from(width)))
        .minimums(
            px(f32::from(SplitLayout::SIDEBAR_MIN)),
            px(MIN_WINDOW_WIDTH - default),
        )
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

#[allow(clippy::too_many_arguments)]
pub fn render_sidebar<T: 'static>(
    scroll_id: &'static str,
    items: Vec<NavigationItem>,
    footer_items: Vec<NavigationItem>,
    empty_message: Option<&'static str>,
    enter_progress: f32,
    now: Instant,
    motion_state: &mut SidebarMotionState,
    cx: &mut Context<T>,
) -> impl IntoElement + use<T> {
    let theme = ThemeManager::current(cx);
    let ty = theme.typography;
    let d = theme.dimensions;
    let has_items = !items.is_empty();
    let has_footer = !footer_items.is_empty();

    let active_plain_id = items
        .iter()
        .chain(footer_items.iter())
        .find_map(NavigationItem::standard_selection);
    let highlight_rect =
        motion_state.sync_and_sample(active_plain_id, now, ThemeManager::current(cx).motion.slide);
    let has_slider = highlight_rect.is_some();

    let bounds_container = Rc::clone(&motion_state.bounds);
    let bounds_scroll = Rc::clone(&motion_state.bounds);

    let enter_alpha = fade(enter_progress);
    let enter_offset_x = -content_in_offset_y(enter_progress);

    let row = |item: NavigationItem, in_scroll| {
        let collector = motion_state.bounds.clone();
        item.external_highlight(has_slider)
            .on_bounds(move |id, bounds| {
                collector
                    .borrow_mut()
                    .rows
                    .insert(id.clone(), (bounds, in_scroll));
            })
    };
    let rendered_items = items.into_iter().map(|item| row(item, true));
    let rendered_footer = footer_items.into_iter().map(|item| row(item, false));
    let colors = theme.colors;
    div()
        .debug_selector(|| "sidebar".into())
        .w_full()
        .flex_shrink_0()
        .h_full()
        .px(d.control_gap)
        .py(d.block_gap)
        .bg(colors.inverse_surface)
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
                    canvas(
                        |_, _, _| (),
                        move |bounds: Bounds<Pixels>, _, window, _| {
                            bounds_container.borrow_mut().container = Some(bounds);
                            if let Some((x, y, _, height)) = highlight_rect {
                                let rect = (x, y, f32::from(bounds.size.width), height);
                                crate::graphics::paint_nav_highlight(
                                    window,
                                    bounds,
                                    rect,
                                    colors.accent,
                                );
                            }
                        },
                    )
                    .absolute()
                    .inset_0(),
                )
                .child(
                    div()
                        .id(scroll_id)
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .on_scroll(cx.listener(|_, _, _, cx| {
                            cx.notify();
                        }))
                        .flex()
                        .flex_col()
                        .child(
                            canvas(
                                |_, _, _| (),
                                move |bounds: Bounds<Pixels>, _, _, _| {
                                    bounds_scroll.borrow_mut().scroll_viewport = Some(bounds);
                                },
                            )
                            .absolute()
                            .inset_0(),
                        )
                        .children(rendered_items)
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
                            .children(rendered_footer),
                    )
                }),
        )
}
