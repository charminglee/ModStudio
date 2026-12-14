//! 实时运行日志视图：级别着色、过滤、清空与定位日志文件。

use gpui_kit::component::Sizable as _;
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, div, px, rgb,
};
use modstudio_core::logger::{AppLogger, LogEntry, LogLevel};

use crate::{ModStudioApp, theme};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogFilter {
    All,
    Info,
    Warning,
    Error,
}

pub struct LogViewState {
    pub filter: LogFilter,
    pub entries: Vec<LogEntry>,
}

impl LogViewState {
    pub fn new() -> Self {
        Self {
            filter: LogFilter::All,
            entries: AppLogger::global().snapshot(),
        }
    }

    pub fn push(&mut self, entry: LogEntry) {
        if self.entries.len() >= 2000 {
            self.entries.remove(0);
        }
        self.entries.push(entry);
    }
}

impl Default for LogViewState {
    fn default() -> Self {
        Self::new()
    }
}

pub fn render_logs_view(
    app: &ModStudioApp,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<> {
    let filter = app.log_state.filter;
    let total = app.log_state.entries.len();
    let visible_entries: Vec<LogEntry> = app
        .log_state
        .entries
        .iter()
        .rev()
        .filter(|entry| match filter {
            LogFilter::All => true,
            LogFilter::Info => matches!(entry.level, LogLevel::Info | LogLevel::Debug),
            LogFilter::Warning => entry.level == LogLevel::Warning,
            LogFilter::Error => entry.level == LogLevel::Error,
        })
        .take(400)
        .cloned()
        .collect();

    let log_file_path = AppLogger::global().log_file_path();

    let filter_btn = |id: &'static str,
                      label: &'static str,
                      target: LogFilter,
                      cx: &mut Context<ModStudioApp>| {
        let btn = Button::new(id).xsmall().label(label);
        let btn = if filter == target {
            btn.primary()
        } else {
            btn.secondary()
        };
        btn.on_click(cx.listener(move |this, _, _, cx| {
            this.log_state.filter = target;
            cx.notify();
        }))
    };

    let b_all = filter_btn("log-filter-all", "全部", LogFilter::All, cx);
    let b_info = filter_btn("log-filter-info", "信息", LogFilter::Info, cx);
    let b_warn = filter_btn("log-filter-warn", "警告", LogFilter::Warning, cx);
    let b_err = filter_btn("log-filter-err", "错误", LogFilter::Error, cx);

    let open_btn = Button::new("log-open-file")
        .secondary()
        .xsmall()
        .label("定位日志文件")
        .on_click(move |_, _, _| {
            let _ = std::process::Command::new("explorer.exe")
                .arg(format!("/select,{}", log_file_path.display()))
                .spawn();
        });

    let clear_btn = Button::new("log-clear-view")
        .secondary()
        .xsmall()
        .label("清空视图")
        .on_click(cx.listener(|this, _, _, cx| {
            this.log_state.entries.clear();
            cx.notify();
        }));

    let mut list = div()
        .id("log-scroll-list")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .p_3()
        .rounded(px(8.0))
        .bg(theme::surface_ink())
        .border_1()
        .border_color(theme::rule())
        .flex()
        .flex_col()
        .gap_1();

    if visible_entries.is_empty() {
        list = list.child(
            div()
                .p_4()
                .text_xs()
                .text_color(theme::ink_muted())
                .child("当前筛选条件下暂无运行日志。"),
        );
    } else {
        for entry in visible_entries {
            let color = match entry.level {
                LogLevel::Error => rgb(0xff9b93),
                LogLevel::Warning => rgb(0xf6cc88),
                LogLevel::Info => rgb(0xf3efe6),
                LogLevel::Debug => rgb(0xb8afa3),
            };
            list = list.child(
                div()
                    .flex()
                    .gap_2()
                    .text_xs()
                    .text_color(color)
                    .child(
                        div()
                            .w(px(62.0))
                            .flex_shrink_0()
                            .text_color(theme::ink_muted())
                            .child(entry.timestamp),
                    )
                    .child(
                        div()
                            .w(px(48.0))
                            .flex_shrink_0()
                            .font_semibold()
                            .child(entry.level.as_tag()),
                    )
                    .child(div().flex_1().child(entry.message)),
            );
        }
    }

    div()
        .flex()
        .flex_col()
        .gap_3()
        .p_4()
        .size_full()
        .bg(theme::surface_paper())
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().text_sm().font_semibold().child("运行日志"))
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme::muted_ink())
                                .child(format!("共 {total} 条（最新优先）")),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(b_all)
                        .child(b_info)
                        .child(b_warn)
                        .child(b_err)
                        .child(open_btn)
                        .child(clear_btn),
                ),
        )
        .child(list)
}
