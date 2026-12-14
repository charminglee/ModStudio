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
    App, Bounds, ClickEvent, Context, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, Pixels, RenderImage, SharedString, StatefulInteractiveElement as _,
    Styled as _, Transformation, Window, canvas, div, img, px, size,
};

use crate::assets::svg_icon_transformed;
use crate::graphics::{CharacterWave, character_selection_overlay};
use crate::motion::{
    InteractionMotionBank, InteractionSample, NavHighlightState, clamp_opacity, sidebar_in_offset_x,
};
use crate::{ModStudioApp, theme};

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

/// 渲染原版统一墨黑左侧边栏（宽 `205px`、右边框 `3px solid #f3efe6`、`padding: 12px 10px`、360ms 侧栏入场、240ms 选中滑块与全套悬停位移动效）。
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
    interactions: &InteractionMotionBank,
    motion_state: &mut SidebarMotionState,
    cx: &mut Context<ModStudioApp>,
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

    let mut rendered_items = Vec::with_capacity(items.len());
    for item in items {
        let sample = interactions.sample(item.id.as_ref(), now, reduced_motion);
        rendered_items.push(render_sidebar_row(
            item,
            color_phase,
            reduced_motion,
            has_slider,
            true,
            sample,
            Rc::clone(&motion_state.bounds),
            cx,
        ));
    }
    let mut rendered_footer = Vec::with_capacity(footer_items.len());
    for item in footer_items {
        let sample = interactions.sample(item.id.as_ref(), now, reduced_motion);
        rendered_footer.push(render_sidebar_row(
            item,
            color_phase,
            reduced_motion,
            has_slider,
            false,
            sample,
            Rc::clone(&motion_state.bounds),
            cx,
        ));
    }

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

#[allow(clippy::too_many_arguments)]
fn render_sidebar_row(
    entry: SidebarEntry,
    color_phase: f32,
    reduced_motion: bool,
    has_slider: bool,
    in_scroll: bool,
    sample: InteractionSample,
    bounds_collector: Rc<RefCell<SidebarBoundsCollector>>,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<> {
    let is_character = entry.palette.is_some();
    let active = entry.active;
    let palette = entry.palette;
    let wave = entry.wave;
    let on_click = entry.on_click;
    let row_key = entry.id.to_string();
    let row_key_paint = row_key.clone();
    let row_key_hover = row_key.clone();
    let row_key_down = row_key.clone();
    let row_key_up = row_key.clone();
    let collector_click = Rc::clone(&bounds_collector);

    let radius = if is_character { px(10.0) } else { px(6.0) };
    let surface_bg = if active {
        if !is_character && !has_slider {
            theme::vermilion()
        } else {
            gpui_kit::transparent_black()
        }
    } else {
        theme::lerp_hsla(
            gpui_kit::transparent_black(),
            theme::sidebar_hover(),
            sample.hover_fast,
        )
    };

    let press_inset = sample.press_inset(reduced_motion);
    let press_scale = sample.press_scale(reduced_motion);
    let press_shift_y = if reduced_motion {
        0.0
    } else {
        sample.press * 0.6
    };
    // 原版 `.sidebar-row:hover .sidebar-label { translate: 3px 0; }`（240ms --motion-out）
    let label_shift_x = if reduced_motion {
        0.0
    } else {
        sample.hover_normal * 3.0
    };
    // 原版 `.sidebar-row:hover .sidebar-icon { scale: 1.05; }`（240ms --motion-settle）
    let icon_hover_scale = if reduced_motion {
        1.0
    } else {
        (1.0 + 0.05 * sample.hover_settle).clamp(0.98, 1.08)
    };
    let icon_total_scale = icon_hover_scale * press_scale;

    let icon_el = match entry.icon {
        SidebarIcon::Avatar(image) => {
            let img_size = 35.0 * icon_total_scale;
            div()
                .w(px(35.0))
                .h(px(35.0))
                .flex_shrink_0()
                .rounded_full()
                .overflow_hidden()
                .flex()
                .items_center()
                .justify_center()
                .child(img(image).w(px(img_size)).h(px(img_size)))
                .into_any_element()
        }
        SidebarIcon::Svg(path) => div()
            .w(px(35.0))
            .h(px(35.0))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .child(svg_icon_transformed(
                path,
                20.0,
                theme::paper(),
                Transformation::scale(size(icon_total_scale, icon_total_scale)),
            ))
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
        .on_hover(ModStudioApp::bind_hover(cx, row_key_hover))
        .on_mouse_down(
            MouseButton::Left,
            ModStudioApp::bind_press_down(cx, row_key_down),
        )
        .on_mouse_up(
            MouseButton::Left,
            ModStudioApp::bind_press_up(cx, row_key_up),
        )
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
        .child(
            div()
                .absolute()
                .inset(px(press_inset))
                .rounded(radius)
                .bg(surface_bg),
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
                .top(px(press_shift_y))
                .size_full()
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(icon_el)
                .child(
                    div()
                        .relative()
                        .left(px(label_shift_x))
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
