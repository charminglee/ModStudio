use crate::stories::{ButtonStory, CategoryStory, FeedbackStory, FormStory};
use gpui::prelude::FluentBuilder as _;
use gpui::{
    Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use modstudio_ui_kit::theme::ThemeManager;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Story {
    #[default]
    Foundation,
    Button,
    Category,
    Form,
    Feedback,
}

impl Story {
    const ALL: [Self; 5] = [
        Self::Foundation,
        Self::Button,
        Self::Category,
        Self::Form,
        Self::Feedback,
    ];

    fn title(self) -> &'static str {
        match self {
            Self::Foundation => "主题概览",
            Self::Button => "操作按钮",
            Self::Category => "分类特效",
            Self::Form => "表单控件",
            Self::Feedback => "对话框与通知",
        }
    }

    fn subtitle(self) -> &'static str {
        match self {
            Self::Foundation => "语义色、文字层级与动效时长",
            Self::Feedback => "切换任务状态，检查操作按钮和长文本滚动。点击通知可关闭。",
            Self::Form => "检查输入、开关、复选框和图标按钮的交互。",
            Self::Button => "调整外观、尺寸与状态，查看对应的 Rust 代码。",
            Self::Category => "选择分类查看边框、发光和点击波纹。页面强调色保持不变。",
        }
    }
}

#[derive(Default)]
pub struct Gallery {
    pub story: Story,
    pub button: ButtonStory,
    pub category: CategoryStory,
    pub form: FormStory,
    pub feedback: FeedbackStory,
}

impl Render for Gallery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.story == Story::Form {
            self.form.init(window, cx);
        }
        let theme = ThemeManager::current(cx);
        let c = theme.colors;
        let ty = theme.typography;
        let d = theme.dimensions;
        let target = ThemeManager::target(cx);
        let menu = Story::ALL.into_iter().enumerate().map(|(idx, story)| {
            let current = self.story == story;
            div()
                .id(("nav", idx))
                .debug_selector(|| format!("nav-{idx}"))
                .focusable()
                .tab_stop(true)
                .cursor_pointer()
                .flex()
                .items_center()
                .h(px(44.0))
                .px(d.padding)
                .gap(d.padding)
                .rounded(d.control_radius)
                .when(current, |el| el.bg(c.accent).text_color(c.on_accent))
                .when(!current, |el| el.hover(|s| s.bg(c.surface.opacity(0.10))))
                .focus_visible(|s| s.border_1().border_color(c.surface))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.story = story;
                    cx.notify();
                }))
                .child(
                    div()
                        .font_family(ty.mono_family)
                        .opacity(0.75)
                        .text_size(ty.caption)
                        .child(format!("{:02}", idx + 1)),
                )
                .child(div().font_weight(FontWeight::SEMIBOLD).child(story.title()))
        });
        let themes = ThemeManager::registry(cx).ids().map(|id| {
            div()
                .id(id.0)
                .flex()
                .items_center()
                .gap(d.gap)
                .px(d.padding)
                .h(d.control_height)
                .rounded(d.control_radius)
                .bg(c.surface.opacity(0.08))
                .child(
                    div()
                        .size(d.gap)
                        .rounded_full()
                        .when(id == target, |el| el.bg(c.accent)),
                )
                .child(id.0)
                .when(id != target, |el| {
                    el.cursor_pointer()
                        .focusable()
                        .tab_stop(true)
                        .on_click(move |_, window, cx| {
                            ThemeManager::switch_to(id, window, cx).expect("画廊主题未注册");
                        })
                })
        });
        let sidebar = div()
            .w(px(204.0))
            .h_full()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .bg(c.inverse)
            .text_color(c.canvas)
            .px(d.padding)
            .py(px(26.0))
            .gap(d.gap)
            .child(
                div()
                    .flex()
                    .gap(d.gap)
                    .items_center()
                    .px(d.gap)
                    .child(
                        div()
                            .text_color(c.accent)
                            .text_size(ty.heading)
                            .font_weight(FontWeight::BLACK)
                            .child("／"),
                    )
                    .child(
                        div()
                            .text_size(px(22.0))
                            .font_weight(FontWeight::EXTRA_BOLD)
                            .child("Mod Studio"),
                    ),
            )
            .child(
                div()
                    .px(d.padding)
                    .mt(px(32.0))
                    .mb(d.gap)
                    .text_size(ty.caption)
                    .opacity(0.7)
                    .child("组件画廊"),
            )
            .children(menu)
            .child(div().flex_1())
            .child(
                div()
                    .px(d.padding)
                    .text_size(ty.caption)
                    .opacity(0.7)
                    .child("游戏主题"),
            )
            .children(themes);
        let body = match self.story {
            Story::Foundation => crate::stories::foundation(theme).into_any_element(),
            Story::Button => self.button.render(theme, cx).into_any_element(),
            Story::Category => self.category.render(theme, cx).into_any_element(),
            Story::Form => self.form.render(theme, cx).into_any_element(),
            Story::Feedback => self.feedback.render(theme, cx).into_any_element(),
        };
        div()
            .flex()
            .size_full()
            .font_family(ty.family)
            .text_size(ty.body)
            .text_color(c.text)
            .bg(c.canvas)
            .child(sidebar)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .id(("story", self.story as usize))
                    .overflow_y_scroll()
                    .child(
                        div()
                            .px(px(32.0))
                            .py(px(24.0))
                            .flex()
                            .flex_col()
                            .gap(px(16.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(d.padding)
                                    .child(div().w(px(5.0)).h(ty.heading).bg(c.accent))
                                    .child(
                                        div()
                                            .font_weight(FontWeight::BOLD)
                                            .text_size(ty.heading)
                                            .child(self.story.title()),
                                    ),
                            )
                            .child(
                                div()
                                    .mt(-d.gap)
                                    .text_color(c.text_muted)
                                    .child(self.story.subtitle()),
                            )
                            .child(body),
                    ),
            )
    }
}
