use std::rc::Rc;
use std::sync::mpsc::Sender;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Context,
    InteractiveElement as _,
    ParentElement as _,
    StatefulInteractiveElement as _,
    Styled as _,
    div,
    px,
};
use modstudio_community::rich_html::{RichBlock, build_update_translation_html, parse_safe_html};
use modstudio_community::{GameBananaMod, GameBananaUpdate};
use modstudio_core::cache::format_bytes;
use modstudio_mods::ModInfo;
use modstudio_mods::repository::updates::{UpdateChoice, set_association};
use modstudio_ui_kit::button::{Button, ButtonVariant};
use modstudio_ui_kit::feedback::Dialog;
use modstudio_ui_kit::form::TextInput;
use modstudio_ui_kit::theme::{ResolvedTheme, ThemeManager};
use uuid::Uuid;

use super::search::ModSearch;
use super::{DownloadFile, LibraryPicker, ModStudioApp, community_id};
use crate::features::community::{DetailRequest, format_unix_timestamp, render_rich_blocks};

#[cfg(test)]
#[path = "../../tests/app/updates/dialog.rs"]
mod tests;

#[derive(Debug, Clone)]
pub(crate) struct Review {
    pub name:    String,
    pub warning: String,
    pub result:  Sender<UpdateChoice>,
}

impl Review {
    pub(crate) fn request(sender: tokio::sync::oneshot::Sender<Self>, name: String, warning: String) -> UpdateChoice {

        let (result, choice) = std::sync::mpsc::channel();

        if sender.send(Self { name, warning, result }).is_err() {

            return UpdateChoice::Skip;
        }

        choice.recv().unwrap_or(UpdateChoice::Skip)
    }

    pub(super) fn resolve(&self, choice: UpdateChoice) {
        let _ = self.result.send(choice);
    }
}

#[derive(Debug, Clone)]
pub(crate) enum FileChoices {
    Empty,
    Invalid,
    Loading(Uuid),
    Failed(String),
    Ready {
        profile:  Rc<GameBananaMod>,
        selected: Option<usize>,
        mark:     Option<String>,
        scroll:   gpui::ScrollHandle,
    },
}

