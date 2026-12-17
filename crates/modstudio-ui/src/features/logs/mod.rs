mod history;
#[cfg(test)]
#[path = "../../tests/features/logs.rs"]
mod tests;
pub(crate) use history::LogHistory;

use crate::assets::svg_icon;
use crate::graphics::popup_menu_surface;
use gpui::base::Popover;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, ListAlignment,
    ListState, ParentElement as _, Render, Role, StatefulInteractiveElement as _, Styled as _,
    Subscription, Window, div, list, px,
};
use modstudio_core::logger::{LogEntry, LogLevel};
use modstudio_ui_kit::button::{Button, ButtonVariant};
use modstudio_ui_kit::form::{InputEvent, InputState, TextInput};
use modstudio_ui_kit::motion::{OneShotTransition, content_in_offset_y, fade};
use modstudio_ui_kit::theme::ThemeManager;
use std::rc::Rc;
use std::time::Instant;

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

    const OPTIONS: [Self; 5] = [
        Self::All,
        Self::Debug,
        Self::Info,
        Self::Warning,
        Self::Error,
    ];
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
                cx.background_executor().now(),
                ThemeManager::current(cx).motion.slide,
            ),
            refresh_spin_until: None,
        }
    }

    pub(crate) fn show(&mut self, cx: &mut Context<Self>) {
        self.cache_valid = false;
        self.entry = OneShotTransition::start(
            cx.background_executor().now(),
            ThemeManager::current(cx).motion.enter,
        );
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

    fn trigger_refresh_spin(&mut self, cx: &gpui::App) {
        let now = cx.background_executor().now();
        self.refresh_spin_until = Some(now + ThemeManager::current(cx).motion.refresh);
    }

    fn is_refresh_spinning(&self, now: Instant) -> bool {
        self.refresh_spin_until.is_some_and(|u| now < u)
    }

    fn advance_motion(&mut self, now: Instant) -> bool {
        let mut active = self.empty_enter.advance(now);
        if let Some(until) = self.refresh_spin_until {
            if now >= until {
                self.refresh_spin_until = None;
            } else {
                active = true;
            }
        }
        active
    }

    fn ensure_visible_cache(&mut self, query: &str, now: Instant, cx: &gpui::App) {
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
        if now_empty && !self.was_empty {
            self.empty_enter =
                OneShotTransition::start(now, ThemeManager::current(cx).motion.slide);
        }
        self.was_empty = now_empty;
        self.cached_filter = filter;
        self.cached_query = query.to_string();
        self.cache_valid = true;
    }
}

