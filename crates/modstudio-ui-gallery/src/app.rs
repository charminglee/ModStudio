use crate::stories::{
    ButtonStory, CategoryStory, DropdownStory, FeedbackStory, FormStory, MotionStory, SplitStory,
};
use gpui::prelude::FluentBuilder as _;
use gpui::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use modstudio_ui_kit::navigation::{NavigationIcon, NavigationItem};
use modstudio_ui_kit::theme::ThemeManager;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Story {
    #[default]
    Foundation,
    Button,
    Category,
    Form,
    Feedback,
    Split,
    Motion,
    Dropdown,
}

impl Story {
    const ALL: [Self; 8] = [
        Self::Foundation,
        Self::Button,
        Self::Category,
        Self::Form,
        Self::Feedback,
        Self::Split,
        Self::Motion,
        Self::Dropdown,
    ];

    fn title(self) -> &'static str {
        match self {
            Self::Foundation => "主题概览",
            Self::Button => "操作按钮",
            Self::Dropdown => "下拉框",
            Self::Category => "分类特效",
            Self::Form => "表单控件",
            Self::Feedback => "对话框与通知",
            Self::Split => "分栏布局",
            Self::Motion => "动效预览",
        }
    }

    fn subtitle(self) -> &'static str {
        match self {
            Self::Foundation => "语义色、文字层级与动效时长",
            Self::Motion => "选择主题预设播放四种过渡，播放中可随时反向。",
            Self::Split => "拖动分隔线试用嵌套分栏。松开后更新示例尺寸。",
            Self::Feedback => "切换任务状态，检查操作按钮和长文本滚动。点击通知可关闭。",
            Self::Form => "检查输入、开关、复选框和图标按钮的交互。",
            Self::Button => "调整外观、尺寸与状态，查看对应的 Rust 代码。",
            Self::Dropdown => "单选后收起菜单，多选可连续勾选或取消。",
            Self::Category => "选择分类查看边框、发光和点击波纹。页面强调色保持不变。",
        }
    }
}

#[derive(Default)]
pub struct Gallery {
    pub story: Story,
    pub button: ButtonStory,
    pub dropdown: DropdownStory,
    pub category: CategoryStory,
    pub form: FormStory,
    pub feedback: FeedbackStory,
    pub split: SplitStory,
    pub motion: MotionStory,
}

impl Render for Gallery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.story == Story::Form {
            self.form.init(window, cx);
        }
        let snapshot = ThemeManager::snapshot(cx);
        let theme = &snapshot;
        let c = theme.colors;
        let ty = theme.typography;
        let d = theme.dimensions;
        let target = ThemeManager::target(cx);
        let menu = Story::ALL.into_iter().enumerate().map(|(idx, story)| {
            NavigationItem::new(format!("nav-{idx}"), story.title())
                .icon(NavigationIcon::Number(idx + 1))
                .selected(self.story == story)
                .on_select(cx.listener(move |this, _, _, cx| {
                    this.story = story;
                    cx.notify();
                }))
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
        let compact = window.viewport_size().height < px(620.);
        let sidebar = div()
            .w(px(204.0))
            .h_full()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .bg(c.inverse)
            .text_color(c.canvas)
            .px(d.padding)
            .py(if compact { px(12.) } else { px(26.0) })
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
                            .font_weight(ty.black)
                            .child("／"),
                    )
                    .child(
                        div()
                            .text_size(px(22.0))
                            .font_weight(ty.extrabold)
                            .child("Mod Studio"),
                    ),
            )
            .child(
                div()
                    .px(d.padding)
                    .mt(if compact { px(3.) } else { px(20.0) })
                    .mb(d.gap)
                    .text_size(ty.caption)
                    .opacity(0.7)
                    .child("组件画廊"),
            )
            .child(
                div()
                    .id("gallery-menu")
                    .min_h_0()
                    .flex_1()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(if compact { px(2.) } else { d.gap })
                    .children(menu),
            )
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
            Story::Dropdown => self.dropdown.render(theme, cx).into_any_element(),
            Story::Category => self.category.render(theme, cx).into_any_element(),
            Story::Form => self.form.render(theme, cx).into_any_element(),
            Story::Feedback => self.feedback.render(theme, cx).into_any_element(),
            Story::Motion => self.motion.render(theme, window, cx).into_any_element(),
            Story::Split => self.split.render(theme, cx).into_any_element(),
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
                                            .font_weight(ty.bold)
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
            .when(self.story == Story::Dropdown, |root| {
                root.children(self.dropdown.context_menu(theme, cx))
            })
    }
}
