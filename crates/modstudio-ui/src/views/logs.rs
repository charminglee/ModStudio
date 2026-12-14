//! 运行日志页面（严格对齐原版 `LogView` 布局、暗墨日志表与级别配色）。

use gpui_kit::component::StyledExt as _;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::{
    AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window, div, px, rgb,
};
use modstudio_core::logger::{AppLogger, LogEntry, LogLevel};

use crate::assets::svg_icon;
use crate::{ModStudioApp, theme};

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
}

impl LogViewState {
    pub fn new(window: &mut Window, cx: &mut Context<ModStudioApp>) -> Self {
        let search_input = cx.new(|cx| InputState::new(window, cx).placeholder("查找日志"));
        Self {
            filter: LogFilter::All,
            follow: true,
            search_input,
            entries: AppLogger::global().snapshot(),
        }
    }

    pub fn push(&mut self, entry: LogEntry) {
        if self.entries.len() >= 4000 {
            self.entries.remove(0);
        }
        self.entries.push(entry);
    }
}

pub fn render_logs_view(
    app: &ModStudioApp,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<> {
    let filter = app.log_state.filter;
    let follow = app.log_state.follow;
    let query = app
        .log_state
        .search_input
        .read(cx)
        .value()
        .trim()
        .to_ascii_lowercase();

    let visible_entries: Vec<LogEntry> = app
        .log_state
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
            level_ok && (query.is_empty() || entry.message.to_ascii_lowercase().contains(&query))
        })
        .rev()
        .take(500)
        .cloned()
        .collect();

    // 原版搜索栏：带放大镜图标，宽 320px，高 36px，米白圆角底
    let search_box = div()
        .w(px(320.0))
        .h(px(36.0))
        .px(px(10.0))
        .rounded(px(6.0))
        .bg(theme::cream())
        .border_1()
        .border_color(theme::border_control())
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

    let level_select = div()
        .id("log-level-cycle")
        .h(px(36.0))
        .px(px(12.0))
        .rounded(px(6.0))
        .bg(theme::cream())
        .border_1()
        .border_color(theme::border_control())
        .cursor_pointer()
        .hover(|s| s.bg(theme::sand_pill()))
        .flex()
        .items_center()
        .gap(px(8.0))
        .text_size(px(13.0))
        .text_color(theme::ink())
        .on_click(cx.listener(|this, _, _, cx| {
            this.log_state.filter = this.log_state.filter.next();
            cx.notify();
        }))
        .child(filter.label())
        .child(svg_icon("icons/chevron-down.svg", 14.0, theme::muted_ink()));

    let follow_btn = div()
        .id("log-follow-toggle")
        .h(px(36.0))
        .px(px(16.0))
        .rounded(px(6.0))
        .cursor_pointer()
        .bg(if follow {
            theme::vermilion()
        } else {
            theme::cream()
        })
        .border_1()
        .border_color(if follow {
            theme::vermilion()
        } else {
            theme::border_control()
        })
        .hover(move |s| {
            if follow {
                s.bg(theme::vermilion_hover())
            } else {
                s.bg(theme::sand_pill())
            }
        })
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(14.0))
        .font_semibold()
        .text_color(if follow { theme::cream() } else { theme::ink() })
        .on_click(cx.listener(|this, _, _, cx| {
            this.log_state.follow = !this.log_state.follow;
            cx.notify();
        }))
        .child("跟随滚动");

    let refresh_btn = div()
        .id("log-refresh")
        .w(px(36.0))
        .h(px(36.0))
        .rounded(px(6.0))
        .bg(theme::cream())
        .border_1()
        .border_color(theme::border_control())
        .cursor_pointer()
        .hover(|s| s.bg(theme::sand_pill()))
        .flex()
        .items_center()
        .justify_center()
        .on_click(cx.listener(|this, _, _, cx| {
            this.log_state.entries = AppLogger::global().snapshot();
            cx.notify();
        }))
        .child(svg_icon("icons/refresh-cw.svg", 16.0, theme::ink()));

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
        .overflow_y_scroll()
        .flex()
        .flex_col();

    if visible_entries.is_empty() {
        let empty_text = if !query.is_empty() || filter != LogFilter::All {
            "没有匹配的日志"
        } else {
            "暂无日志"
        };
        rows = rows.child(
            div()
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
        for entry in visible_entries {
            let level_color = match entry.level {
                LogLevel::Debug => rgb(0xb3aa9c),
                LogLevel::Info => rgb(0xf3efe6),
                LogLevel::Warning => rgb(0xefbf69),
                LogLevel::Error => rgb(0xff9a88),
            };
            rows = rows.child(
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
                            .child(entry.timestamp),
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
                            .child(entry.message),
                    ),
            );
        }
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
