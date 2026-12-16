use super::{code, panel};
use crate::app::Gallery;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AppContext as _, Context, Entity, IntoElement, ParentElement as _, Styled as _, Window, div, px,
};
use modstudio_ui_kit::button::{Button, ButtonVariant};
use modstudio_ui_kit::editor::{CodeDocument, CodeEditor};
use modstudio_ui_kit::form::{
    ControlSurface, FormField, InputState, TextInput, Toggle, ToggleKind,
};
use modstudio_ui_kit::theme::ResolvedTheme;

#[derive(Default)]
pub struct FormStory {
    input: Option<Entity<InputState>>,
    document: Option<CodeDocument>,
    disabled: bool,
    invalid: bool,
    checked: bool,
    enabled: bool,
}

impl FormStory {
    pub fn init(&mut self, window: &mut Window, cx: &mut Context<Gallery>) {
        self.input.get_or_insert_with(|| {
            cx.new(|cx| InputState::new(window, cx).placeholder("输入名称"))
        });
        self.document.get_or_insert_with(|| {
            let document = CodeDocument::new(window, cx);
            document.input().update(cx, |input, cx| {
                input.set_value("title = \"模组库\"\nwidth = 320", window, cx)
            });
            document
        });
    }

    pub fn render(
        &mut self,
        t: &ResolvedTheme,
        cx: &mut Context<Gallery>,
    ) -> impl IntoElement + use<> {
        let state = self.input.as_ref().expect("输入框尚未初始化");
        let disabled = self.disabled;
        let invalid = self.invalid;
        let controls = [
            (false, false, "常规"),
            (true, false, "禁用"),
            (false, true, "错误"),
        ];
        let options = div()
            .flex()
            .gap(t.dimensions.gap)
            .children(controls.into_iter().map(|(blocked, error, label)| {
                let selected = (blocked, error) == (disabled, invalid);
                Button::new(label)
                    .label(label)
                    .variant(if selected {
                        ButtonVariant::Primary
                    } else {
                        ButtonVariant::Secondary
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.form.disabled = blocked;
                        this.form.invalid = error;
                        cx.notify();
                    }))
            }));
        let input = div()
            .flex()
            .items_center()
            .gap(t.dimensions.gap)
            .child(
                TextInput::new(state)
                    .leading_icon("icons/search.svg")
                    .invalid(invalid)
                    .disabled(disabled),
            )
            .child(
                Button::new("reset-field")
                    .icon_only("icons/trash.svg", "清空名称")
                    .disabled(disabled)
                    .on_click(cx.listener(|this, _, w, cx| {
                        if let Some(state) = &this.form.input {
                            state.update(cx, |state, cx| state.set_value("", w, cx));
                        }
                    })),
            );
        let field = FormField::new("名称", input)
            .label_width(px(150.0))
            .help("切换示例后保留输入。")
            .when(invalid, |el| el.error("名称格式有误。"));
        let switch = |id, surface| {
            Toggle::new(id, ToggleKind::Switch, "自动保存")
                .surface(surface)
                .checked(self.enabled)
                .disabled(disabled)
                .on_change(cx.listener(|this, &value, _, cx| {
                    this.form.enabled = value;
                    cx.notify();
                }))
        };
        let check = Toggle::new("confirm", ToggleKind::Checkbox, "操作前确认")
            .checked(self.checked)
            .disabled(disabled)
            .on_change(cx.listener(|this, &value, _, cx| {
                this.form.checked = value;
                cx.notify();
            }));
        let sample = format!(
            r#"FormField::new("名称", TextInput::new(&state)
    .leading_icon("icons/search.svg")
    .invalid({invalid}).disabled({disabled}));

Toggle::new("save", ToggleKind::Switch, "自动保存")
    .checked({}).disabled({disabled});
Toggle::new("confirm", ToggleKind::Checkbox, "操作前确认")
    .checked({}).disabled({disabled});
Button::new("reset-field").icon_only("icons/trash.svg", "清空名称")
    .disabled({disabled});

CodeEditor::new(&mut document, "编辑示例", cx)
    .height(px(92.0)).disabled({disabled});"#,
            self.enabled, self.checked
        );
        div()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(options)
            .child(
                panel(t, "表单预览")
                    .child(field)
                    .child(
                        FormField::new("自动保存", switch("save", ControlSurface::Panel))
                            .help("两处开关共用同一个值。"),
                    )
                    .child(FormField::new("操作前确认", check)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .rounded(t.dimensions.panel_radius)
                    .bg(t.colors.inverse)
                    .text_color(t.colors.canvas)
                    .p(px(16.0))
                    .child("自动保存")
                    .child(switch("save-inverse", ControlSurface::Inverse)),
            )
            .child(
                panel(t, "多行编辑").child(
                    CodeEditor::new(
                        self.document.as_mut().expect("编辑器尚未初始化"),
                        "编辑示例",
                        cx,
                    )
                    .height(px(92.0))
                    .disabled(disabled),
                ),
            )
            .child(code(t, sample))
    }
}
