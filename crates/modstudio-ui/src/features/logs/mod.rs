mod history;
#[cfg(test)]
mod tests;
pub(crate) use history::LogHistory;

use crate::assets::spinning_icon;
use crate::motion::{
    MOTION_NORMAL, MOTION_SLOW, MotionCurve, OneShotTransition, clamp_opacity, content_in_offset_y,
};
use crate::theme;
use gpui::component::StyledExt as _;
use gpui::component::input::{InputEvent, InputState};
use gpui::{
    AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, ListAlignment,
    ListState, ParentElement as _, Render, StatefulInteractiveElement as _, Styled as _,
    Subscription, Window, div, list, px, rgb,
};
use modstudio_core::logger::{LogEntry, LogLevel};
use modstudio_ui_kit::button::{Button, ButtonVariant};
use modstudio_ui_kit::form::TextInput;
use std::rc::Rc;
use std::time::{Duration, Instant};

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

pub(crate) struct LogsPage {
    pub(crate) filter: LogFilter,
    pub(crate) follow: bool,
    pub(crate) search_input: Entity<InputState>,
    history: Entity<LogHistory>,
    _search: Subscription,
    changes: Option<Subscription>,
    entry: OneShotTransition,
    cached_filter: LogFilter,
    cached_query: String,
    cached_visible: Rc<[Rc<LogEntry>]>,
    list_state: ListState,
    cache_valid: bool,
    was_empty: bool,
    empty_enter: OneShotTransition,
    refresh_spin_until: Option<Instant>,
}

impl LogsPage {
    pub(crate) fn new(
        history: Entity<LogHistory>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search_input = cx.new(|cx| InputState::new(window, cx).placeholder("查找日志"));
        let search = cx.subscribe(&search_input, |page, _, event: &InputEvent, cx| {
            if page.changes.is_some()
                && matches!(
                    event,
                    InputEvent::Change | InputEvent::Focus | InputEvent::Blur
                )
            {
                cx.notify();
            }
        });
        Self {
            filter: LogFilter::All,
            follow: true,
            search_input,
            history,
            _search: search,
            changes: None,
            entry: OneShotTransition::settled(),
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

    pub(crate) fn show(&mut self, cx: &mut Context<Self>) {
        self.cache_valid = false;
        self.entry = OneShotTransition::start(Instant::now(), MOTION_SLOW, MotionCurve::MotionOut);
        self.changes = Some(cx.observe(&self.history, |page, _, cx| {
            page.cache_valid = false;
            cx.notify();
        }));
        cx.notify();
    }

    pub(crate) fn hide(&mut self) {
        self.changes = None;
        self.refresh_spin_until = None;
    }

    fn trigger_refresh_spin(&mut self, now: Instant, reduced_motion: bool) {
        if !reduced_motion {
            self.refresh_spin_until = Some(now + LOG_REFRESH_SPIN);
        }
    }

    fn is_refresh_spinning(&self, now: Instant, reduced_motion: bool) -> bool {
        !reduced_motion && self.refresh_spin_until.is_some_and(|u| now < u)
    }

    fn advance_motion(&mut self, now: Instant, reduced_motion: bool) -> bool {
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

    fn ensure_visible_cache(
        &mut self,
        query: &str,
        now: Instant,
        reduced_motion: bool,
        cx: &gpui::App,
    ) {
        if self.cache_valid && self.cached_filter == self.filter && self.cached_query == query {
            return;
        }
        let filter = self.filter;
        let visible: Rc<[Rc<LogEntry>]> = self
            .history
            .read(cx)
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
        let mut offset = self.list_state.logical_scroll_top();
        self.list_state.reset(visible.len());
        if self.cached_filter == filter && self.cached_query == query && !visible.is_empty() {
            let unchanged = self
                .cached_visible
                .first()
                .is_some_and(|first| Rc::ptr_eq(first, &visible[0]));
            if !self.follow || unchanged {
                if let Some(anchor) = self.cached_visible.get(offset.item_ix) {
                    // 时间和内容相同的两条记录也能分别定位。
                    offset.item_ix = visible
                        .iter()
                        .position(|row| Rc::ptr_eq(row, anchor))
                        .unwrap_or_else(|| offset.item_ix.min(visible.len() - 1));
                }
                self.list_state.scroll_to(offset);
            }
        }
        self.cached_visible = visible;
        let now_empty = self.cached_visible.is_empty();
        if now_empty && !self.was_empty && !reduced_motion {
            self.empty_enter = OneShotTransition::start(now, MOTION_NORMAL, MotionCurve::MotionOut);
        }
        self.was_empty = now_empty;
        self.cached_filter = filter;
        self.cached_query = query.to_string();
        self.cache_valid = true;
    }
}

impl Render for LogsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = Instant::now();
        let reduced = cx.reduce_motion();
        let page_p = self.entry.sample(now, Duration::ZERO, reduced).0;
        let page_alpha = clamp_opacity(page_p);
        let page_offset_y = if reduced {
            0.0
        } else {
            content_in_offset_y(page_p)
        };
        let filter = self.filter;
        let follow = self.follow;
        let query = self
            .search_input
            .read(cx)
            .value()
            .trim()
            .to_ascii_lowercase();
        if self.changes.is_some() {
            self.ensure_visible_cache(&query, now, reduced, cx);
            if self.entry.advance(now, reduced) | self.advance_motion(now, reduced) {
                window.request_animation_frame();
            }
        }
        let search_box = div()
            .w(px(320.))
            .flex()
            .min_w_0()
            .child(TextInput::new(&self.search_input));
        let level_select = Button::new("log-level-cycle")
            .icon("icons/chevron-down.svg")
            .label(filter.label())
            .on_click(cx.listener(|page, _, _, cx| {
                page.filter = page.filter.next();
                cx.notify();
            }));
        let follow_btn = Button::new("log-follow-toggle")
            .label("跟随滚动")
            .variant(if follow {
                ButtonVariant::Primary
            } else {
                ButtonVariant::Secondary
            })
            .on_click(cx.listener(|page, _, _, cx| {
                page.follow = !page.follow;
                if page.follow {
                    page.list_state.scroll_to(Default::default());
                }
                cx.notify();
            }));
        let refresh_spinning = self.is_refresh_spinning(now, reduced);
        let refresh_btn = div()
            .id("log-refresh")
            .debug_selector(|| "log-refresh".into())
            .cursor_pointer()
            .size(px(36.))
            .rounded(px(6.))
            .bg(theme::cream())
            .border_1()
            .border_color(theme::border_control())
            .flex()
            .items_center()
            .justify_center()
            .on_click(cx.listener(|page, _, _, cx| {
                page.trigger_refresh_spin(Instant::now(), cx.reduce_motion());
                page.history.update(cx, LogHistory::reload);
            }))
            .child(spinning_icon(
                "icons/refresh-cw.svg",
                16.,
                theme::ink(),
                refresh_spinning,
            ));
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

        if self.cached_visible.is_empty() {
            let empty_p = self.empty_enter.sample(now, Duration::ZERO, reduced).0;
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
            let entries = Rc::clone(&self.cached_visible);
            rows = rows.child(
                list(self.list_state.clone(), move |index, _, _| {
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
}
