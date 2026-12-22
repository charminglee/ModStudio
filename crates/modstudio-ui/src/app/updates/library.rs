use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Context,
    InteractiveElement as _,
    KeyDownEvent,
    ParentElement as _,
    Role,
    ScrollStrategy,
    StatefulInteractiveElement as _,
    Styled as _,
    UniformListScrollHandle,
    Window,
    div,
    uniform_list,
};
use modstudio_mods::ModInfo;
use modstudio_ui_kit::feedback::Dialog;
use modstudio_ui_kit::form::TextInput;
use modstudio_ui_kit::theme::ThemeManager;

use super::{FileChoices, ModStudioApp, VersionTarget, community_id};
use crate::assets::svg_icon;
use crate::features::library::LibraryPage;

#[derive(Debug, Clone, Default)]

pub(crate) struct LibraryPicker {
    pub(super) id: u64,
    pub(super) selected: Option<(usize, Rc<ModInfo>)>,
    name: String,
    matches: Option<Rc<[usize]>>,
    scroll: UniformListScrollHandle,
    empty: &'static str,
}

impl LibraryPicker {
    pub(super) fn new(id: u64, name: String) -> Self {

        Self {
            id,
            name,
            ..Self::default()
        }
    }

    fn filter(&mut self, library: &LibraryPage, query: &str) {

        let query = query.trim().to_lowercase();

        self.selected = None;

        self.scroll.scroll_to_item_strict(0, ScrollStrategy::Top);

        if query.is_empty() {

            self.matches = None;

            return;
        }

        self.matches = Some(
            library
                .mods
                .iter()
                .enumerate()
                .filter(|(_, item)| item.name.to_lowercase().contains(&query))
                .filter(|(_, item)| item.source_url.is_none() || community_id(item).is_some())
                .map(|(index, _)| index)
                .collect(),
        );

        self.empty = if library.backups_unavailable {

            "模组库暂不可用，请检查备份目录或重新扫描。"
        } else if library.mods.is_empty() {

            "模组库中还没有模组。"
        } else {

            "没有匹配的模组，请尝试其他名称。"
        };
    }

    fn select(&mut self, row: usize, item: &ModInfo, files: &mut FileChoices) {

        if self.selected.as_ref().is_some_and(|(current, _)| *current == row) {

            return;
        }

        if self.selected.is_some() || !matches!(files, FileChoices::Ready { selected: Some(_), .. }) {

            files.select_archive(item.archive_md5.as_deref());
        }

        self.selected = Some((row, Rc::new(item.clone())));

        self.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
    }

