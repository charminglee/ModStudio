mod dialog;
mod library;
mod search;

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use dialog::FileChoices;
pub(super) use dialog::VersionTarget;
pub(crate) use dialog::{Review, VersionDialog};
use library::LibraryPicker;
use modstudio_community::GameBananaMod;
use modstudio_community::gamebanana::{get_mod, get_mod_updates};
use modstudio_community::updates::{UpdateStatus, compare_release, mod_id_from_url};
use modstudio_core::config::AppConfigData;
use modstudio_core::logger::AppLogger;
use modstudio_mods::ModInfo;
use modstudio_mods::manifest::load_manifest;
use modstudio_mods::repository::RepoPaths;
use modstudio_mods::repository::updates::{ignore_release, recover_updates, set_association};
use nyui::gpui::{self, App, Context, Window};

use super::modals::ActiveModal;
use super::{ModStudioApp, Session};
use crate::features::community::{DetailRequest, DownloadFile};

#[derive(Debug, Clone)]
pub(crate) enum UpdateAction {
    CheckAll,
    UpdateAll,
    Check(String),
    Update(String),
    Retry(String, DownloadFile),
    Switch(String),
    Manage(String),
    LinkLibrary(u64, String),
    Ignore(String),
    Changes(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum VersionState {
    Ready(String),
    Current,
    Choose,
    Unknown,
    Ignored,
    Failed,
    Unchecked,
}

impl VersionState {
    pub(crate) fn available(&self) -> bool {
        matches!(self, Self::Ready(_))
    }

    pub(crate) fn label(&self) -> &str {
        match self {
            Self::Ready(label) => label,
            Self::Current => "已是最新",
            Self::Choose => "有新文件",
            Self::Unknown => "待确认版本",
            Self::Ignored => "已忽略",
            Self::Failed => "检查失败",
            Self::Unchecked => "未检查",
        }
    }
}

#[derive(Default)]
pub(super) struct UpdateCache {
    profiles: HashMap<u64, Result<Rc<GameBananaMod>, String>>,
    checking: HashMap<u64, uuid::Uuid>,
}

pub(crate) fn community_id(item: &ModInfo) -> Option<u64> {
    item.gamebanana
        .as_ref()
        .map(|f| f.mod_id)
        .or_else(|| item.source_url.as_deref().and_then(mod_id_from_url))
}

fn matches_game(profile: &GameBananaMod, cx: &App) -> bool {
    profile.game_id == 0 || Some(profile.game_id) == Session::config(cx).game.gamebanana_id
}

fn version_state(item: &ModInfo, profile: &GameBananaMod) -> VersionState {
    let Some(local) = &item.gamebanana else {
        return VersionState::Unknown;
    };
    match compare_release(local, profile) {
        UpdateStatus::Available(file) => {
            VersionState::Ready(format!("{} → {}", local.label(), file.release(profile.id).label()))
        },
        UpdateStatus::Ignored(_) => VersionState::Ignored,
        UpdateStatus::Current => VersionState::Current,
        UpdateStatus::NewFiles => VersionState::Choose,
        UpdateStatus::Unavailable => VersionState::Failed,
    }
}

fn discover_ids(config: &AppConfigData) -> anyhow::Result<Vec<u64>> {
    let config = config.reload()?;
    if !config.library_ready() {
        return Ok(Vec::new());
    }
    let paths = RepoPaths::from_config(&config);
    recover_updates(&paths)?;
    let manifest = load_manifest(&paths.backups_dir)?;
    Ok(manifest
        .mods
        .into_iter()
        .filter_map(|(name, entry)| {
            if name.starts_with('.') || name.contains(['/', '\\', ':']) || !paths.backups_dir.join(name).is_dir() {
                return None;
            }
            entry
                .gamebanana
                .map(|f| f.mod_id)
                .or_else(|| entry.source_url.as_deref().and_then(mod_id_from_url))
        })
        .collect())
}

impl ModStudioApp {
    pub(super) fn check_startup_updates(&mut self, cx: &mut Context<Self>) {
        if !Session::config(cx).check_mod_updates || std::env::var_os("MODSTUDIO_SMOKE_OFFLINE").is_some() {
            return;
        }
        let configs: Vec<_> = cx
            .global::<Session>()
            .games
            .iter()
            .filter(|g| g.rules.gamebanana_id.is_some())
            .map(|g| {
                let mut config = Session::config(cx).clone();
                config.game = g.rules.clone();
                config
            })
            .collect();
        let task = Session::runtime(cx).spawn_blocking(move || {
            let mut ids = HashSet::new();
            for config in configs {
                match discover_ids(&config) {
                    Ok(found) => ids.extend(found),
                    Err(error) => {
                        AppLogger::global().warning(format!("检查「{}」模组更新失败：{error:#}", config.game.name))
                    },
                }
            }
            ids
        });
        cx.spawn(async move |this, cx| match task.await {
            Ok(ids) => {
                let _ = this.update(cx, |app, cx| app.check_profiles(ids, false, cx));
            },
            Err(err) => AppLogger::global().warning(format!("读取模组更新来源失败：{err}")),
        })
        .detach();
    }

    fn check_profiles(&mut self, mut ids: HashSet<u64>, manual: bool, cx: &mut Context<Self>) {
        if ids.is_empty() {
            if manual {
                self.show_toast(true, "当前模组库还没有关联 GameBanana 的模组。", cx);
            }
            return;
        }
        let request = uuid::Uuid::new_v4();
        ids.retain(|id| {
            if let std::collections::hash_map::Entry::Vacant(entry) = self.updates.checking.entry(*id) {
                entry.insert(request);
                true
            } else {
                false
            }
        });
        if ids.is_empty() {
            if manual {
                self.show_toast(true, "正在检查更新，请稍候。", cx);
            }
            return;
        }
        self.sync_update_states(cx);
        let game = Session::config(cx).game.id.clone();
        AppLogger::global().info(format!("正在检查 {} 个 GameBanana 模组。", ids.len()));
        let runtime = Session::runtime(cx);
        cx.spawn(async move |this, cx| {
            let mut pending = ids.iter().copied();
            let mut failed = 0;
            loop {
                let jobs: Vec<_> = pending
                    .by_ref()
                    .take(3)
                    .map(|id| (id, runtime.spawn(get_mod(id))))
                    .collect();
                if jobs.is_empty() {
                    break;
                }
                let mut results = Vec::new();
                for (id, job) in jobs {
                    let profile = job
                        .await
                        .map_err(anyhow::Error::from)
                        .and_then(|r| r)
                        .and_then(|profile| {
                            anyhow::ensure!(
                                !profile.files.is_empty() || !profile.archived_files.is_empty(),
                                "没有可下载的文件。"
                            );
                            Ok(Rc::new(profile))
                        })
                        .map_err(|err| format!("{err:#}"));
                    if let Err(message) = &profile {
                        failed += 1;
                        AppLogger::global().warning(format!("检查 GameBanana 模组 {id} 失败：{message}"));
                    }
                    results.push((id, profile));
                }
                if this
                    .update(cx, |app, cx| {
                        for (id, profile) in results {
                            if app.updates.checking.get(&id) == Some(&request) {
                                app.updates.checking.remove(&id);
                                app.updates.profiles.insert(id, profile);
                            }
                        }
                        app.sync_update_states(cx);
                    })
                    .is_err()
                {
                    return;
                }
            }
            AppLogger::global().info(format!(
                "GameBanana 更新检查完成，共 {} 项，失败 {failed} 项。",
                ids.len()
            ));
            let _ = this.update(cx, |app, cx| {
                if manual && Session::config(cx).game.id == game {
                    let library = app.pages.library.read(cx);
                    let states: Vec<_> = library
                        .mods
                        .iter()
                        .filter(|item| community_id(item).is_some_and(|id| ids.contains(&id)))
                        .filter_map(|item| library.versions.get(&item.name))
                        .collect();
                    let available = states.iter().filter(|s| s.available()).count();
                    let pending = states
                        .iter()
                        .filter(|s| matches!(s, VersionState::Unknown | VersionState::Choose))
                        .count();
                    let failures = states.iter().filter(|s| matches!(s, VersionState::Failed)).count();
                    let text = if states.len() == 1 {
                        format!("检查完成，{}。", states[0].label())
                    } else {
                        format!("检查完成，{available} 个可更新，{pending} 个待确认，{failures} 个检查失败。")
                    };
                    app.show_toast(failures == 0, text, cx);
                }
            });
        })
        .detach();
    }

    pub(crate) fn accept_update_profile(&mut self, profile: Rc<GameBananaMod>, cx: &mut Context<Self>) {
        self.updates.checking.remove(&profile.id);
        self.updates.profiles.insert(profile.id, Ok(profile));
        self.sync_update_states(cx);
    }

    pub(crate) fn sync_update_states(&self, cx: &mut Context<Self>) {
        self.pages.library.update(cx, |page, cx| {
            page.checking_updates = false;
            page.versions.clear();
            let mut synced_profiles = Vec::new();
            for item in &page.mods {
                let Some(id) = community_id(item) else { continue };
                page.checking_updates |= self.updates.checking.contains_key(&id);
                let state = match self.updates.profiles.get(&id) {
                    Some(Ok(profile)) => {
                        synced_profiles.push(profile.clone());
                        if matches_game(profile, cx) {
                            version_state(item, profile)
                        } else {
                            VersionState::Failed
                        }
                    },
                    Some(_) => VersionState::Failed,
                    None if item.gamebanana.is_none() => VersionState::Unknown,
                    None => VersionState::Unchecked,
                };
                page.versions.insert(item.name.clone(), state);
            }
            for profile in synced_profiles {
                page.accept_gamebanana_profile(profile);
            }
            page.mark_filter_changed();
            cx.notify();
        });
        cx.notify();
    }

    pub(crate) fn handle_update_action(&mut self, action: &UpdateAction, window: &mut Window, cx: &mut Context<Self>) {
        let library = self.pages.library.read(cx);

        let name = match action {
            UpdateAction::LinkLibrary(id, name) => {
                if !Session::config(cx).library_ready() {
                    self.show_toast(false, "请先在设置中配置模组安装目录和备份目录。", cx);
                    return;
                }
                let picker = LibraryPicker::new(*id, name.clone());
                self.choose_version(VersionTarget::Library(picker), window, cx);
                return;
            },
            UpdateAction::CheckAll => {
                let ids = library.mods.iter().filter_map(community_id).collect();
                self.check_profiles(ids, true, cx);
                return;
            },
            UpdateAction::UpdateAll => {
                let plans = library
                    .mods
                    .iter()
                    .filter_map(|item| {
                        let profile = self.updates.profiles.get(&community_id(item)?)?.as_ref().ok()?;
                        if !matches_game(profile, cx) || (self.game_running && item.installed) {
                            return None;
                        }
                        let UpdateStatus::Available(file) = compare_release(item.gamebanana.as_ref()?, profile) else {
                            return None;
                        };
                        Some((item.clone(), DownloadFile::gamebanana(profile, file)))
                    })
                    .collect::<Vec<_>>();
                if plans.is_empty() {
                    self.show_toast(
                        false,
                        if self.game_running {
                            "请退出游戏后再更新已安装的模组。"
                        } else {
                            "没有可直接更新的模组。"
                        },
                        cx,
                    );
                } else {
                    self.open_versions(VersionDialog::Batch(Rc::new(plans)), cx);
                }
                return;
            },
            UpdateAction::Check(n)
            | UpdateAction::Update(n)
            | UpdateAction::Retry(n, _)
            | UpdateAction::Switch(n)
            | UpdateAction::Manage(n)
            | UpdateAction::Ignore(n)
            | UpdateAction::Changes(n) => n,
        };
        let Some(item) = library.mods.iter().find(|m| &m.name == name).cloned() else {
            self.show_toast(false, "模组已变化，请刷新后重试。", cx);
            return;
        };
        let id = community_id(&item);

        if matches!(action, UpdateAction::Manage(_)) {
            let target = VersionTarget::Manage {
                item:   Rc::new(item),
                search: None,
            };
            self.choose_version(target, window, cx);
            return;
        }
        if let UpdateAction::Retry(_, file) = action {
            if let Some((mod_id, _)) = &file.gamebanana_mark
                && id == Some(*mod_id)
            {
                self.show_release_notes(*mod_id, Some((item, file.clone())), cx);
            } else {
                self.show_toast(false, "模组来源已变化，请重新检查更新。", cx);
            }
            return;
        }
        let Some(id) = id else { return };
        if matches!(action, UpdateAction::Check(_)) {
            self.check_profiles(HashSet::from([id]), true, cx);
            return;
        }
        if matches!(action, UpdateAction::Changes(_)) {
            self.show_release_notes(id, None, cx);
            return;
        }

        if matches!(action, UpdateAction::Switch(_)) {
            self.choose_version(VersionTarget::Switch(Rc::new(item)), window, cx);
            return;
        }
        let Some(Ok(profile)) = self.updates.profiles.get(&id) else {
            self.check_profiles(HashSet::from([id]), true, cx);
            return;
        };
        if !matches_game(profile, cx) {
            self.show_toast(false, "此社区模组不属于当前游戏，请检查关联。", cx);
            return;
        }
        let status = item.gamebanana.as_ref().map(|local| compare_release(local, profile));
        if matches!(action, UpdateAction::Ignore(_)) {
            let key = match status {
                Some(UpdateStatus::Available(file)) => Some(file.release_key()),
                Some(UpdateStatus::Ignored(_)) => None,
                _ => return,
            };
            let msg = if key.is_some() {
                "已忽略此版本。"
            } else {
                "已取消忽略。"
            };
            self.save_version_change(item, msg, move |paths, item| ignore_release(paths, item, key), cx);
        } else if let Some(UpdateStatus::Available(file)) = status {
            let file = DownloadFile::gamebanana(profile, file);
            self.show_release_notes(id, Some((item, file)), cx);
        } else {
            self.choose_version(VersionTarget::Switch(Rc::new(item)), window, cx);
        }
    }

    fn open_versions(&mut self, dialog: VersionDialog, cx: &mut Context<Self>) {
        self.open_modal(ActiveModal::Versions(Box::new(dialog)), cx);
    }

    fn save_version_change(
        &mut self,
        item: ModInfo,
        success: &'static str,
        change: impl FnOnce(&RepoPaths, &ModInfo) -> anyhow::Result<()>+Send+'static,
        cx: &mut Context<Self>,
    ) {
        let config = Session::config(cx).clone();
        let game = config.game.id.clone();
        let task = Session::runtime(cx).spawn_blocking(move || {
            let latest = config.reload()?;
            anyhow::ensure!(
                latest.library_ready() && latest.backups_directory == config.backups_directory,
                "模组库目录已变化，请刷新后重试。"
            );
            change(&RepoPaths::from_config(&latest), &item)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await.map_err(anyhow::Error::from).and_then(|r| r);
            let ok = result.is_ok();
            let message = match result {
                Ok(()) => {
                    AppLogger::global().info(success);
                    success.to_string()
                },
                Err(err) => {
                    let message = format!("保存模组版本信息失败：{err:#}");
                    AppLogger::global().error(&message);
                    message
                },
            };
            let _ = this.update(cx, |app, cx| {
                if Session::config(cx).game.id == game {
                    app.show_toast(ok, message, cx);
                    app.refresh_mod_library(None, cx);
                }
            });
        })
        .detach();
    }

    fn choose_version(&mut self, target: VersionTarget, window: &mut Window, cx: &mut Context<Self>) {

        let input = match &target {
            VersionTarget::Manage { item, .. } => Some(community_id(item).map(|id| id.to_string()).unwrap_or_default()),
            VersionTarget::Library(_) => Some(String::new()),
            VersionTarget::Switch(_) => None,
        };

        let dialog = VersionDialog::Select {
            target,
            files: FileChoices::Empty,
        };

        if let Some(input) = input {
            self.open_modal_with_text(ActiveModal::Versions(Box::new(dialog)), input, window, cx);
        } else {
            self.open_versions(dialog, cx);
        }
        self.load_version_files(false, cx);
    }

    fn version_selection_mut(&mut self) -> Option<(&mut VersionTarget, &mut FileChoices)> {
        let ActiveModal::Versions(dialog) = self.modal.active_mut()? else { return None };

        let VersionDialog::Select { target, files } = dialog.as_mut() else {

            return None;
        };

        Some((target, files))
    }

    fn load_version_files(&mut self, retry: bool, cx: &mut Context<Self>) {
        let input = self.modal.text_input.read(cx).value();

        let Some((target, files)) = self.version_selection_mut() else {

            return;
        };

        cx.notify();

        let Some(id) = target.mod_id(&input) else {

            *files = if input.trim().is_empty() {
                FileChoices::Empty
            } else {
                FileChoices::Invalid
            };
            return;
        };

        let needs_mark = target.item().is_none_or(|item| item.gamebanana.is_none());

        let ticket = uuid::Uuid::new_v4();

        let debounce = matches!(target, VersionTarget::Manage { search: None, .. }) && !retry;

        *files = FileChoices::Loading(ticket);
        if !retry && let Some(Ok(profile)) = self.updates.profiles.get(&id) {
            self.show_file_choices(profile.clone(), needs_mark, cx);
            return;
        }
        let runtime = Session::runtime(cx);
        cx.spawn(async move |this, cx| {
            let pending = |app: &mut Self| {
                matches!(app.version_selection_mut(), Some((_, FileChoices::Loading(t))) if *t == ticket)
            };
            if debounce {
                cx.background_executor().timer(std::time::Duration::from_millis(400)).await;
                if !this.update(cx, |app, _| pending(app)).unwrap_or(false) {
                    return;
                }
            }
            let result = runtime.spawn(get_mod(id)).await.map_err(anyhow::Error::from).and_then(|r| r);
            let _ = this.update(cx, |app, cx| {
                if !pending(app) {
                    return;
                }
                match result {
                    Ok(profile) => {
                        let profile = Rc::new(profile);
                        app.accept_update_profile(profile.clone(), cx);
                        app.show_file_choices(profile, needs_mark, cx);
                    },
                    Err(error) => {
                        AppLogger::global().warning(format!("读取 GameBanana 模组 {id} 文件失败：{error:#}"));
                        if let Some((target, files)) = app.version_selection_mut() {
                            let message = if matches!(target, VersionTarget::Manage { search: None, .. }) {
                                "读取社区文件失败，请检查模组 ID 或重试。"
                            } else {
                                "读取社区文件失败，请重试。"
                            };
                            *files = FileChoices::Failed(message.into());
                            cx.notify();
                        }
                    },
                }
            });
        })
        .detach();
    }

    fn show_file_choices(&mut self, profile: Rc<GameBananaMod>, needs_mark: bool, cx: &mut Context<Self>) {
        let mark = self
            .pages
            .community
            .as_ref()
            .and_then(|p| p.read(cx).download_marks.get(&profile.id).cloned());

        let Some((target, files)) = self.version_selection_mut() else {

            return;
        };
        cx.notify();
        if !matches_game(&profile, cx) || profile.files.is_empty() && profile.archived_files.is_empty() {
            *files = FileChoices::Failed("该页面没有当前游戏可用的模组文件。".into());
            return;
        }
        if mark.is_none() && needs_mark && !cfg!(test) {
            let id = profile.id;
            let root = Session::config(cx).game.data_dir();
            let job = Session::runtime(cx)
                .spawn_blocking(move || modstudio_community::download_marks::load_download_marks(&root).remove(&id));
            cx.spawn(async move |this, cx| {
                if let Ok(Some(file)) = job.await {
                    let _ = this.update(cx, |app, cx| {
                        if let Some((_, FileChoices::Ready { profile, mark, .. })) = app.version_selection_mut()
                            && profile.id == id
                            && mark.is_none()
                        {
                            *mark = Some(file);
                            cx.notify();
                        }
                    });
                }
            })
            .detach();
        }

        *files = FileChoices::Ready {
            profile,
            selected: None,
            mark,
            scroll: gpui::ScrollHandle::new(),
        };

        if !matches!(target, VersionTarget::Switch(_))
            && let Some(item) = target.item()
        {

            files.select_archive(item.archive_md5.as_deref());
        }
    }

    fn show_release_notes(&mut self, id: u64, plan: Option<(ModInfo, DownloadFile)>, cx: &mut Context<Self>) {
        let ticket = uuid::Uuid::new_v4();
        let version = plan.as_ref().and_then(|(_, file)| file.version()).map(str::to_owned);
        self.open_versions(
            VersionDialog::Notes {
                ticket,
                plan: plan.map(Rc::new),
                notes: DetailRequest::Loading,
            },
            cx,
        );
        let job = Session::runtime(cx).spawn(async move {
            get_mod_updates(id)
                .await
                .map(|updates| dialog::release_notes(updates, version.as_deref()))
        });
        cx.spawn(async move |this, cx| {
            let result = job.await.map_err(anyhow::Error::from).and_then(|r| r);
            let _ = this.update(cx, |app, cx| {
                if let Some(ActiveModal::Versions(dialog)) = app.modal.active_mut()
                    && let VersionDialog::Notes {
                        ticket: active, notes, ..
                    } = dialog.as_mut()
                    && *active == ticket
                {
                    *notes = match result {
                        Ok(entries) => DetailRequest::Ready(Rc::new(entries)),
                        Err(error) => {
                            AppLogger::global().warning(format!("读取更新日志失败：{error:#}"));
                            DetailRequest::Error("更新日志暂时不可用。".into())
                        },
                    };
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn start_single_update(
        &mut self,
        item: &ModInfo,
        file: DownloadFile,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if item.installed && self.game_running {
            self.show_toast(false, "请关闭游戏后再更新已安装的模组。", cx);
            return;
        }
        self.close_modal(cx);
        self.community_page(window, cx)
            .update(cx, |page, cx| page.start_mod_update(item.clone(), file, false, cx));
    }

    pub(super) fn confirm_versions(
        &mut self,
        dialog: VersionDialog,
        input: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match dialog {
            VersionDialog::Select {
                target,
                files: FileChoices::Ready { profile, selected: Some(index), .. },
            } => {
                if target.mod_id(&input) != Some(profile.id) {
                    return;
                }
                let Some(file) = profile.files.iter().chain(&profile.archived_files).nth(index) else {
                    return;
                };
                let item = match target {
                    VersionTarget::Switch(item) => {
                        self.start_single_update(&item, DownloadFile::gamebanana(&profile, file), window, cx);
                        return;
                    },
                    VersionTarget::Manage { item, .. } => item,
                    VersionTarget::Library(picker) => {
                        let Some((_, item)) = picker.selected else { return };
                        if !self.pages.library.read(cx).mods.contains(&item) {
                            self.filter_library_targets(cx);
                            self.show_toast(false, "模组库已变化，请重新选择。", cx);
                            return;
                        }
                        item
                    },
                };
                self.close_modal(cx);
                let release = file.release(profile.id);
                AppLogger::global().info(format!(
                    "正在将「{}」关联至 GameBanana 模组 {} 的文件「{}」。",
                    item.name, profile.id, file.name
                ));
                self.save_version_change(
                    (*item).clone(),
                    "已关联社区版本。",
                    move |paths, item| set_association(paths, item, Some(release)),
                    cx,
                );
            },
            VersionDialog::Notes { plan: Some(plan), .. } => {
                let (item, file) = plan.as_ref();
                self.start_single_update(item, file.clone(), window, cx);
            },
            VersionDialog::Batch(plans) => {
                self.close_modal(cx);
                self.community_page(window, cx).update(cx, |page, cx| {
                    for (item, file) in plans.iter() {
                        page.start_mod_update(item.clone(), file.clone(), true, cx);
                    }
                });
            },
            VersionDialog::Review(review) => {
                review.resolve(modstudio_mods::repository::updates::UpdateChoice::Replace);
                self.close_modal(cx);
            },
            _ => self.close_modal(cx),
        }
    }
}

#[cfg(test)]
#[path = "../tests/app/updates.rs"]
mod tests;
