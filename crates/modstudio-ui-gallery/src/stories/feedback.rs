use super::code;

#[cfg(test)]
#[path = "../tests/stories/feedback.rs"]
mod tests;
use crate::app::Gallery;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, div, px,
};
use modstudio_ui_kit::button::{Button, ButtonVariant};
use modstudio_ui_kit::feedback::{Dialog, InlineNotice, Toast, ToastKind};
use modstudio_ui_kit::progress::ProgressBar;
use modstudio_ui_kit::theme::ResolvedTheme;

#[derive(Default, PartialEq, Eq, Clone, Copy, Debug)]
enum Status {
    #[default]
    Ready,
    Busy,
    Failed,
    Long,
}

#[derive(Default)]
pub struct FeedbackStory {
    status: Status,
    closed: bool,
    dismissed: bool,
}

impl FeedbackStory {
    pub fn render(&self, t: &ResolvedTheme, cx: &Context<Gallery>) -> impl IntoElement + use<> {
        let busy = self.status == Status::Busy;
        let error = self.status == Status::Failed;
        let controls = [
            (Status::Ready, "常规"),
            (Status::Busy, "处理中"),
            (Status::Failed, "失败"),
            (Status::Long, "长文本"),
        ];
        let options = div()
            .flex()
            .gap(t.dimensions.gap)
            .children(controls.into_iter().map(|(status, label)| {
                Button::new(label)
                    .label(label)
                    .when(status == self.status, |b| b.variant(ButtonVariant::Primary))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.feedback = Self {
                            status,
                            ..Default::default()
                        };
                        cx.notify();
                    }))
            }));
        let (kind, icon, message) = if error {
            (
                ToastKind::Error,
                "icons/circle-x.svg",
                "保存失败，原有设置已保留。",
            )
        } else {
            (ToastKind::Success, "icons/circle-check.svg", "已保存设置。")
        };
        let cancel = Button::new("feedback-cancel")
            .label("取消")
            .disabled(busy)
            .on_click(cx.listener(|this, _, _, cx| {
                this.feedback.closed = true;
                this.feedback.dismissed = true;
                cx.notify();
            }));
        let action_label = if error { "重试" } else { "保存" };
        let save = Button::new("feedback-save")
            .label(action_label)
            .variant(ButtonVariant::Primary)
            .loading(busy)
            .on_click(cx.listener(|this, _, _, cx| {
                this.feedback.closed = true;
                this.feedback.status = Status::Ready;
                this.feedback.dismissed = false;
                cx.notify();
            }));
        let dialog = Dialog::new("feedback-dialog", "保存设置")
            .description("新设置将在本次会话中立即生效。")
            .body(
                div()
                    .id("feedback-content")
                    .max_h(px(96.0))
                    .overflow_y_scroll()
                    .child(if self.status == Status::Long {
                        (1..=40)
                            .map(|i| format!("第 {i} 项设置已修改。"))
                            .collect::<Vec<_>>()
                            .join("\n")
                    } else {
                        "关闭前保存当前更改吗？".to_string()
                    }),
            )
            .when(busy, |d| d.notice("正在保存，请稍候……"))
            .when(error, |d| d.notice("写入失败，请检查文件权限。"))
            .action(cancel)
            .action(save);
        let inline_text = match self.status {
            Status::Ready => "设置有未保存的更改。",
            Status::Busy => "正在保存设置……",
            Status::Failed => "保存失败，原有设置已保留。",
            Status::Long => {
                "已将更改保存到当前用户的本地设置目录。文件名很长时，提示保持一行，读屏工具可以读取完整内容。"
            }
        };
        let ratio = match self.status {
            Status::Busy => None,
            Status::Ready => Some(0.35),
            Status::Failed => Some(0.62),
            Status::Long => Some(1.),
        };
        let progress = ProgressBar::new("feedback-progress", "保存进度")
            .when_some(ratio, |bar, value| bar.value(value));
        let progress_code = ratio.map_or_else(String::new, |value| format!(".value({value:.2})"));
        let inline = InlineNotice::new("feedback-inline", inline_text)
            .when(busy, |row| row.activity_icon("icons/loader-circle.svg"));
        let activity = if busy {
            r#".activity_icon("icons/loader-circle.svg")"#
        } else {
            ""
        };
        let toast = Toast::new("feedback-toast", kind, message)
            .icon(icon)
            .on_dismiss(cx.listener(|this, _, _, cx| {
                this.feedback.dismissed = true;
                cx.notify();
            }));
        let content = if self.status == Status::Long {
            "scrollable_list"
        } else {
            r#""关闭前保存当前更改吗？""#
        };
        let sample = format!(
            r#"Dialog::new("feedback-dialog", "保存设置")
    .description("新设置将在本次会话中立即生效。")
    .body({content})
    .action(Button::new("feedback-save").label("{action_label}")
        .variant(ButtonVariant::Primary).loading({busy}));

Toast::new("feedback-toast", ToastKind::{kind:?}, "{message}")
    .icon("{icon}")
    .on_dismiss(cx.listener(|this, _, _, cx| {{
        this.feedback.dismissed = true;
        cx.notify();
    }}));

InlineNotice::new("feedback-inline", "{inline_text}"){activity};
ProgressBar::new("feedback-progress", "保存进度"){progress_code};"#
        );
        div()
            .flex()
            .flex_col()
            .gap(t.dimensions.gap * 2.0)
            .child(options)
            .when(!self.closed, |el| {
                el.child(div().w(px(500.0)).max_w_full().child(dialog))
            })
            .when(!self.dismissed && !busy, |el| el.child(toast))
            .when(self.closed || self.dismissed, |el| {
                el.child(
                    div()
                        .flex()
                        .child(Button::new("feedback-reset").label("重新预览").on_click(
                            cx.listener(|this, _, _, cx| {
                                this.feedback.closed = false;
                                this.feedback.dismissed = false;
                                cx.notify();
                            }),
                        )),
                )
            })
            .child(div().w(px(500.)).max_w_full().child(inline))
            .child(div().w(px(500.)).max_w_full().child(progress))
            .child(code(t, sample))
    }
}
