//! 统一墨黑半透明左侧边栏组件（完整对齐原版 `Sidebar.tsx` 布局、360ms 入场、240ms 选中高亮滑块与角色 4 色呼吸边框特效）。
//!
//! 复用于三大主工作区：模组库（角色分类）、工作台（3 项工具）、设置（5 项分组）。

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use gpui_kit::component::StyledExt as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Bounds, ClickEvent, InteractiveElement as _, IntoElement, ParentElement as _, Pixels,
    RenderImage, SharedString, StatefulInteractiveElement as _, Styled as _, Window, canvas, div,
    img, px,
};

use crate::assets::svg_icon;
use crate::graphics::{CharacterWave, character_selection_overlay};
use crate::motion::{NavHighlightState, clamp_opacity, sidebar_in_offset_x};
use crate::theme;

/// 侧栏单项图标来源。
#[derive(Clone)]
pub enum SidebarIcon {
    /// Lucide SVG 图标路径（例如 `"icons/blocks.svg"`）。
    Svg(&'static str),
    /// 角色圆形头像位图。
    Avatar(Arc<RenderImage>),
}

/// 侧栏行点击回调类型别名（附加点击点相对当前行的局部坐标，供角色涟漪从真实落点扩散）。
pub type SidebarClickHandler =
    Box<dyn Fn(&ClickEvent, (f32, f32), &mut Window, &mut App) + 'static>;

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

#[derive(Default)]
struct SidebarBoundsCollector {
    container: Option<Bounds<Pixels>>,
    scroll_viewport: Option<Bounds<Pixels>>,
    rows: HashMap<String, (Bounds<Pixels>, bool)>,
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

    fn local_click(&self, id: &str, event: &ClickEvent) -> (f32, f32) {
        if let Some(&(row, _)) = self.rows.get(id) {
            let pos = event.position();
            let lx = (f32::from(pos.x) - f32::from(row.origin.x))
                .clamp(0.0, f32::from(row.size.width).max(1.0));
            let ly = (f32::from(pos.y) - f32::from(row.origin.y))
                .clamp(0.0, f32::from(row.size.height).max(1.0));
            (lx, ly)
        } else {
            (92.0, 24.0)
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

/// 渲染原版统一墨黑左侧边栏（宽 `205px`、右边框 `3px solid #f3efe6`、`padding: 12px 10px`、360ms 侧栏入场与 240ms 选中滑块）。
#[allow(clippy::too_many_arguments)]
pub fn render_sidebar(
    scroll_id: &'static str,
    items: Vec<SidebarEntry>,
    footer_items: Vec<SidebarEntry>,
    empty_message: Option<&'static str>,
    color_phase: f32,
    enter_progress: f32,
    reduced_motion: bool,
    now: Instant,
    motion_state: &mut SidebarMotionState,
) -> impl IntoElement + use<> {
    let has_items = !items.is_empty();
    let has_footer = !footer_items.is_empty();

    let active_character = items
        .iter()
        .any(|item| item.active && item.palette.is_some());
    let active_plain_id = if active_character {
        None
    } else {
        items
            .iter()
            .chain(footer_items.iter())
            .find(|item| item.active && item.palette.is_none())
            .map(|item| item.id.to_string())
    };
    let highlight_rect =
        motion_state.sync_and_sample(active_plain_id.as_deref(), now, reduced_motion);
    let has_slider = highlight_rect.is_some();

    let bounds_container = Rc::clone(&motion_state.bounds);
    let bounds_scroll = Rc::clone(&motion_state.bounds);
    let bounds_items = Rc::clone(&motion_state.bounds);
    let bounds_footer = Rc::clone(&motion_state.bounds);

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

    div()
        .w(px(205.0))
        .flex_shrink_0()
        .h_full()
        .px(px(10.0))
        .py(px(12.0))
        .bg(theme::surface_ink())
        .text_color(theme::paper())
        .border_r(px(3.0))
        .border_color(theme::paper())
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
                        move |bounds: Bounds<Pixels>, _, _, _| {
                            bounds_container.borrow_mut().container = Some(bounds);
                        },
                    )
                    .absolute()
                    .inset_0(),
                )
                .when_some(highlight_rect, |wrap, (x, y, w, h)| {
                    wrap.child(
                        div()
                            .absolute()
                            .left(px(x))
                            .top(px(y))
                            .w(px(w))
                            .h(px(h))
                            .rounded(px(6.0))
                            .bg(theme::vermilion()),
                    )
                })
                .child(
                    div()
                        .id(scroll_id)
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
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
                        .children(items.into_iter().map(move |item| {
                            render_sidebar_row(
                                item,
                                color_phase,
                                reduced_motion,
                                has_slider,
                                true,
                                Rc::clone(&bounds_items),
                            )
                        }))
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
                            .children(footer_items.into_iter().map(move |item| {
                                render_sidebar_row(
                                    item,
                                    color_phase,
                                    reduced_motion,
                                    has_slider,
                                    false,
                                    Rc::clone(&bounds_footer),
                                )
                            })),
                    )
                }),
        )
}

fn render_sidebar_row(
    entry: SidebarEntry,
    color_phase: f32,
    reduced_motion: bool,
    has_slider: bool,
    in_scroll: bool,
    bounds_collector: Rc<RefCell<SidebarBoundsCollector>>,
) -> impl IntoElement + use<> {
    let is_character = entry.palette.is_some();
    let active = entry.active;
    let palette = entry.palette;
    let wave = entry.wave;
    let on_click = entry.on_click;
    let row_key = entry.id.to_string();
    let row_key_paint = row_key.clone();
    let collector_click = Rc::clone(&bounds_collector);

    let radius = if is_character { px(10.0) } else { px(6.0) };
    let normal_active_bg = if active && !is_character && !has_slider {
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
        .when(!reduced_motion, |el| el.active(|s| s.opacity(0.9)))
        .on_click(move |ev, window, cx| {
            let local = collector_click.borrow().local_click(&row_key, ev);
            (on_click)(ev, local, window, cx)
        })
        .child(
            canvas(
                |_, _, _| (),
                move |bounds: Bounds<Pixels>, _, _, _| {
                    bounds_collector
                        .borrow_mut()
                        .rows
                        .insert(row_key_paint.clone(), (bounds, in_scroll));
                },
            )
            .absolute()
            .inset_0(),
        )
        .when_some(palette.filter(|_| active), |el, pal| {
            el.child(character_selection_overlay(
                pal,
                color_phase,
                wave,
                reduced_motion,
            ))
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
