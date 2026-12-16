use super::*;
use crate::theme::{NTE, ThemeRegistry};
use gpui::{AppContext as _, Context, KeyUpEvent, Keystroke, Render, TestAppContext, point, px};

struct Fixture {
    input: Entity<InputState>,
    checked: bool,
    disabled: bool,
    changes: usize,
}

impl Render for Fixture {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let toggle = |id, kind| {
            Toggle::new(id, kind, "自动保存")
                .checked(self.checked)
                .disabled(self.disabled)
                .on_change(cx.listener(|this, &checked, _, cx| {
                    this.checked = checked;
                    this.changes += 1;
                    cx.notify();
                }))
        };
        div()
            .w(px(420.0))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(FormField::new(
                "自动保存",
                toggle("switch", ToggleKind::Switch),
            ))
            .child(FormField::new(
                "复选框",
                toggle("check", ToggleKind::Checkbox),
            ))
            .child(
                FormField::new(
                    "名称",
                    TextInput::new(&self.input)
                        .leading_icon("icons/search.svg")
                        .disabled(self.disabled),
                )
                .label_width(px(100.0)),
            )
    }
}

#[gpui::test]
fn controlled_fields_preserve_text_and_ignore_disabled_clicks(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui::init(cx);
        ThemeManager::install(ThemeRegistry::builtins(), NTE, cx).unwrap();
    });
    let mut handles = None;
    let (_, cx) = cx.add_window_view(|w, cx| {
        let input = cx.new(|cx| InputState::new(w, cx));
        let view = cx.new(|_| Fixture {
            input: input.clone(),
            checked: false,
            disabled: false,
            changes: 0,
        });
        handles = Some((view.clone(), input));
        gpui::base::Root::new(view, w, cx)
    });
    let (view, input) = handles.unwrap();
    cx.run_until_parked();
    let switch = cx.debug_bounds("switch").unwrap();
    let check = cx.debug_bounds("check").unwrap();
    assert_eq!(switch.size.width, px(36.0));
    assert_eq!(check.size.width, px(16.0));
    cx.update(|w, cx| w.focus_next(cx));
    cx.run_until_parked();
    for (key, expected) in [("enter", true), ("space", false)] {
        cx.simulate_keystrokes(key);
        cx.simulate_event(KeyUpEvent {
            keystroke: Keystroke::parse(key).unwrap(),
        });
        cx.update(|_, cx| assert_eq!(view.read(cx).checked, expected));
    }
    cx.simulate_click(switch.center(), Default::default());
    cx.update(|_, cx| assert!(view.read(cx).checked));
    cx.simulate_click(check.center(), Default::default());
    cx.update(|_, cx| assert!(!view.read(cx).checked));
    let field = cx
        .debug_bounds(format!("text-input-{}", input.entity_id()).leak())
        .unwrap();
    assert_eq!(field.size.height, px(36.0));
    let padding = point(field.left() + px(3.0), field.center().y);
    cx.simulate_click(padding, Default::default());
    cx.update(|w, cx| assert!(input.focus_handle(cx).is_focused(w)));
    cx.simulate_input("abc");
    cx.simulate_keystrokes("backspace");
    cx.simulate_keystrokes("ctrl-a ctrl-c");
    assert_eq!(
        cx.read_from_clipboard().and_then(|item| item.text()),
        Some("ab".to_owned())
    );
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("模组名称".to_owned()));
    cx.simulate_keystrokes("ctrl-v");
    cx.update(|_, cx| assert_eq!(input.read(cx).value().as_ref(), "模组名称"));
    cx.simulate_keystrokes("ctrl-a ctrl-x");
    cx.update(|_, cx| assert_eq!(input.read(cx).value().as_ref(), ""));
    cx.simulate_input("ab");
    cx.update(|_, cx| {
        assert_eq!(input.read(cx).value().as_ref(), "ab");
        view.update(cx, |view, cx| {
            view.disabled = true;
            cx.notify();
        });
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("ctrl-v");
    cx.simulate_input("x");
    cx.update(|_, cx| assert_eq!(input.read(cx).value().as_ref(), "ab"));
    cx.simulate_keystrokes("backspace");
    cx.update(|w, cx| {
        assert_eq!(input.read(cx).value().as_ref(), "ab");
        w.blur(cx);
    });
    cx.simulate_click(padding, Default::default());
    cx.update(|w, cx| assert!(!input.focus_handle(cx).is_focused(w)));
    cx.simulate_click(switch.center(), Default::default());
    cx.simulate_click(check.center(), Default::default());
    cx.update(|_, cx| {
        assert_eq!(view.read(cx).changes, 4);
        assert_eq!(input.read(cx).value().as_ref(), "ab");
    });
}