impl Render for LogsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = ThemeManager::current(cx);
        let c = theme.colors;
        let d = theme.dimensions;
        let ty = theme.typography;
        let now = cx.background_executor().now();
        let page_p = self.entry.sample(now);
        let page_alpha = fade(page_p);
        let page_offset_y = content_in_offset_y(page_p);
        let filter = self.filter;
        let follow = self.follow;
        let query = self
            .search_input
            .read(cx)
            .value()
            .trim()
            .to_ascii_lowercase();
        if self.changes.is_some() {
            self.ensure_visible_cache(&query, now, cx);
            if self.entry.advance(now) | self.advance_motion(now) {
                window.request_animation_frame();
            }
        }
        let search_box = div()
            .w(px(320.0))
            .flex()
            .min_w_0()
            .child(TextInput::new(&self.search_input).leading_icon("icons/search.svg"));
        let page = cx.entity();
        let level_select = Popover::new("log-level-picker")
            .offset(d.compact_gap)
            .trigger_with(move |open, _, _| {
                Button::new("log-level-trigger")
                    .disclosure(format!("日志级别，{}", filter.label()), open)
                    .label(filter.label())
                    .icon(if open {
                        "icons/chevron-up.svg"
                    } else {
                        "icons/chevron-down.svg"
                    })
                    .into_any_element()
            })
            .content(move |_, _, cx| {
                let options = div()
                    .id("log-level-options")
                    .role(Role::Menu)
                    .flex()
                    .flex_col()
                    .children(LogFilter::OPTIONS.into_iter().map(|level| {
                        let selected = level == filter;
                        let page = page.clone();
                        div()
                            .id(level.label())
                            .debug_selector(|| format!("log-level-{}", level.label()))
                            .role(Role::MenuItemRadio)
                            .aria_toggled(selected.into())
                            .tab_index(0)
                            .mx(d.compact_gap)
                            .px(d.gap)
                            .py(d.small_gap)
                            .rounded(d.control_radius)
                            .text_size(ty.body)
                            .line_height(ty.line_height)
                            .flex()
                            .items_center()
                            .justify_between()
                            .cursor_pointer()
                            .hover(|style| style.bg(c.highlight).text_color(c.on_highlight))
                            .focus_visible(|style| style.shadow(d.focus_ring(c.focus)))
                            .child(level.label())
                            .when(selected, |row| {
                                row.child(svg_icon("icons/check.svg", 16., c.text))
                            })
                            .on_click(cx.listener(move |menu, _, window, cx| {
                                page.update(cx, |page, cx| {
                                    page.filter = level;
                                    cx.notify();
                                });
                                menu.dismiss(window, cx);
                            }))
                    }));
                popup_menu_surface(ThemeManager::current(cx), 120., 1., false, options)
            });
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
        let refresh_btn = Button::new("log-refresh")
            .icon_only("icons/refresh-cw.svg", "刷新日志")
            .spin_icon(self.is_refresh_spinning(now))
            .on_click(cx.listener(|page, _, _, cx| {
                page.trigger_refresh_spin(cx);
                page.history.update(cx, LogHistory::reload);
            }));
        let table_head = div()
            .w_full()
            .flex_shrink_0()
            .bg(c.inverse)
            .border_b(d.border)
            .border_color(c.inverse_header_rule)
            .flex()
            .items_center()
            .text_size(ty.mono)
            .font_weight(ty.bold)
            .text_color(c.canvas)
            .child(div().w(px(165.0)).px(d.padding).py(px(11.0)).child("时间"))
            .child(div().w(px(75.0)).px(d.padding).py(px(11.0)).child("级别"))
            .child(div().flex_1().px(d.padding).py(px(11.0)).child("内容"));

        let mut rows = div()
            .id("log-scroll-list")
            .flex_1()
            .min_h_0()
            .overflow_hidden();

        if self.cached_visible.is_empty() {
            let empty_p = self.empty_enter.sample(now);
            let empty_offset = content_in_offset_y(empty_p);
            let empty_text = if !query.is_empty() || filter != LogFilter::All {
                "没有匹配的日志"
            } else {
                "暂无日志"
            };
            rows = rows.child(
                div()
                    .relative()
                    .top(px(empty_offset))
                    .opacity(fade(empty_p))
                    .w_full()
                    .py(px(50.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(ty.mono)
                    .text_color(c.inverse_text_muted)
                    .child(empty_text),
            );
        } else {
            let entries = Rc::clone(&self.cached_visible);
            rows = rows.child(
                list(self.list_state.clone(), move |index, _, _| {
                    let entry = &entries[index];
                    let level_color = match entry.level {
                        LogLevel::Debug => c.inverse_text_subtle,
                        LogLevel::Info => c.canvas,
                        LogLevel::Warning => c.inverse_warning,
                        LogLevel::Error => c.inverse_danger,
                    };
                    div()
                        .w_full()
                        .flex()
                        .items_start()
                        .border_b(d.border)
                        .border_color(c.inverse_separator)
                        .font_family(ty.mono_family)
                        .text_size(ty.caption)
                        .child(
                            div()
                                .w(px(165.0))
                                .flex_shrink_0()
                                .px(d.padding)
                                .py(d.gap)
                                .text_color(c.rule)
                                .child(entry.timestamp.clone()),
                        )
                        .child(
                            div()
                                .w(px(75.0))
                                .flex_shrink_0()
                                .px(d.padding)
                                .py(d.gap)
                                .text_color(level_color)
                                .child(entry.level.as_tag()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .px(d.padding)
                                .py(d.gap)
                                .text_color(c.canvas)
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
            .gap(d.control_gap * 2.)
            .bg(c.page)
            .child(
                div()
                    .relative()
                    .top(px(page_offset_y))
                    .opacity(page_alpha)
                    .pt(px(25.0))
                    .pb(px(20.0))
                    .border_b(d.border)
                    .border_color(c.rule)
                    .flex()
                    .items_center()
                    .justify_between()
                    .flex_wrap()
                    .gap(d.gap * 2.)
                    .child(
                        div()
                            .text_size(ty.heading)
                            .font_weight(ty.black)
                            .text_color(c.text)
                            .child("运行日志"),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .min_w_0()
                            .gap(d.gap * 1.5)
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
                    .rounded(d.panel_radius)
                    .overflow_hidden()
                    .bg(c.inverse_surface)
                    .border(d.border)
                    .border_color(c.text)
                    .flex()
                    .flex_col()
                    .child(table_head)
                    .child(rows),
            )
    }
}
