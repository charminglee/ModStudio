use super::{AssetBrowserState, RenderedAssetPreview, WorkbenchPage};
use crate::features::workbench::WorkbenchSubTab;
use gpui::{
    Context, HighlightStyle, InteractiveElement as _, IntoElement, ParentElement as _,
    ScrollStrategy, Styled as _, StyledText, Task, UniformListScrollHandle, div, px,
};
use modstudio_ui_kit::button::{Button, ButtonSize, ButtonVariant};
use modstudio_ui_kit::form::TextInput;
use modstudio_ui_kit::theme::ThemeManager;
use modstudio_workbench::blueprint_lex::{
    TokenKind, find_matching_lines, lex_blueprint_line, lex_json_line,
};
use std::sync::Arc;
use std::time::Duration;

pub(super) struct CodePreview {
    pub(super) name: String,
    pub(super) blueprint: bool,
    pub(super) lines: Arc<[String]>,
    pub(super) longest: usize,
}

#[derive(Default)]
pub(super) struct FindState {
    case_sensitive: bool,
    matches: Vec<usize>,
    cursor: usize,
    pub(super) pending: bool,
    task: Option<Task<()>>,
    scroll: UniformListScrollHandle,
}

impl FindState {
    pub(super) fn clear_document(&mut self) {
        *self = Self {
            case_sensitive: self.case_sensitive,
            ..Default::default()
        };
    }

    fn move_to(&mut self, previous: bool) {
        let count = self.matches.len();
        if count == 0 {
            return;
        }
        self.cursor = if previous {
            (self.cursor + count - 1) % count
        } else {
            (self.cursor + 1) % count
        };
        self.scroll
            .scroll_to_item_strict(self.matches[self.cursor], ScrollStrategy::Center);
    }
}

impl WorkbenchPage {
    pub(in crate::features::workbench) fn refresh_find(&mut self, cx: &mut Context<Self>) {
        let state = &mut self.assets;
        let RenderedAssetPreview::Code(code) = &state.preview else {
            return;
        };
        let find = &mut state.find;
        find.task = None;
        find.cursor = 0;
        find.matches.clear();
        let query = state.code_find_input.read(cx).value();
        find.pending = !query.is_empty();
        cx.notify();
        if !find.pending || !self.visible || self.tab != WorkbenchSubTab::Assets {
            return;
        }
        let lines = code.lines.clone();
        let sensitive = find.case_sensitive;
        find.task = Some(cx.spawn(async move |page, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(60))
                .await;
            let matches = cx
                .background_executor()
                .spawn(async move { find_matching_lines(&lines, &query, sensitive) })
                .await;
            let _ = page.update(cx, |page, cx| {
                let state = &mut page.assets.find;
                state.matches = matches;
                state.pending = false;
                if let Some(&first) = state.matches.first() {
                    state
                        .scroll
                        .scroll_to_item_strict(first, ScrollStrategy::Center);
                }
                cx.notify();
            });
        }));
    }
}

impl AssetBrowserState {
    pub(in crate::features::workbench) fn pause_reads(&mut self) {
        self.query_task = None;
        self.find.task = None;
    }
}