    pub(super) fn render(&self, input: TextInput, interactive: bool, cx: &Context<ModStudioApp>) -> Dialog {

        let theme = ThemeManager::current(cx);

        let d = theme.dimensions;

        let colors = theme.colors;

        let ty = theme.typography;

        let search = div().flex().items_center().gap(d.gap).child(
            div()
                .flex_1()
                .min_w_0()
                .capture_key_down(cx.listener(ModStudioApp::navigate_library_results))
                .child(input.leading_icon("icons/search.svg")),
        );

        let mut dialog =
            Dialog::new("link-library", "关联至模组库").subtitle(format!("{}　·　ID {}", self.name, self.id));

        let Some(matches) = self.matches.clone() else {

            return dialog.body(search);
        };

        dialog = dialog.body(
            search.child(
                div()
                    .text_size(ty.caption)
                    .text_color(colors.inverse_text_muted)
                    .child(format!("{} 项", matches.len())),
            ),
        );

        let row_height = d.control_height + d.small_gap;

        let list = div()
            .id("link-library-list")
            .role(Role::ListBox)
            .aria_label("模组库搜索结果")
            .flex_shrink_0()
            .text_size(ty.label)
            .text_color(colors.inverse_body);

        if matches.is_empty() {

            return dialog.body(list.debug_selector(|| "link-library-empty".into()).child(self.empty));
        }

        let list = list
            .debug_selector(|| "link-library-list".into())
            .h(row_height * matches.len().min(5) as f32);

        let selected = self.selected.as_ref().map(|(row, _)| *row);

        let results = uniform_list(
            "link-library-results",
            matches.len(),
            cx.processor(move |app, range: std::ops::Range<usize>, _, cx| {

                let library = app.pages.library.read(cx);

                range
                    .filter_map(|row| {

                        let index = matches[row];

                        let item = library.mods.get(index)?;

                        let checked = selected == Some(row);

                        let name = item.name.clone();

                        let fg = if checked { colors.canvas } else { colors.inverse_body };

                        let choose = cx.listener(move |app, _: &gpui::ClickEvent, _, cx| {

                            let library = app.pages.library.read(cx);

                            if let Some(item) = library.mods.get(index).filter(|m| m.name == name)
                                && let Some((picker, files)) = app.library_picker_mut()
                                && picker.matches.as_ref().and_then(|rows| rows.get(row)) == Some(&index)
                            {

                                picker.select(row, item, files);

                                cx.notify();
                            }
                        });

                        let option = div()
                            .id(("link-library-item", index))
                            .debug_selector(move || format!("link-library-item-{index}"))
                            .role(Role::ListBoxOption)
                            .aria_label(item.name.clone())
                            .aria_selected(checked)
                            .size_full()
                            .flex()
                            .items_center()
                            .gap(d.gap)
                            .px(d.gap)
                            .rounded(d.control_radius)
                            .bg(if checked { colors.accent } else { colors.inverse_header })
                            .text_color(fg)
                            .when(interactive, |el| {

                                el.cursor_pointer()
                                    .focusable()
                                    .tab_stop(true)
                                    .focus_visible(move |style| style.shadow(d.focus_ring(colors.canvas)))
                                    .when(!checked, |el| el.hover(|style| style.bg(colors.inverse_control_hover)))
                                    .on_click(choose)
                            })
                            .child(div().flex_1().min_w_0().truncate().child(item.name.clone()))
                            .when_some(community_id(item), |el, id| {

                                el.child(div().text_size(ty.caption).child(format!("已关联 ID {id}")))
                            })
                            .when(checked, |el| el.child(svg_icon("icons/check.svg", 15., fg)));

                        Some(div().h(row_height).pb(d.small_gap).child(option))
                    })
                    .collect()
            }),
        )
        .track_scroll(&self.scroll)
        .size_full();

        dialog = dialog.body(list.child(results));

        if let Some((_, item)) = &self.selected
            && let Some(id) = community_id(item)
            && id != self.id
        {

            dialog = dialog.notice(format!("确认后将替换「{}」原有的关联（ID {id}）。", item.name));
        }

        dialog
    }
}

impl ModStudioApp {
    fn library_picker_mut(&mut self) -> Option<(&mut LibraryPicker, &mut FileChoices)> {

        let (VersionTarget::Library(picker), files) = self.version_selection_mut()? else {

            return None;
        };

        Some((picker, files))
    }

    pub(crate) fn filter_library_targets(&mut self, cx: &mut Context<Self>) {

        let library = self.pages.library.read(cx);

        let query = self.modal.text_input.read(cx).value();

        if let Some((picker, files)) = self.library_picker_mut() {

            if picker.selected.is_some() {

                files.select_archive(None);
            }

            picker.filter(library, &query);

            cx.notify();
        }
    }

    fn navigate_library_results(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {

        if event.keystroke.modifiers.modified() || self.modal.text_input.read(cx).is_composing() {

            return;
        }

        let library = self.pages.library.read(cx);

        let Some((picker, files)) = self.library_picker_mut() else {

            return;
        };

        let matches = picker.matches.as_deref().unwrap_or_default();

        let Some(last) = matches.len().checked_sub(1) else {

            return;
        };

        let current = picker.selected.as_ref().map(|(row, _)| *row);

        let row = match event.keystroke.key.as_str() {
            "up" => current.map_or(last, |i| i.saturating_sub(1)),
            "down" => current.map_or(0, |i| (i + 1).min(last)),
            _ => return,
        };

        if let Some(item) = library.mods.get(matches[row]) {

            picker.select(row, item, files);

            window.prevent_default();

            cx.stop_propagation();

            cx.notify();
        }
    }
}
