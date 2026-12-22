use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Context,
    InteractiveElement as _,
    IntoElement,
    ParentElement as _,
    Role,
    StatefulInteractiveElement as _,
    Styled as _,
    div,
    px,
};
use modstudio_community::gamebanana::{ModSearchHit, search_mods};
use modstudio_core::logger::AppLogger;
use modstudio_ui_kit::button::{Button, ButtonSize};
use modstudio_ui_kit::theme::ThemeManager;
use uuid::Uuid;

use super::{DetailRequest, FileChoices, ModStudioApp, Session, VersionTarget};

#[cfg(test)]
#[path = "../../tests/app/updates/search.rs"]
mod tests;

#[derive(Debug, Clone)]

pub(crate) struct ModSearch {
    ticket:   Uuid,
    query:    String,
    page:     u32,
    results:  DetailRequest<(Vec<ModSearchHit>, Option<u32>)>,
    selected: Option<usize>,
}

impl ModSearch {
    pub(super) fn selected_id(&self, input: &str) -> Option<u64> {

        let DetailRequest::Ready(results) = &self.results else {

            return None;
        };

        let hit = results.0.get(self.selected?)?;

        (self.query == input.trim()).then_some(hit.id)
    }

    pub(super) fn render(&self, interactive: bool, cx: &Context<ModStudioApp>) -> impl IntoElement+use<> {

        let theme = ThemeManager::current(cx);

        let d = theme.dimensions;

        let colors = theme.colors;

        let ty = theme.typography;

        let ticket = self.ticket;

        let page = self.page;

        let body = div().text_color(colors.inverse_body);

        let go_to = |id: &'static str, label: &'static str, target: u32| {

            Button::new(id)
                .label(label)
                .size(ButtonSize::Small)
                .disabled(!interactive)
                .on_click(cx.listener(move |app, _, _, cx| {
                    if app.active_mod_search(ticket).is_some() {

                        app.search_version_mods(target, false, cx);
                    }
                }))
        };

        let results = match &self.results {
            DetailRequest::Loading => {

                return body
                    .debug_selector(|| "version-search-loading".into())
                    .child("正在搜索社区模组……");
            },
            DetailRequest::Error(message) => {

                return body
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(message.clone())
                    .child(go_to("version-search-retry", "重试", page));
            },
            DetailRequest::Ready(results) => results,
        };

        let (hits, next) = results.as_ref();

        let summary = |hit: &ModSearchHit| {

            div()
                .min_w_0()
                .child(div().font_weight(ty.semibold).child(hit.name.clone()))
                .child(
                    div()
                        .text_size(ty.caption)
                        .text_color(colors.inverse_text_muted)
                        .child(format!("ID {}　·　{}", hit.id, hit.author)),
                )
        };

        if let Some(hit) = self.selected.and_then(|index| hits.get(index)) {

            return body.child(summary(hit));
        }

        let list = div()
            .id(("version-search-list", page as usize))
            .role(Role::ListBox)
            .aria_label("社区模组搜索结果")
            .max_h(px(240.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(d.small_gap)
            .when(hits.is_empty(), |list| {

                list.debug_selector(|| "version-search-empty".into())
                    .child("没有匹配的模组，请尝试其他名称。")
            })
            .children(hits.iter().enumerate().map(|(index, hit)| {

                let id = hit.id;

                div()
                    .id(("version-search-hit", id))
                    .debug_selector(move || format!("version-search-hit-{id}"))
                    .role(Role::ListBoxOption)
                    .aria_label(format!("{}，{}，ID {id}", hit.name, hit.author))
                    .flex_shrink_0()
                    .rounded(d.control_radius)
                    .p_2()
                    .bg(colors.inverse_header)
                    .when(interactive, |row| {

                        row.cursor_pointer()
                            .focusable()
                            .tab_stop(true)
                            .focus_visible(move |style| style.shadow(d.focus_ring(colors.canvas)))
                            .hover(|style| style.bg(colors.inverse_control_hover))
                            .on_click(cx.listener(move |app, _, _, cx| {
                                if let Some(search) = app.active_mod_search(ticket) {

                                    search.selected = Some(index);

                                    app.load_version_files(false, cx);
                                }
                            }))
                    })
                    .child(summary(hit))
            }));

        body.flex()
            .flex_col()
            .gap(d.gap)
            .text_size(ty.label)
            .child(list)
            .when(page > 1 || next.is_some(), |body| {

                body.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(d.gap)
                        .when(page > 1, |row| {

                            row.child(go_to("version-search-prev", "上一页", page - 1))
                        })
                        .child(format!("第 {page} 页"))
                        .when_some(*next, |row, n| row.child(go_to("version-search-next", "下一页", n))),
                )
            })
    }
}

impl ModStudioApp {
    pub(in crate::app) fn change_version_query(&mut self, cx: &mut Context<Self>) {

        let value = self.modal.text_input.read(cx).value();

        if value.trim().bytes().all(|b| b.is_ascii_digit()) {

            if let Some((VersionTarget::Manage { search, .. }, _)) = self.version_selection_mut() {

                *search = None;

                self.load_version_files(false, cx);
            }
        } else {

            self.search_version_mods(1, true, cx);
        }
    }

    fn active_mod_search(&mut self, ticket: Uuid) -> Option<&mut ModSearch> {

        let (
            VersionTarget::Manage {
                search: Some(search), ..
            },
            _,
        ) = self.version_selection_mut()?
        else {

            return None;
        };

        (search.ticket == ticket).then_some(search)
    }

    fn search_version_mods(&mut self, page: u32, debounce: bool, cx: &mut Context<Self>) {

        let query = self.modal.text_input.read(cx).value().trim().to_owned();

        let Some((VersionTarget::Manage { search, .. }, files)) = self.version_selection_mut() else {

            return;
        };

        *files = FileChoices::Empty;

        cx.notify();

        let Some(game) = Session::config(cx).game.gamebanana_id else {

            *search = None;

            return;
        };

        let ticket = Uuid::new_v4();

        *search = Some(ModSearch {
            ticket,
            query: query.clone(),
            page,
            results: DetailRequest::Loading,
            selected: None,
        });

        let runtime = Session::runtime(cx);

        cx.spawn(async move |this, cx| {

            if debounce {

                cx.background_executor().timer(Duration::from_millis(400)).await;

                if !this
                    .update(cx, |app, _| app.active_mod_search(ticket).is_some())
                    .unwrap_or(false)
                {

                    return;
                }
            }

            let result = runtime
                .spawn(async move { search_mods(game, &query, page).await })
                .await
                .map_err(anyhow::Error::from)
                .and_then(|r| r);

            let _ = this.update(cx, |app, cx| {

                let Some(search) = app.active_mod_search(ticket) else {

                    return;
                };

                search.results = match result {
                    Ok(results) => DetailRequest::Ready(Rc::new(results)),
                    Err(error) => {

                        AppLogger::global().warning(format!("搜索 GameBanana 模组失败：{error:#}"));

                        DetailRequest::Error("搜索社区模组失败，请重试。".into())
                    },
                };

                cx.notify();
            });
        })
        .detach();
    }
}
