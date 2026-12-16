//! 统一墨黑半透明左侧边栏组件（完整对齐原版 `Sidebar.tsx` 布局、360ms 入场、240ms 选中高亮滑块与角色 4 色呼吸边框特效）。
//!
//! 复用于三大主工作区：模组库（角色分类）、工作台（3 项工具）、设置（5 项分组）。

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Instant;

use crate::motion::{NavHighlightState, clamp_opacity, sidebar_in_offset_x};
use crate::{ModStudioApp, theme};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Bounds, Context, InteractiveElement as _, IntoElement, ParentElement as _, Pixels,
    StatefulInteractiveElement as _, Styled as _, canvas, div, px,
};
use modstudio_ui_kit::navigation::NavigationItem;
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
            highlight: NavHighlightState::new(),
        }
    }

    pub fn advance(&mut self, now: Instant, reduced_motion: bool) -> bool {
        self.highlight.advance(now, reduced_motion)
    }

    pub fn is_active(&self, now: Instant, reduced_motion: bool) -> bool {
        self.highlight.is_active(now, reduced_motion)
    }

    fn sync_and_sample(
        &mut self,
        active_plain_id: Option<&str>,
        now: Instant,
        reduced_motion: bool,
    ) -> Option<(f32, f32, f32, f32)> {
        let rect = active_plain_id.and_then(|id| self.bounds.borrow().relative_rect(id));
        self.highlight
            .sync_target(active_plain_id, rect, now, reduced_motion);
        self.highlight.sample(now, reduced_motion)
    }
}

/// 渲染原版统一墨黑左侧边栏（宽 `205px`、右边框 `3px solid #f3efe6`、`padding: 12px 10px`、360ms 侧栏入场、240ms 选中滑块与全套悬停位移动效）。
#[allow(clippy::too_many_arguments)]
pub fn render_sidebar(
    scroll_id: &'static str,
    items: Vec<NavigationItem>,
    footer_items: Vec<NavigationItem>,
    empty_message: Option<&'static str>,
    enter_progress: f32,
    reduced_motion: bool,
    now: Instant,
    motion_state: &mut SidebarMotionState,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<> {
    let has_items = !items.is_empty();
    let has_footer = !footer_items.is_empty();

    let active_plain_id = items
        .iter()
        .chain(footer_items.iter())
        .find_map(NavigationItem::standard_selection);
    let highlight_rect = motion_state.sync_and_sample(active_plain_id, now, reduced_motion);
    let has_slider = highlight_rect.is_some();

    let bounds_container = Rc::clone(&motion_state.bounds);
    let bounds_scroll = Rc::clone(&motion_state.bounds);

    let enter_alpha = if reduced_motion {
        1.0
    } else {
        clamp_opacity(enter_progress)
    };
    let enter_offset_x = if reduced_motion {
        0.0
    } else {
        sidebar_in_offset_x(enter_progress)
    };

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
    let colors = ThemeManager::current(cx).colors;
    div()
        .w(px(205.0))
        .flex_shrink_0()
        .h_full()
        .px(px(10.0))
        .py(px(12.0))
        .bg(colors.inverse.opacity(0.65))
        .text_color(colors.canvas)
        .border_r(px(3.0))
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
                            if let Some(rect) = highlight_rect {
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
                            .children(rendered_footer),
                    )
                }),
        )
}