impl FileChoices {
    pub(super) fn select_archive(&mut self, archive_md5: Option<&str>) {

        if let Self::Ready {
            profile,
            selected,
            scroll,
            ..
        } = self
        {

            *selected = profile
                .files
                .iter()
                .chain(&profile.archived_files)
                .position(|file| file.matches_archive(archive_md5));

            scroll.scroll_to_item(selected.unwrap_or_default());
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct ReleaseNote {
    title:      String,
    blocks:     Vec<RichBlock>,
    categories: Vec<String>,
}

impl ReleaseNote {
    fn render(&self, index: usize, theme: &ResolvedTheme) -> impl gpui::IntoElement + use<> {
        let d = theme.dimensions;
        let colors = theme.colors;
        let ty = theme.typography;
        let key = format!("version-note-{index}");
        let section = div()
            .debug_selector(|| key.clone())
            .flex_shrink_0()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(d.gap)
            .when(index > 0, |row| {
                row.pt(d.block_gap).border_t(d.border).border_color(colors.inverse_rule)
            })
            .child(
                div()
                    .text_size(ty.emphasis)
                    .font_weight(ty.semibold)
                    .text_color(colors.canvas)
                    .child(self.title.clone()),
            );
        if self.blocks.is_empty() {
            section.child("作者没有填写更新说明。")
        } else {
            section.child(render_rich_blocks(theme, &self.blocks, &key, Some(&self.categories), None))
        }
    }
}

#[derive(Debug, Clone)]

pub(crate) enum VersionTarget {
    Switch(Rc<ModInfo>),
    Manage {
        item:   Rc<ModInfo>,
        search: Option<ModSearch>,
    },
    Library(LibraryPicker),
}

impl VersionTarget {
    pub(super) fn item(&self) -> Option<&ModInfo> {

        match self {
            Self::Switch(item) | Self::Manage { item, .. } => Some(item),
            Self::Library(picker) => picker.selected.as_ref().map(|(_, item)| item.as_ref()),
        }
    }

    pub(super) fn mod_id(&self, input: &str) -> Option<u64> {

        match self {
            Self::Manage {
                search: Some(search), ..
            } => search.selected_id(input),
            Self::Manage { search: None, .. } => input.trim().parse::<u64>().ok().filter(|id| *id > 0),
            Self::Switch(item) => community_id(item),
            Self::Library(picker) => Some(picker.id),
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) enum VersionDialog {
    Select {
        target: VersionTarget,
        files:  FileChoices,
    },
    Notes {
        ticket: Uuid,
        plan:   Option<Rc<(ModInfo, DownloadFile)>>,
        notes:  DetailRequest<Vec<ReleaseNote>>,
    },
    Batch(Rc<Vec<(ModInfo, DownloadFile)>>),
    Review(Review),
}

pub(super) fn release_notes(updates: Vec<GameBananaUpdate>, version: Option<&str>) -> Vec<ReleaseNote> {
    let mut sections = Vec::new();
    for update in updates {
        let number = update.version.trim();
        if version.is_some_and(|v| v.is_empty() || !v.eq_ignore_ascii_case(number)) {
            continue;
        }
        let name = update.name.trim();
        let title = match (number, name) {
            ("", "") => "模组更新".to_owned(),
            ("", name) => name.to_owned(),
            (number, "") => number.to_owned(),
            _ if number.eq_ignore_ascii_case(name) => name.to_owned(),
            _ => format!("{number}  ·  {name}"),
        };
        let html = build_update_translation_html(&update.description, &update.changes);
        sections.push(ReleaseNote {
            title,
            blocks: parse_safe_html(&html),
            categories: update.changes.into_iter().map(|change| change.category).collect(),
        });
    }
    sections
}

impl VersionDialog {
    pub(crate) fn can_confirm(&self) -> bool {

        match self {
            Self::Select { target, files } => {
                target.item().is_some() && matches!(files, FileChoices::Ready { selected: Some(_), .. })
            },
            _ => true,
        }
    }

    pub(crate) fn render(
        &self,
        interactive: bool,
        input: TextInput,
        cancel: Button,
        cx: &Context<ModStudioApp>,
    ) -> Dialog {
        let theme = ThemeManager::current(cx);
        let d = theme.dimensions;
        let colors = theme.colors;
        let ty = theme.typography;
        let confirm = |label: &'static str| {
            Button::new("version-confirm")
                .variant(ButtonVariant::Primary)
                .label(label)
                .disabled(!interactive || !self.can_confirm())
                .on_click(cx.listener(|app, _, window, cx| app.confirm_modal(window, cx)))
        };

        match self {
            Self::Select { target, files } => {
                let mut dialog = if let VersionTarget::Manage { item, search } = target {
                    let linked = community_id(item).is_some();
                    let item = item.clone();
                    Dialog::new("version-link", if linked { "管理社区关联" } else { "关联社区模组" })
                        .description(format!(
                            "在 GameBanana 搜索模组名称或输入 ID，为「{}」选择对应的文件。确认后只保存关联，不下载文件。",
                            item.name
                        ))
                        .body(input.leading_icon("icons/search.svg").invalid(matches!(files, FileChoices::Invalid)))
                        .when_some(search.as_ref(), |dialog, search| {
                            dialog.body(search.render(interactive, cx))
                        })
                        .action(cancel)
                        .when(linked, |dialog| {
                            dialog.action(
                                Button::new("version-unlink")
                                    .label("解除关联")
                                    .disabled(!interactive)
                                    .on_click(cx.listener(move |app, _, _, cx| {
                                        app.close_modal(cx);
                                        app.save_version_change(
                                            (*item).clone(),
                                            "已解除社区关联。",
                                            |paths, item| set_association(paths, item, None),
                                            cx,
                                        );
                                    })),
                            )
                        })
                } else if let VersionTarget::Library(picker) = target {
                    picker.render(input, interactive, cx).action(cancel)
                } else {
                    Dialog::new("version-select", "切换版本").action(cancel)
                };
                let submit = confirm(if matches!(target, VersionTarget::Switch(_)) {
                    "确认切换"
                } else {
                    "确认关联"
                });
                let (profile, selected, mark, scroll) = match files {
                    FileChoices::Empty => return dialog.action(submit),
                    FileChoices::Invalid => {
                        return dialog.notice("请输入有效的正整数 ID。").action(submit);
                    },
                    FileChoices::Loading(_) => {
                        return dialog
                            .body(div().text_size(ty.label).child("正在读取社区文件……"))
                            .action(submit);
                    },
                    FileChoices::Failed(message) => {
                        return dialog.notice(message.clone()).action(
                            Button::new("version-retry")
                                .label("重试")
                                .disabled(!interactive)
                                .on_click(cx.listener(|app, _, _, cx| app.load_version_files(true, cx))),
                        );
                    },
                    FileChoices::Ready { profile, selected, mark, scroll } => (profile, selected, mark, scroll),
                };
                if let VersionTarget::Manage { search, .. } = target {
                    if search.is_none() {
                        dialog = dialog.body(
                            div()
                                .text_size(ty.body)
                                .font_weight(ty.semibold)
                                .child(profile.name.clone()),
                        );
                    }
                } else if matches!(target, VersionTarget::Switch(_)) {
                    dialog = dialog
                        .subtitle(profile.name.clone())
                        .description("选择要从 GameBanana 下载的文件。");
                } else {
                    dialog = dialog.body(
                        div()
                            .text_size(ty.label)
                            .text_color(colors.inverse_body)
                            .child("选择对应的社区文件。确认后只保存关联，不下载文件。"),
                    );
                }
                let from_community = matches!(target, VersionTarget::Library(_));
                let mut rows = div()
                    .id("version-list")
                    .track_scroll(scroll)
                    .role(gpui::Role::ListBox)
                    .aria_label("社区文件")
                    .max_h(px(if from_community { 144. } else { 288. }))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(d.small_gap);
                let local = target.item().and_then(|item| item.gamebanana.as_ref());
                for (idx, file) in profile.files.iter().chain(&profile.archived_files).enumerate() {
                    let checked = *selected == Some(idx);
                    let current = local.is_some_and(|local| {
                        local.mod_id == profile.id
                            && local.file_id == file.id
                            && local
                                .md5
                                .as_ref()
                                .zip(file.md5.as_ref())
                                .is_none_or(|(a, b)| a.eq_ignore_ascii_case(b))
                    });
                    let mut meta = Vec::new();
                    if from_community && checked {
                        meta.push("已选文件".to_string());
                    }
                    if current {
                        meta.push("当前版本".to_string());
                    } else if mark.as_deref() == Some(&file.id) {
                        meta.push("上次下载".to_string());
                    }
                    if file.archived {
                        meta.push("归档".to_string());
                    }
                    if !file.version.is_empty() {
                        meta.push(file.version.clone());
                    }
                    meta.push(format_bytes(file.size_bytes));
                    meta.push(format_unix_timestamp(file.uploaded_at));
                    rows = rows.child(
                        div()
                            .id(("version-file", idx))
                            .debug_selector(move || format!("version-file-{idx}"))
                            .role(gpui::Role::ListBoxOption)
                            .aria_label(file.name.clone())
                            .aria_selected(checked)
                            .flex_shrink_0()
                            .rounded(d.control_radius)
                            .p_2()
                            .flex()
                            .flex_col()
                            .gap(d.compact_gap)
                            .bg(if checked { colors.accent } else { colors.inverse_header })
                            .text_color(if checked { colors.canvas } else { colors.inverse_body })
                            .when(interactive, |row| {
                                row.cursor_pointer()
                                    .focusable()
                                    .tab_stop(true)
                                    .focus_visible(move |style| style.shadow(d.focus_ring(colors.canvas)))
                                    .on_click(cx.listener(move |app, _, _, cx| {
                                        if let Some((_, FileChoices::Ready { selected, .. })) =
                                            app.version_selection_mut()
                                        {
                                            *selected = Some(idx);
                                            cx.notify();
                                        }
                                    }))
                            })
                            .child(
                                div()
                                    .text_size(ty.label)
                                    .font_weight(ty.semibold)
                                    .child(file.name.clone()),
                            )
                            .child(div().text_size(ty.caption).child(meta.join("  ·  "))),
                    );
                }
                dialog.body(rows).action(submit)
            },
            Self::Notes { plan, notes, .. } => {
                let content = div()
                    .id("version-notes")
                    .when(plan.is_some(), |el| el.max_h(px(172.)).overflow_y_scroll())
                    .text_size(ty.label)
                    .text_color(colors.inverse_body);
                let notes = match notes {
                    DetailRequest::Loading => content.child("正在读取更新日志……"),
                    DetailRequest::Error(message) => content.child(message.clone()),
                    DetailRequest::Ready(entries) if entries.is_empty() => content.child("暂无对应的更新日志。"),
                    DetailRequest::Ready(entries) => content.child(
                        div()
                            .w_full()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(d.block_gap)
                            .children(entries.iter().enumerate().map(|(index, entry)| entry.render(index, theme))),
                    ),
                };
                let Some((item, file)) = plan.as_deref() else {
                    return Dialog::new("version-history", "更新日志")
                        .body(notes)
                        .action(confirm("关闭"));
                };
                let old = item.gamebanana.as_ref().map_or("未知版本", |v| v.label());
                let next = file.version().filter(|v| !v.is_empty()).unwrap_or(&file.name);
                let size = file.size.map(format_bytes).unwrap_or_else(|| "未知".into());
                Dialog::new("version-update", "更新模组")
                    .subtitle(item.name.clone())
                    .body(
                        div()
                            .text_size(ty.body)
                            .child(format!("{old} → {next}\n{}\n下载大小　{size}", file.name)),
                    )
                    .body(div().text_size(ty.label).font_weight(ty.bold).child("更新日志"))
                    .body(notes)
                    .action(cancel)
                    .action(confirm("确认更新"))
            },
            Self::Batch(plans) => {
                let total = plans.iter().filter_map(|(_, file)| file.size).sum::<u64>();
                let mut rows = div()
                    .id("version-batch-rows")
                    .max_h(px(240.))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(d.gap);
                for (item, file) in plans.iter() {
                    let old = item.gamebanana.as_ref().map_or("未知版本", |v| v.label());
                    let next = file.version().filter(|v| !v.is_empty()).unwrap_or(&file.name);
                    rows = rows.child(
                        div()
                            .flex_shrink_0()
                            .text_size(ty.label)
                            .child(format!("{}　{old} → {next}", item.name)),
                    );
                }
                Dialog::new("version-batch", "全部更新")
                    .description(format!(
                        "当前游戏共 {} 个模组，下载大小 {}。",
                        plans.len(),
                        format_bytes(total)
                    ))
                    .body(rows)
                    .notice("需要确认的模组将跳过，可在下载任务中查看原因。")
                    .action(cancel)
                    .action(confirm("确认更新"))
            },
            Self::Review(review) => {
                let Review { name, warning, result } = review.clone();
                Dialog::new("version-review", "确认替换模组")
                    .subtitle(name)
                    .description(warning)
                    .body(
                        div()
                            .text_size(ty.body)
                            .text_color(colors.inverse_warning)
                            .child("继续替换将覆盖当前模组的源文件。"),
                    )
                    .action(cancel)
                    .action(
                        Button::new("version-copy")
                            .label("作为新模组导入")
                            .disabled(!interactive)
                            .on_click(cx.listener(move |app, _, _, cx| {
                                let _ = result.send(UpdateChoice::ImportCopy);
                                app.close_modal(cx);
                            })),
                    )
                    .action(confirm("继续替换"))
            },
        }
    }
}
