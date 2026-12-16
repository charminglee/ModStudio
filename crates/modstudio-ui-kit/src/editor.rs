use std::ops::Range;
use std::rc::{Rc, Weak};

use crate::theme::{ResolvedTheme, ThemeManager};
use gpui::component::input::{
    Editor, EditorState, GutterStyle, TextDecoration, TextDecorationCollection,
};
use gpui::{
    App, AppContext as _, Entity, FontStyle, HighlightStyle, IntoElement, ParentElement as _,
    Pixels, RenderOnce, SharedString, Styled as _, UnderlineStyle, Window, div,
};

#[cfg(test)]
#[path = "tests/editor.rs"]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Syntax {
    Comment,
    Keyword,
    Property,
    String,
    Invalid,
}

pub struct CodeDocument {
    input: Entity<EditorState>,
    decorations: TextDecorationCollection,
    spans: Vec<(Range<usize>, Syntax)>,
    applied: Weak<ResolvedTheme>,
}

impl CodeDocument {
    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        let input = cx.new(|cx| EditorState::new(window, cx).soft_wrap(false));
        let decorations = input.update(cx, |state, cx| {
            state.create_decorations_collection(Vec::new(), cx)
        });
        Self {
            input,
            decorations,
            spans: Vec::new(),
            applied: Weak::new(),
        }
    }

    pub fn input(&self) -> &Entity<EditorState> {
        &self.input
    }

    /// 文本改变后按新文本的 UTF-8 字节区间更新，换色时复用区间。
    pub fn set_highlights(&mut self, spans: Vec<(Range<usize>, Syntax)>) {
        self.spans = spans;
        self.applied = Weak::new();
    }

    fn sync(&mut self, cx: &mut App) {
        let theme = ThemeManager::snapshot(cx);
        let current = Rc::downgrade(&theme);
        if self.applied.ptr_eq(&current) {
            return;
        }
        let c = theme.colors;
        let marks = self
            .spans
            .iter()
            .map(|(range, kind)| {
                let mut style = HighlightStyle::default();
                style.color = Some(match kind {
                    Syntax::Comment => {
                        style.font_style = Some(FontStyle::Italic);
                        c.syntax_comment
                    }
                    Syntax::Keyword => {
                        style.font_weight = Some(theme.typography.bold);
                        c.syntax_keyword
                    }
                    Syntax::Property => c.syntax_property,
                    Syntax::String => c.syntax_string,
                    Syntax::Invalid => {
                        style.underline = Some(UnderlineStyle {
                            thickness: theme.dimensions.border,
                            wavy: true,
                            color: Some(c.accent),
                        });
                        c.accent
                    }
                });
                TextDecoration::new(range.clone(), style)
            })
            .collect();
        self.decorations.set(marks, cx);
        self.applied = current;
    }
}

#[derive(IntoElement)]
pub struct CodeEditor {
    input: Entity<EditorState>,
    label: SharedString,
    height: Pixels,
    disabled: bool,
}

impl CodeEditor {
    pub fn new(document: &mut CodeDocument, label: impl Into<SharedString>, cx: &mut App) -> Self {
        document.sync(cx);
        Self {
            input: document.input.clone(),
            label: label.into(),
            height: ThemeManager::current(cx).typography.editor_line * 10.0,
            disabled: false,
        }
    }

    pub fn height(mut self, height: Pixels) -> Self {
        self.height = height;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl RenderOnce for CodeEditor {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = ThemeManager::current(cx);
        let d = theme.dimensions;
        let c = theme.colors;
        div()
            .rounded(d.panel_radius)
            .overflow_hidden()
            .bg(c.surface)
            .border(d.border)
            .border_color(c.rule)
            .p(d.compact_gap)
            .child(
                Editor::new(&self.input)
                    .h(self.height)
                    .w_full()
                    .disabled(self.disabled)
                    .appearance(false)
                    .text_size(theme.typography.mono)
                    .line_height(theme.typography.editor_line)
                    .gutter_style(GutterStyle::default().with_line_number_color(c.syntax_comment))
                    .aria_label(self.label),
            )
    }
}
