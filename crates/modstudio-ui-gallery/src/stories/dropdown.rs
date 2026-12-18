#[cfg(test)]
#[path = "../tests/stories/dropdown.rs"]
mod tests;

use super::panel;
use crate::app::Gallery;
use gpui::{Context, IntoElement, ParentElement as _, Styled as _, div};
use modstudio_ui_kit::button::Button;
use modstudio_ui_kit::dropdown::{Dropdown, DropdownMenu};
use modstudio_ui_kit::theme::ResolvedTheme;

#[derive(Default)]
pub struct DropdownStory {
    sort: usize,
    fields: Vec<usize>,
}

impl DropdownStory {
    pub fn render(&self, theme: &ResolvedTheme, cx: &Context<Gallery>) -> impl IntoElement + use<> {
        let sorts = [
            ("名称", "icons/arrow-down-a-z.svg"),
            ("修改时间", "icons/clock.svg"),
            ("文件大小", "icons/file.svg"),
        ];
        let fields = ["作者", "版本", "更新日期"];
        let mut sort = DropdownMenu::single(
            "sort",
            self.sort,
            cx.listener(|this, &next, _, cx| {
                this.dropdown.sort = next;
                cx.notify();
            }),
        );
        let mut columns = DropdownMenu::multiple(
            "columns",
            self.fields.clone(),
            cx.listener(|this, next: &[usize], _, cx| {
                this.dropdown.fields = next.to_vec();
                cx.notify();
            }),
        )
        .clearable();
        for (i, (label, icon)) in sorts.into_iter().enumerate() {
            sort = sort.option_with_icon(format!("sort-{i}"), label, i, icon);
        }
        for (i, label) in fields.into_iter().enumerate() {
            columns = columns.option(format!("column-{i}"), label, i);
        }
        let current = sorts[self.sort].0;
        let count = format!("已选 {} 项", self.fields.len());
        let summary = self
            .fields
            .iter()
            .map(|&i| fields[i])
            .collect::<Vec<_>>()
            .join("、");
        div()
            .flex()
            .gap(theme.dimensions.padding)
            .child(
                panel(theme, "单选")
                    .flex_1()
                    .items_start()
                    .child(
                        Dropdown::new(
                            Button::new("sort-trigger").label(current),
                            format!("排序方式，{current}"),
                        )
                        .menu(sort, theme),
                    )
                    .child(format!("按{current}排序")),
            )
            .child(
                panel(theme, "多选")
                    .flex_1()
                    .items_start()
                    .child(
                        Dropdown::new(
                            Button::new("columns-trigger").label(count.clone()),
                            format!("附加列，{count}"),
                        )
                        .menu(columns, theme),
                    )
                    .child(if summary.is_empty() {
                        "未显示附加列".to_string()
                    } else {
                        format!("显示{summary}")
                    }),
            )
    }
}