pub(super) fn render_code(
    code: &CodePreview,
    state: &AssetBrowserState,
    cx: &mut Context<WorkbenchPage>,
) -> impl IntoElement + use<> {
    let theme = ThemeManager::current(cx);
    let d = theme.dimensions;
    let colors = theme.colors;
    let ty = theme.typography;
    let find = &state.find;
    let count = find.matches.len();
    let current = find.matches.get(find.cursor).copied();
    let label = if find.pending {
        "正在查找……".to_string()
    } else if state.code_find_input.read(cx).value().is_empty() {
        format!("{}（共 {} 行）", code.name, code.lines.len())
    } else if count == 0 {
        "没有匹配行".to_string()
    } else {
        format!("{}／{count} 行", find.cursor + 1)
    };
    let case = Button::new("wb-find-case")
        .size(ButtonSize::Small)
        .label("区分大小写")
        .variant(if find.case_sensitive {
            ButtonVariant::Primary
        } else {
            ButtonVariant::Secondary
        })
        .on_click(cx.listener(|page, _, _, cx| {
            page.assets.find.case_sensitive = !page.assets.find.case_sensitive;
            page.refresh_find(cx);
        }));
    let nav = |id: &'static str, icon: &'static str, label: &'static str, previous: bool| {
        Button::new(id)
            .size(ButtonSize::Small)
            .icon_only(icon, label)
            .disabled(count == 0)
            .on_click(cx.listener(move |page, _, _, cx| {
                page.assets.find.move_to(previous);
                cx.notify();
            }))
    };
    let toolbar = div()
        .w_full()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_1()
        .px_2()
        .py_1()
        .bg(colors.surface_translucent)
        .border_b(d.border)
        .border_color(colors.rule)
        .child(
            div()
                .flex_1()
                .min_w(px(100.))
                .max_w(px(260.))
                .child(TextInput::new(&state.code_find_input)),
        )
        .child(case)
        .child(nav("wb-find-prev", "icons/arrow-up.svg", "上一处", true))
        .child(nav("wb-find-next", "icons/arrow-down.svg", "下一处", false))
        .child(
            div()
                .text_xs()
                .truncate()
                .text_color(colors.text_muted)
                .child(label),
        );
    let lines = code.lines.clone();
    let blueprint = code.blueprint;
    let rows = gpui::uniform_list("wb-code-preview-scroll", lines.len(), move |range, _, _| {
        range
            .map(|idx| {
                let text = &lines[idx];
                let tokens = if blueprint {
                    lex_blueprint_line(text)
                } else {
                    lex_json_line(text)
                };
                let mut offset = 0;
                let highlights = tokens.into_iter().filter_map(|token| {
                    let start = offset;
                    offset += token.text.len();
                    let color = match token.kind {
                        TokenKind::Keyword | TokenKind::BoolOrNull => colors.syntax_keyword,
                        TokenKind::TypeName | TokenKind::Property => colors.syntax_property,
                        TokenKind::Function => colors.syntax_function,
                        TokenKind::LabelOrOp | TokenKind::Number => colors.syntax_number,
                        TokenKind::String => colors.syntax_string,
                        TokenKind::Comment => colors.syntax_comment,
                        TokenKind::Plain => return None,
                    };
                    Some((
                        start..offset,
                        HighlightStyle {
                            color: Some(color),
                            ..Default::default()
                        },
                    ))
                });
                div()
                    .debug_selector(move || format!("wb-code-line-{idx}"))
                    .flex()
                    .items_center()
                    .gap_2()
                    .h(px(22.))
                    .pr_3()
                    .bg(if Some(idx) == current {
                        colors.highlight
                    } else {
                        colors.canvas
                    })
                    .font_family(ty.mono_family)
                    .text_size(ty.mono)
                    .text_color(colors.text)
                    .whitespace_nowrap()
                    .child(
                        div()
                            .flex_shrink_0()
                            .w(px(54.))
                            .text_right()
                            .text_color(colors.text_muted)
                            .child((idx + 1).to_string()),
                    )
                    .child(StyledText::new(text.clone()).with_highlights(highlights))
            })
            .collect()
    })
    .with_width_from_item(Some(code.longest))
    .with_horizontal_sizing_behavior(gpui::ListHorizontalSizingBehavior::Unconstrained)
    .track_scroll(&find.scroll)
    .size_full();
    div()
        .flex()
        .flex_col()
        .size_full()
        .min_w_0()
        .child(toolbar)
        .child(
            div()
                .flex_1()
                .min_h_0()
                .min_w_0()
                .bg(colors.canvas)
                .child(rows),
        )
}
