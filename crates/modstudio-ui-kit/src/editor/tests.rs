use super::*;
use crate::theme::{ThemeId, fixture};
use gpui::{Context, Focusable as _, Render, TestAppContext, px};
use std::time::Duration;

struct Fixture {
    document: CodeDocument,
    disabled: bool,
}

impl Render for Fixture {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        CodeEditor::new(&mut self.document, "编辑示例", cx)
            .height(px(160.))
            .disabled(self.disabled)
    }
}

#[gpui::test]
fn editor_recolors_existing_ranges_without_replacing_the_selection_or_history(
    cx: &mut TestAppContext,
) {
    let other = ThemeId("test");
    cx.update(|cx| {
        gpui::init(cx);
        let mut registry = fixture::registry();
        let mut target = fixture::definition();
        target.id = other;
        target.colors.syntax_string = target.colors.success;
        registry.register(target).unwrap();
        ThemeManager::install(registry, fixture::BASE, cx).unwrap();
    });
    let mut handles = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let document = CodeDocument::new(window, cx);
        let input = document.input().clone();
        let view = cx.new(|_| Fixture {
            document,
            disabled: false,
        });
        handles = Some((view.clone(), input));
        gpui::base::Root::new(view, window, cx)
    });
    let (view, input) = handles.unwrap();
    cx.update(|w, cx| w.focus(&input.focus_handle(cx), cx));
    cx.simulate_input("a=中文");
    cx.update(|w, cx| {
        input.update(cx, |state, cx| state.set_selected_range(2..8, cx));
        view.update(cx, |view, cx| {
            view.document
                .set_highlights(vec![(0..1, Syntax::Property), (2..8, Syntax::String)]);
            cx.notify();
        });
        ThemeManager::switch_to(other, w, cx).unwrap();
    });
    for _ in 0..5 {
        cx.update(|w, cx| {
            cx.background_executor()
                .advance_clock(Duration::from_millis(100));
            w.simulate_next_frame(cx);
        });
        cx.run_until_parked();
        cx.update(|w, cx| {
            let document = &view.read(cx).document;
            assert!(
                document
                    .applied
                    .ptr_eq(&Rc::downgrade(&ThemeManager::snapshot(cx)))
            );
            assert_eq!(document.decorations.get_ranges(cx), vec![0..1, 2..8]);
            assert_eq!(input.read(cx).selected_range(), 2..8);
            assert_eq!(input.read(cx).selected_value().as_ref(), "中文");
            assert!(input.focus_handle(cx).is_focused(w));
        });
    }
    cx.update(|_, cx| assert_eq!(ThemeManager::current(cx).id, other));
    cx.simulate_input("改");
    cx.update(|_, cx| assert_eq!(input.read(cx).value().as_ref(), "a=改"));
    cx.simulate_keystrokes("ctrl-z");
    cx.update(|_, cx| {
        assert_eq!(input.read(cx).value().as_ref(), "a=中文");
        view.update(cx, |view, cx| {
            view.disabled = true;
            cx.notify();
        });
    });
    cx.run_until_parked();
    cx.simulate_input("x");
    cx.simulate_keystrokes("backspace");
    cx.update(|_, cx| assert_eq!(input.read(cx).value().as_ref(), "a=中文"));
}
