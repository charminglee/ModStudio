//! 运行日志页面（严格对齐原版 `LogView` 布局、暗墨日志表、级别配色、360ms 页面入场与筛选缓存）。

use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::component::StyledExt as _;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::{
    AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, ListAlignment,
    ListState, MouseButton, ParentElement as _, StatefulInteractiveElement as _, Styled as _,
    Window, div, list, px, rgb,
};
use modstudio_core::logger::{AppLogger, LogEntry, LogLevel};

use crate::assets::{spinning_icon, svg_icon};
use crate::motion::{
    MOTION_NORMAL, MotionCurve, OneShotTransition, clamp_opacity, content_in_offset_y,
};
use crate::{ModStudioApp, theme};

const LOG_REFRESH_SPIN: Duration = Duration::from_millis(450);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogFilter {
    All,
    Debug,
    Info,
    Warning,
    Error,
}

impl LogFilter {
    fn label(self) -> &'static str {
        match self {
            Self::All => "全部级别",
            Self::Debug => "DEBUG",
            Self::Info => "INFO",
            Self::Warning => "WARN",
            Self::Error => "ERROR",
        }
    }

    fn next(self) -> Self {
        match self {
            Self::All => Self::Debug,
            Self::Debug => Self::Info,
            Self::Info => Self::Warning,
            Self::Warning => Self::Error,
            Self::Error => Self::All,
        }
    }
}

pub struct LogViewState {
    pub filter: LogFilter,
    pub follow: bool,
    pub search_input: Entity<InputState>,
    pub entries: Vec<LogEntry>,
    data_epoch: u64,
    cached_epoch: u64,
    cached_filter: LogFilter,
    cached_query: String,
    cached_visible: Rc<[LogEntry]>,
    list_state: ListState,
    cache_valid: bool,
    was_empty: bool,
    empty_enter: OneShotTransition,
    refresh_spin_until: Option<Instant>,
}

impl LogViewState {
    pub fn new(window: &mut Window, cx: &mut Context<ModStudioApp>) -> Self {
        let search_input = cx.new(|cx| InputState::new(window, cx).placeholder("查找日志"));
        Self {
            filter: LogFilter::All,
            follow: true,
            search_input,
            entries: AppLogger::global().snapshot(),
            data_epoch: 1,
            cached_epoch: 0,
            cached_filter: LogFilter::All,
            cached_query: String::new(),
            cached_visible: Rc::default(),
            list_state: ListState::new(0, ListAlignment::Top, px(80.0)),
            cache_valid: false,
            was_empty: false,
            empty_enter: OneShotTransition::start(
                Instant::now(),
                MOTION_NORMAL,
                MotionCurve::MotionOut,
            ),
            refresh_spin_until: None,
        }
    }

    pub fn push(&mut self, entry: LogEntry) {
        if self.entries.len() >= 4000 {
            self.entries.remove(0);
        }
        self.entries.push(entry);
        self.data_epoch = self.data_epoch.wrapping_add(1);
        self.cache_valid = false;
    }

    pub fn invalidate_cache(&mut self) {
        self.data_epoch = self.data_epoch.wrapping_add(1);
        self.cache_valid = false;
    }

    pub fn trigger_refresh_spin(&mut self, now: Instant, reduced_motion: bool) {
        if !reduced_motion {
            self.refresh_spin_until = Some(now + LOG_REFRESH_SPIN);
        }
    }

    pub fn is_refresh_spinning(&self, now: Instant, reduced_motion: bool) -> bool {
        !reduced_motion && self.refresh_spin_until.is_some_and(|u| now < u)
    }

    pub fn advance_motion(&mut self, now: Instant, reduced_motion: bool) -> bool {
        let mut active = self.empty_enter.advance(now, reduced_motion);
        if let Some(until) = self.refresh_spin_until {
            if reduced_motion || now >= until {
                self.refresh_spin_until = None;
            } else {
                active = true;
            }
        }
        active
    }

    fn ensure_visible_cache(&mut self, query: &str, now: Instant, reduced_motion: bool) {
        if self.cache_valid
            && self.cached_epoch == self.data_epoch
            && self.cached_filter == self.filter
            && self.cached_query == query
        {
            return;
        }
        let filter = self.filter;
        self.cached_visible = self
            .entries
            .iter()
            .filter(|entry| {
                let level_ok = match filter {
                    LogFilter::All => true,
                    LogFilter::Debug => entry.level == LogLevel::Debug,
                    LogFilter::Info => entry.level == LogLevel::Info,
                    LogFilter::Warning => entry.level == LogLevel::Warning,
                    LogFilter::Error => entry.level == LogLevel::Error,
                };
                level_ok && (query.is_empty() || entry.message.to_ascii_lowercase().contains(query))
            })
            .rev()
            .take(500)
            .cloned()
            .collect();
        let offset = self.list_state.logical_scroll_top();
        self.list_state.reset(self.cached_visible.len());
        if self.cached_filter == filter
            && self.cached_query == query
            && offset.item_ix < self.cached_visible.len()
        {
            self.list_state.scroll_to(offset);
        }
        let now_empty = self.cached_visible.is_empty();
        if now_empty && !self.was_empty && !reduced_motion {
            self.empty_enter = OneShotTransition::start(now, MOTION_NORMAL, MotionCurve::MotionOut);
        }
        self.was_empty = now_empty;
        self.cached_epoch = self.data_epoch;
        self.cached_filter = filter;
        self.cached_query = query.to_string();
        self.cache_valid = true;
    }
}

pub fn render_logs_view(
    app: &mut ModStudioApp,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<> {
    let now = app.frame_now;
    let reduced = app.reduced_motion;
    let page_p = app.page_enter_progress();
    let page_alpha = clamp_opacity(page_p);
    let page_offset_y = if reduced {
        0.0
    } else {
        content_in_offset_y(page_p)
    };

    let filter = app.log_state.filter;
    let follow = app.log_state.follow;
    let query = app
        .log_state
        .search_input
        .read(cx)
        .value()
        .trim()
        .to_ascii_lowercase();
    app.log_state.ensure_visible_cache(&query, now, reduced);

    // 原版搜索栏：带放大镜图标，宽 320px，高 36px，米白圆角底，聚焦 140ms 朱红边框高亮
    let search_border = theme::lerp_hsla(
        theme::border_control(),
        theme::vermilion(),
        app.interaction_sample("input-log-search").hover_fast,
    );
    let search_box = div()
        .w(px(320.0))
        .h(px(36.0))
        .px(px(10.0))
        .rounded(px(6.0))
        .bg(theme::cream())
        .border_1()
        .border_color(search_border)
        .flex()
        .items_center()
        .gap(px(6.0))
        .child(svg_icon("icons/search.svg", 15.0, theme::muted_ink()))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(Input::new(&app.log_state.search_input).appearance(false)),
        );

    let level_s = app.interaction_sample("log-level-cycle");
    let level_select = div()
        .id("log-level-cycle")
        .relative()
        .h(px(36.0))
        .px(px(12.0))
        .cursor_pointer()
        .on_hover(ModStudioApp::bind_hover(cx, "log-level-cycle"))
        .on_mouse_down(
            MouseButton::Left,
            ModStudioApp::bind_press_down(cx, "log-level-cycle"),
        )
        .on_mouse_up(
            MouseButton::Left,
            ModStudioApp::bind_press_up(cx, "log-level-cycle"),
        )
        .on_click(cx.listener(|this, _, _, cx| {
            this.log_state.filter = this.log_state.filter.next();
            this.log_state.invalidate_cache();
            cx.notify();
        }))
        .flex()
        .items_center()
        .child(
            div()
                .absolute()
                .inset(px(level_s.press_inset(reduced)))
                .rounded(px(6.0))
                .bg(theme::lerp_hsla(
                    theme::cream(),
                    theme::sand_pill(),
                    level_s.hover_fast,
                ))
                .border_1()
                .border_color(theme::border_control()),
        )
        .child(
            div()
                .relative()
                .flex()
                .items_center()
                .gap(px(8.0))
                .text_size(px(13.0))
                .text_color(theme::ink())
                .child(filter.label())
                .child(svg_icon("icons/chevron-down.svg", 14.0, theme::muted_ink())),
        );

    let follow_s = app.interaction_sample("log-follow-toggle");
    let follow_bg = if follow {
        theme::lerp_hsla(
            theme::vermilion(),
            theme::vermilion_hover(),
            follow_s.hover_fast,
        )
    } else {
        theme::lerp_hsla(theme::cream(), theme::sand_pill(), follow_s.hover_fast)
    };
    let follow_btn = div()
        .id("log-follow-toggle")
        .relative()
        .h(px(36.0))
        .px(px(16.0))
        .cursor_pointer()
        .on_hover(ModStudioApp::bind_hover(cx, "log-follow-toggle"))
        .on_mouse_down(
            MouseButton::Left,
            ModStudioApp::bind_press_down(cx, "log-follow-toggle"),
        )
        .on_mouse_up(
            MouseButton::Left,
            ModStudioApp::bind_press_up(cx, "log-follow-toggle"),
        )
        .on_click(cx.listener(|this, _, _, cx| {
            this.log_state.follow = !this.log_state.follow;
            cx.notify();
        }))
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .absolute()
                .inset(px(follow_s.press_inset(reduced)))
                .rounded(px(6.0))
                .bg(follow_bg)
                .border_1()
                .border_color(if follow {
                    theme::vermilion()
                } else {
                    theme::border_control()
                }),
        )
        .child(
            div()
                .relative()
                .text_size(px(14.0))
                .font_semibold()
                .text_color(if follow { theme::cream() } else { theme::ink() })
                .child("跟随滚动"),
        );

    let refresh_s = app.interaction_sample("log-refresh");
    let refresh_spinning = app.log_state.is_refresh_spinning(now, reduced);
    let refresh_btn = div()
        .id("log-refresh")
        .relative()
        .w(px(36.0))
        .h(px(36.0))
        .cursor_pointer()
        .on_hover(ModStudioApp::bind_hover(cx, "log-refresh"))
        .on_mouse_down(
            MouseButton::Left,
            ModStudioApp::bind_press_down(cx, "log-refresh"),
        )
        .on_mouse_up(
            MouseButton::Left,
            ModStudioApp::bind_press_up(cx, "log-refresh"),
        )
        .on_click(cx.listener(|this, _, _, cx| {
            this.log_state
                .trigger_refresh_spin(Instant::now(), this.reduced_motion);
            this.log_state.entries = AppLogger::global().snapshot();
            this.log_state.invalidate_cache();
            cx.notify();
        }))
        .child(
            div()
                .absolute()
                .inset(px(refresh_s.press_inset(reduced)))
                .rounded(px(6.0))
                .bg(theme::lerp_hsla(
                    theme::cream(),
                    theme::sand_pill(),
                    refresh_s.hover_fast,
                ))
                .border_1()
                .border_color(theme::border_control())
                .flex()
                .items_center()
                .justify_center()
                .child(spinning_icon(
                    "icons/refresh-cw.svg",
                    16.0,
                    theme::ink(),
                    refresh_spinning,
                )),
        );

    let table_head = div()
        .w_full()
        .flex_shrink_0()
        .bg(theme::ink())
        .border_b_1()
        .border_color(rgb(0x867d6e))
        .flex()
        .items_center()
        .text_size(px(13.0))
        .font_bold()
        .text_color(theme::paper())
        .child(div().w(px(165.0)).px(px(14.0)).py(px(11.0)).child("时间"))
        .child(div().w(px(75.0)).px(px(14.0)).py(px(11.0)).child("级别"))
        .child(div().flex_1().px(px(14.0)).py(px(11.0)).child("内容"));

    let mut rows = div()
        .id("log-scroll-list")
        .flex_1()
        .min_h_0()
        .overflow_hidden();

    if app.log_state.cached_visible.is_empty() {
        let empty_p = app
            .log_state
            .empty_enter
            .sample(now, Duration::ZERO, reduced)
            .0;
        let empty_offset = if reduced {
            0.0
        } else {
            content_in_offset_y(empty_p)
        };
        let empty_text = if !query.is_empty() || filter != LogFilter::All {
            "没有匹配的日志"
        } else {
            "暂无日志"
        };
        rows = rows.child(
            div()
                .relative()
                .top(px(empty_offset))
                .opacity(clamp_opacity(empty_p))
                .w_full()
                .py(px(50.0))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(13.0))
                .text_color(theme::ink_muted())
                .child(empty_text),
        );
    } else {
        let entries = Rc::clone(&app.log_state.cached_visible);
        rows = rows.child(
            list(app.log_state.list_state.clone(), move |index, _, _| {
                let entry = &entries[index];
                let level_color = match entry.level {
                    LogLevel::Debug => rgb(0xb3aa9c),
                    LogLevel::Info => rgb(0xf3efe6),
                    LogLevel::Warning => rgb(0xefbf69),
                    LogLevel::Error => rgb(0xff9a88),
                };
                div()
                    .w_full()
                    .flex()
                    .items_start()
                    .border_b_1()
                    .border_color(rgb(0x554f44))
                    .font_family("Consolas")
                    .text_size(px(12.0))
                    .child(
                        div()
                            .w(px(165.0))
                            .flex_shrink_0()
                            .px(px(14.0))
                            .py(px(8.0))
                            .text_color(theme::rule())
                            .child(entry.timestamp.clone()),
                    )
                    .child(
                        div()
                            .w(px(75.0))
                            .flex_shrink_0()
                            .px(px(14.0))
                            .py(px(8.0))
                            .text_color(level_color)
                            .child(entry.level.as_tag()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .px(px(14.0))
                            .py(px(8.0))
                            .text_color(theme::paper())
                            .child(entry.message.clone()),
                    )
                    .into_any_element()
            })
            .size_full(),
        );
    }

    div()
        .flex()
        .flex_col()
        .size_full()
        .min_h_0()
        .px(px(24.0))
        .pb(px(24.0))
        .gap(px(20.0))
        .bg(theme::surface_paper())
        .child(
            div()
                .relative()
                .top(px(page_offset_y))
                .opacity(page_alpha)
                .pt(px(25.0))
                .pb(px(20.0))
                .border_b_1()
                .border_color(theme::rule())
                .flex()
                .items_center()
                .justify_between()
                .gap(px(18.0))
                .child(
                    div()
                        .text_size(px(28.0))
                        .font_black()
                        .text_color(theme::ink())
                        .child("运行日志"),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.0))
                        .child(search_box)
                        .child(level_select)
                        .child(follow_btn)
                        .child(refresh_btn),
                ),
        )
        .child(
            div()
                .relative()
                .top(px(page_offset_y))
                .opacity(page_alpha)
                .flex_1()
                .min_h_0()
                .w_full()
                .rounded(px(8.0))
                .overflow_hidden()
                .bg(theme::surface_ink())
                .border_1()
                .border_color(theme::ink())
                .flex()
                .flex_col()
                .child(table_head)
                .child(rows),
        )
}
