//! 模组库拥有扫描快照、选择、筛选、虚拟列表及局部浮层。

mod actions;
mod avatars;
mod description;
mod detail;
mod index;
mod menus;
mod motion;
#[cfg(test)]
#[path = "../../tests/features/library.rs"]
mod tests;
mod view;

pub(crate) use actions::{ActionBanner, BusyActivity, is_importable_mod_path};
pub(crate) use detail::render_mod_detail_overlay;
pub(crate) use menus::{
    render_batch_menu_overlay, render_mod_context_menu_overlay, render_more_menu_overlay,
};

use gpui::{
    AppContext as _, Bounds, Context, Entity, EventEmitter, Pixels, ScrollHandle, Subscription, Window, point, px,
};
use index::LibraryIndex;
use modstudio_community::GameBananaMod;
use modstudio_core::config::AppConfigData;
use modstudio_core::logger::AppLogger;
use modstudio_mods::logic::{
    ALL_CATEGORY,
    OTHER_CATEGORY,
    exclusive_group,
    normalize_categories,
    secondary_name_for_mod,
};
use modstudio_mods::repository::RandomSetting;
use modstudio_mods::repository::packages::ModifiedMods;
use modstudio_mods::scanner::{LibraryScan, scan_for_display};
use modstudio_mods::{BatchModAction, ModInfo};
use modstudio_ui_kit::category::Ripple;
use modstudio_ui_kit::form::{InputEvent, InputState};
use modstudio_ui_kit::theme::{ResolvedTheme, ThemeManager};
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Instant;

use crate::app::updates::community_id;
use crate::app::{Session, modals::ActiveModal, sidebar::SidebarMotionState};
use avatars::AvatarCache;
use description::ModDescriptionState;
use modstudio_ui_kit::motion::{
    InteractionHost, InteractionMotionBank, InteractionSample, OneShotTransition,
    PresenceTransition, ScalarTransition,
};
use motion::{ModListFlipTracker, ModStatusKind, ModStatusTransitionTracker};

pub(crate) enum LibraryEvent {
    Scanned,
    ProfileLoaded(Rc<GameBananaMod>),
    Updates(crate::app::updates::UpdateAction),
    SelectCategory(String),
    PickArchives,
    Install(String),
    Uninstall(String),
    Reinstall(String),
    Repackage(String),
    AddArchive(String),
    ReplaceArchive(String),
    ExportZip(String),
    CopyToClipboard(String, &'static str),
    ToggleInvalid(String, bool),
    ToggleRandomOnLaunch(RandomSetting, bool),
    ToggleSubMod(String, String, bool),
    SetCategoryInstalled(bool),
    Batch(BatchModAction, Vec<String>),
    Modal(Box<ActiveModal>, Option<String>),
}

impl EventEmitter<LibraryEvent> for LibraryPage {}

impl InteractionHost for LibraryPage {
    fn interactions(&mut self) -> &mut InteractionMotionBank {
        &mut self.interactions
    }
}

const ESTIMATED_GROUP_HEADING_H: f32 = 39.0;
const ESTIMATED_GROUP_GAP: f32 = 10.0;
const ESTIMATED_ROW_H: f32 = 67.0;

/// 模组行右键上下文菜单快照与屏幕定位。
#[derive(Debug, Clone)]
struct ModContextMenu {
    pub mod_name: String,
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StatusFilter {
    All,
    Installed,
    NotInstalled,
    Updates,
    Invalid,
}

#[derive(Debug, Clone)]
struct CachedModRow {
    group: usize,
    position: usize,
    heading: bool,
    last: bool,
    name: String,
    source: usize,
}

#[derive(Debug, Default)]
struct ModLibraryDerivedCache {
    valid: bool,
    data_epoch: u64,
    selected_category: String,
    status_filter: Option<StatusFilter>,
    search_lower: String,
    display_prefix: Option<String>,
    count_all: usize,
    count_installed: usize,
    count_not_installed: usize,
    count_invalid: usize,
    count_updates: usize,
    rows: Vec<CachedModRow>,
    estimated_row_height: Pixels,
}

pub(crate) struct LibraryPage {
    avatars: AvatarCache,
    interactions: InteractionMotionBank,
    _search_events: Subscription,
    frame_now: Instant,
    visible: bool,
    sidebar_enter: OneShotTransition,
    pub selected_category: String,
    status_filter: StatusFilter,
    pub search_input: Entity<InputState>,
    pub selected_mod_name: Option<String>,
    expanded_dirs: HashSet<String>,
    pub batch_mode: bool,
    pub selected_batch: HashSet<String>,
    pub mods: Vec<ModInfo>,
    modified: ModifiedMods,
    force_package_check: bool,
    pub(crate) versions: std::collections::HashMap<String, crate::app::updates::VersionState>,
    pub(crate) checking_updates: bool,
    random_groups: BTreeSet<String>,
    random_next_launch: BTreeMap<String, String>,
    pub backups_unavailable: bool,
    scan_warning: Option<String>,
    scanning: bool,
    scan_generation: u64,
    pub(crate) open_first_on_scan: bool,
    pending_selection: Option<String>,
    ripple: Option<(String, Ripple)>,
    data_epoch: u64,
    index: LibraryIndex,
    cache: ModLibraryDerivedCache,
    sidebar_motion: SidebarMotionState,
    header_enter: OneShotTransition,
    list_enter: OneShotTransition,
    empty_enter: OneShotTransition,
    was_empty: bool,
    flip_tracker: ModListFlipTracker,
    status_tracker: ModStatusTransitionTracker,
    row_list: gpui::ListState,
    batch_bar_presence: PresenceTransition<Rc<[String]>>,
    batch_invalid_menu: PresenceTransition<()>,
    batch_anchor: Rc<Cell<Bounds<Pixels>>>,
    more_anchor: Rc<Cell<Bounds<Pixels>>>,
    context_menu: PresenceTransition<ModContextMenu>,
    detail_presence: PresenceTransition<ModInfo>,
    detail_scroll: ScrollHandle,
    detail_description: ModDescriptionState,
    detail_content_enter: OneShotTransition,
    detail_more_presence: PresenceTransition<()>,
    dir_reveal: HashMap<String, ScalarTransition>,
    rescan_spin_until: Option<Instant>,
}

impl LibraryPage {
    pub(crate) fn refresh_mod_library(
        &mut self,
        selection: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.scan_generation = self.scan_generation.wrapping_add(1);
        if !Session::config(cx).library_ready() {
            return;
        }
        if selection.is_some() {
            self.pending_selection = selection;
        }
        if self.scanning {
            return;
        }
        self.scanning = true;
        let runtime = Session::runtime(cx);
        cx.spawn(async move |this, cx| {
            loop {
                let Ok((generation, paths, categories)) = this.read_with(cx, |app, cx| {
                    (
                        app.scan_generation,
                        modstudio_mods::repository::RepoPaths::from_config(Session::config(cx)),
                        Session::config(cx).categories.clone(),
                    )
                }) else {
                    return;
                };
                let result = runtime
                    .spawn_blocking(move || {
                        modstudio_mods::repository::updates::recover_updates(&paths)?;
                        let scan = scan_for_display(&paths.backups_dir, &paths.mods_dir)?;
                        let index = LibraryIndex::new(&scan.items, &categories);
                        Ok((scan, index))
                    })
                    .await
                    .map_err(anyhow::Error::from)
                    .and_then(|r| r);
                if !this
                    .update(cx, |view, cx| {
                        if !Session::config(cx).library_ready() {
                            view.scanning = false;
                            return false;
                        }
                        if view.scan_generation != generation {
                            return true;
                        }
                        view.scanning = false;
                        let config = Session::config(cx).clone();
                        view.apply_scan(&config, result, cx);
                        if !view.backups_unavailable {
                            view.check_packages(cx);
                        }
                        view.open_first_on_scan = false;
                        view.pending_selection = None;
                        cx.emit(LibraryEvent::Scanned);
                        cx.notify();
                        false
                    })
                    .unwrap_or(false)
                {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    fn check_packages(&mut self, cx: &mut Context<Self>) {

        let generation = self.scan_generation;

        let backups = PathBuf::from(&Session::config(cx).backups_directory);

        let cache = cx.global::<Session>().package_cache.clone();

        let force = std::mem::take(&mut self.force_package_check);

        let task = Session::runtime(cx).spawn_blocking(move || cache.scan(&backups, force));

        cx.spawn(async move |this, cx| {

            let result = task.await.map_err(anyhow::Error::from).and_then(|r| r);

            let _ = this.update(cx, |page, cx| {

                if page.scan_generation != generation {

                    return;
                }

                match result {
                    Ok(modified) => {

                        page.modified = modified;

                        cx.notify();
                    },
                    Err(error) => AppLogger::global().warning(format!("校验模组三件套失败：{error:#}")),
                }
            });
        })
        .detach();
    }

    pub(crate) fn reset_mod_library(&mut self, cx: &mut Context<Self>) {
        self.mods.clear();

        self.modified = ModifiedMods::default();
        self.random_groups.clear();
        self.random_next_launch.clear();
        self.index = LibraryIndex::default();
        self.backups_unavailable = true;
        self.scan_warning = None;
        self.pending_selection = None;
        self.selected_mod_name = None;
        self.expanded_dirs.clear();
        self.dir_reveal.clear();
        self.context_menu.dismiss();
        self.selected_batch.clear();
        self.reset_batch();
        self.dismiss_detail(cx);
        self.mark_filter_changed();
        cx.emit(LibraryEvent::Scanned);
        self.refresh_mod_library(None, cx);
    }
}

impl LibraryPage {
    fn random_group_state(&self, name: &str, cx: &gpui::App) -> (Option<String>, bool) {

        let config = Session::config(cx);

        if !config.random_on_launch_enabled {

            return (None, false);
        }

        let key = exclusive_group(name, &self.index.normalized, &config.exclusive_install_exempt_groups)
            .map(|(category, group)| format!("{category}-{group}"));

        let enabled = key.as_ref().is_some_and(|key| self.random_groups.contains(key));

        (key, enabled)
    }

    fn is_random_next_launch(&self, group: &str, name: &str) -> bool {
        self.random_next_launch
            .get(group)
            .is_some_and(|pinned| pinned == name)
    }

    pub(crate) fn available_exempt_groups(&self, cx: &gpui::App) -> Option<Vec<String>> {
        if self.backups_unavailable {
            return None;
        }
        let categories = normalize_categories(&Session::config(cx).categories);
        let mut seen = HashSet::new();
        Some(
            self.mods
                .iter()
                .map(|item| secondary_name_for_mod(item, &categories))
                .filter(|group| !group.is_empty() && seen.insert(*group))
                .map(str::to_owned)
                .collect(),
        )
    }

    pub(crate) fn show(&mut self, cx: &mut Context<Self>) {
        self.visible = true;
        self.trigger_entry_motion(cx);
        self.sidebar_enter = self.header_enter;
        if self.is_detail_open() {
            let linked_id = self.detail_presence.value().and_then(community_id);
            self.sync_detail_description(linked_id, false, cx);
        }
    }

    pub(crate) fn hide(&mut self, cx: &mut Context<Self>) {
        self.visible = false;
        self.avatars.pending = None;
        self.interactions = InteractionMotionBank::default();
        self.ripple = None;
        self.context_menu.dismiss();
        self.batch_invalid_menu.dismiss();
        self.detail_more_presence.dismiss();
        if self.detail_presence.is_mounted() && !self.detail_presence.is_open() {
            self.dismiss_detail(cx);
        } else {
            self.cancel_detail_description_requests();
            self.release_detail_gifs(cx);
        }
    }

    fn interaction_sample(&self, key: &str) -> InteractionSample {
        self.interactions.sample(key, self.frame_now)
    }

    pub(crate) fn new(
        config: &AppConfigData,
        window: &mut Window,
        cx: &mut Context<LibraryPage>,
    ) -> Self {
        let now = cx.background_executor().now();
        let search_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("搜索当前分类的模组"));
        let selected_category = if config.restore_last_category && !config.last_category.is_empty()
        {
            config.last_category.clone()
        } else {
            ALL_CATEGORY.to_string()
        };

        let search_events = cx.subscribe(&search_input, |page, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                page.mark_filter_changed();
                if page.visible {
                    cx.notify();
                }
            }
        });
        let motion = ThemeManager::current(cx).motion;
        Self {
            avatars: AvatarCache::default(),
            interactions: InteractionMotionBank::default(),
            _search_events: search_events,
            frame_now: now,
            visible: false,
            sidebar_enter: OneShotTransition::settled(),
            selected_category,
            status_filter: StatusFilter::All,
            search_input,
            selected_mod_name: None,
            expanded_dirs: HashSet::new(),
            batch_mode: false,
            selected_batch: HashSet::new(),
            mods: Vec::new(),
            modified: ModifiedMods::default(),
            force_package_check: false,
            versions: Default::default(),
            checking_updates: false,
            random_groups: BTreeSet::new(),
            random_next_launch: BTreeMap::new(),
            backups_unavailable: true,
            scan_warning: None,
            scanning: false,
            scan_generation: 0,
            open_first_on_scan: false,
            pending_selection: None,
            ripple: None,
            data_epoch: 0,
            index: LibraryIndex::default(),
            cache: ModLibraryDerivedCache::default(),
            sidebar_motion: SidebarMotionState::new(),
            header_enter: OneShotTransition::start(now, motion.enter),
            list_enter: OneShotTransition::staggered(now, motion.stagger),
            empty_enter: OneShotTransition::start(now, motion.slide),
            was_empty: false,
            flip_tracker: ModListFlipTracker::new(motion.reorder),
            status_tracker: ModStatusTransitionTracker::new(&motion),
            row_list: gpui::ListState::new(0, gpui::ListAlignment::Top, px(160.)),
            batch_bar_presence: PresenceTransition::new(motion.bar),
            batch_anchor: Rc::default(),
            more_anchor: Rc::default(),
            batch_invalid_menu: PresenceTransition::new(motion.popover),
            context_menu: PresenceTransition::new(motion.popover),
            detail_presence: PresenceTransition::new(motion.drawer),
            detail_scroll: ScrollHandle::new(),
            detail_description: ModDescriptionState::default(),
            detail_content_enter: OneShotTransition::settled(),
            detail_more_presence: PresenceTransition::new(motion.popover),
            dir_reveal: HashMap::new(),
            rescan_spin_until: None,
        }
    }

    fn apply_scan(
        &mut self,
        config: &AppConfigData,
        result: anyhow::Result<(LibraryScan, LibraryIndex)>,
        cx: &mut Context<Self>,
    ) {
        let now = cx.background_executor().now();
        self.data_epoch = self.data_epoch.wrapping_add(1);
        self.context_menu.dismiss();
        self.cache.valid = false;
        match result {
            Ok((
                LibraryScan {
                    items: list,
                    random_groups,
                    random_next_launch,
                    warnings,
                },
                index,
            )) => {
                self.index = index;
                for warning in &warnings {
                    AppLogger::global().warning(warning);
                }
                self.scan_warning = warnings.first().map(|warning| {
                    format!("扫描不完整，安装和批量操作已暂停。{warning}。请排除问题后重新扫描。")
                });
                let count = list.len();
                self.mods = list;
                self.random_groups = random_groups;
                self.random_next_launch = random_next_launch;
                if self.open_first_on_scan
                    && let Some(item) = self.mods.first()
                {
                    self.open_detail(item.name.clone(), now, cx);
                }
                self.open_first_on_scan = false;
                if let Some(name) = self.pending_selection.take() {
                    self.selected_mod_name = Some(name);
                }
                self.status_tracker.sync_mods(
                    self.mods.iter().map(|m| {
                        (
                            m.name.clone(),
                            ModStatusKind::from_flags(m.installed, m.invalid),
                        )
                    }),
                    now,
                );
                self.backups_unavailable = false;
                let existing: HashSet<&str> = self.mods.iter().map(|m| m.name.as_str()).collect();
                self.selected_batch
                    .retain(|name| existing.contains(name.as_str()));
                self.sync_batch_presence(now);
                if let Some(selected) = &self.selected_mod_name {
                    if let Some(updated) = self.mods.iter().find(|m| m.name == *selected).cloned() {
                        let linked_id = community_id(&updated);
                        if let Some(slot) = self.detail_presence.active_mut() {
                            *slot = updated;
                        }
                        if self.is_detail_open() {
                            self.sync_detail_description(linked_id, false, cx);
                        }
                    } else {
                        self.selected_mod_name = None;
                        self.dismiss_detail(cx);
                    }
                }
                AppLogger::global().info(format!(
                    "模组库扫描完成：共 {} 个模组（目录：{}）",
                    count, config.backups_directory
                ));
            }
            Err(error) => {
                self.dismiss_detail(cx);
                self.scan_warning = Some(format!("{error:#}"));
                self.mods.clear();
                self.random_groups.clear();
        self.random_next_launch.clear();
                self.index = LibraryIndex::default();
                self.selected_batch.clear();
                self.reset_batch();
                self.backups_unavailable = true;
                self.selected_mod_name = None;
                AppLogger::global().warning(format!(
                    "模组库扫描失败：{}，{error:#}",
                    config.backups_directory
                ));
            }
        }
    }

    /// 触发页面／分类切入时的标题与列表错峰入场动画。
    pub fn trigger_entry_motion(&mut self, cx: &gpui::App) {
        let motion = &ThemeManager::current(cx).motion;
        let now = cx.background_executor().now();
        self.header_enter = OneShotTransition::start(now, motion.enter);
        self.list_enter = OneShotTransition::staggered(now, motion.stagger);
        self.empty_enter = OneShotTransition::start(now, motion.slide);
    }

    pub fn mark_filter_changed(&mut self) {
        self.cache.valid = false;
    }

    pub(crate) fn is_detail_open(&self) -> bool {
        self.detail_presence.is_open()
    }

    pub(crate) fn is_detail_more_open(&self) -> bool {
        self.detail_more_presence.is_open()
    }

    pub(crate) fn is_context_menu_open(&self) -> bool {
        self.context_menu.is_open()
    }

    pub(crate) fn is_batch_invalid_menu_open(&self) -> bool {
        self.batch_invalid_menu.is_open()
    }

    pub fn open_context_menu(&mut self, mod_name: String, x: f32, y: f32, now: Instant) {
        self.batch_invalid_menu.close(now);
        self.context_menu
            .reopen(ModContextMenu { mod_name, x, y }, now);
    }

    pub(crate) fn close_context_menu(&mut self, now: Instant) {
        self.context_menu.close(now);
    }

    pub fn toggle_batch_invalid_menu(&mut self, now: Instant) {
        if self.batch_invalid_menu.is_open() {
            self.batch_invalid_menu.close(now);
        } else {
            self.context_menu.close(now);
            self.batch_invalid_menu.open((), now);
        }
    }

    pub(crate) fn close_batch_invalid_menu(&mut self, now: Instant) {
        self.batch_invalid_menu.close(now);
    }

    pub fn trigger_rescan_spin(&mut self, now: Instant, cx: &gpui::App) {
        self.rescan_spin_until = Some(now + ThemeManager::current(cx).motion.refresh);
    }

    pub fn is_rescan_spinning(&self, now: Instant) -> bool {
        self.rescan_spin_until.is_some_and(|until| now < until)
    }

    pub fn open_detail(&mut self, mod_name: String, now: Instant, cx: &mut Context<Self>) {
        let Some(item) = self.mods.iter().find(|m| m.name == mod_name).cloned() else {
            return;
        };
        let was_open = self.detail_presence.is_open();
        let switched_mod = self.selected_mod_name.as_deref() != Some(mod_name.as_str());
        let linked_id = community_id(&item);
        self.selected_mod_name = Some(mod_name);
        self.context_menu.close(now);
        self.batch_invalid_menu.close(now);
        self.detail_more_presence.close(now);
        if !was_open || switched_mod {
            self.detail_content_enter =
                OneShotTransition::start(now, ThemeManager::current(cx).motion.enter);
        }
        if switched_mod {
            self.detail_scroll.set_offset(point(px(0.0), px(0.0)));
        }
        self.detail_presence.open(item, now);
        let retry_failed = !was_open
            && linked_id.is_some()
            && self.detail_description.mod_id == linked_id
            && matches!(
                self.detail_description.request,
                crate::features::community::DetailRequest::Error(_)
            );
        self.sync_detail_description(linked_id, retry_failed, cx);
    }

    fn dismiss_detail(&mut self, cx: &mut Context<Self>) {
        self.detail_presence.dismiss();
        self.detail_more_presence.dismiss();
        self.reset_detail_description(Some(cx));
    }

    pub(crate) fn close_detail(&mut self, now: Instant, cx: &mut Context<Self>) {
        self.detail_presence.close(now);
        self.detail_more_presence.close(now);
        self.cancel_detail_description_requests();
        self.release_detail_gifs(cx);
        if !self.detail_presence.is_mounted() {
            self.reset_detail_description(Some(cx));
        }
    }

    pub fn toggle_detail_more(&mut self, now: Instant) {
        if self.detail_more_presence.is_open() {
            self.detail_more_presence.close(now);
        } else {
            self.detail_more_presence.open((), now);
        }
    }

    pub(crate) fn close_detail_more(&mut self, now: Instant) {
        self.detail_more_presence.close(now);
    }

    fn reset_batch(&mut self) {
        self.batch_mode = false;
        self.batch_bar_presence.dismiss();
        self.batch_invalid_menu.dismiss();
    }

    pub fn sync_batch_presence(&mut self, now: Instant) {
        if !self.visible {
            if self.selected_batch.is_empty() {
                self.reset_batch();
            } else {
                self.batch_mode = true;
                self.batch_bar_presence
                    .snap_present(self.selected_batch.iter().cloned().collect());
            }
            return;
        }
        self.batch_mode = !self.selected_batch.is_empty();
        if self.selected_batch.is_empty() {
            self.batch_bar_presence.close(now);
            self.batch_invalid_menu.close(now);
        } else {
            let snapshot: Rc<[String]> = self.selected_batch.iter().cloned().collect();
            self.batch_bar_presence.open(snapshot, now);
        }
    }

    pub(crate) fn clear_batch_selection(&mut self, now: Instant) {
        self.selected_batch.clear();
        self.sync_batch_presence(now);
    }

    pub fn toggle_dir_expanded(&mut self, key: String, cx: &gpui::App) {
        let now = cx.background_executor().now();
        let now_open = if self.expanded_dirs.remove(&key) {
            false
        } else {
            self.expanded_dirs.insert(key.clone());
            true
        };
        let target = if now_open { 1.0 } else { 0.0 };
        let initial = if now_open { 0.0 } else { 1.0 };
        let entry = self
            .dir_reveal
            .entry(key)
            .or_insert_with(|| ScalarTransition::new(initial));
        entry.set_target(target, ThemeManager::current(cx).motion.slide, now);
    }

    pub fn has_pending_motion(&self, now: Instant) -> bool {
        self.interactions.is_active(now)
            || self.flip_tracker.is_active(now)
            || self.status_tracker.is_active(now)
            || self.sidebar_motion.is_active(now)
            || self.empty_enter.is_active(now)
            || self.list_enter.is_active(now)
            || self.context_menu.is_animating(now)
            || self.batch_invalid_menu.is_animating(now)
            || self.is_rescan_spinning(now)
    }

    /// 推进模组库全部短期／交互过渡动画，返回是否仍需要下一帧 vsync 刷新。
    pub(crate) fn advance_motion(&mut self, now: Instant) -> bool {
        self.frame_now = now;
        let mut active = self.interactions.advance(now);
        active |= self.sidebar_enter.advance(now);
        if let Some(until) = self.rescan_spin_until {
            if now >= until {
                self.rescan_spin_until = None;
            } else {
                active = true;
            }
        }
        active |= self.sidebar_motion.advance(now);
        active |= self.header_enter.advance(now);
        active |= self.list_enter.advance(now);
        active |= self.empty_enter.advance(now);
        active |= self.flip_tracker.advance(now);
        active |= self.status_tracker.advance(now);
        active |= self.batch_bar_presence.advance(now);
        active |= self.batch_invalid_menu.advance(now);
        active |= self.context_menu.advance(now);
        let detail_mounted = self.detail_presence.is_mounted();
        active |= self.detail_presence.advance(now);
        if detail_mounted && !self.detail_presence.is_mounted() {
            self.reset_detail_description(None);
        }
        active |= self.detail_content_enter.advance(now);
        active |= self.detail_more_presence.advance(now);

        self.dir_reveal.retain(|key, anim| {
            let running = anim.advance(now);
            if running {
                active = true;
                true
            } else {
                // 收起完成且不在展开集中的条目即可移除，保持 HashMap 精简
                self.expanded_dirs.contains(key)
            }
        });
        active
    }

    fn ensure_derived_cache(
        &mut self,
        config: &AppConfigData,
        theme: &ResolvedTheme,
        search_lower: &str,
        now: Instant,
    ) {
        if self.index.items.len() != self.mods.len()
            || self.index.categories_raw != config.categories
        {
            self.index = LibraryIndex::new(&self.mods, &config.categories);
            self.cache.valid = false;
        }
        if self.cache.valid
            && self.cache.data_epoch == self.data_epoch
            && self.cache.selected_category == self.selected_category
            && self.cache.status_filter == Some(self.status_filter)
            && self.cache.search_lower == search_lower
        {
            return;
        }

        let category = self.selected_category.as_str();
        let status_filter = self.status_filter;
        let mut count_all = 0;
        let mut count_installed = 0;
        let mut count_not_installed = 0;
        let mut count_invalid = 0;
        let mut count_updates = 0;
        // 组序取决于筛选后第一个命中的模组，组内仍按扫描顺序排列。
        let mut order = vec![None; self.index.groups.len()];
        let mut groups: Vec<Vec<usize>> = Vec::new();
        let mut visible_count = 0;
        for (source, (item, indexed)) in self.mods.iter().zip(&self.index.items).enumerate() {
            if (category != ALL_CATEGORY && indexed.category != category)
                || (!search_lower.is_empty() && !indexed.search.contains(search_lower))
            {
                continue;
            }
            let not_installed = !item.installed && !item.invalid;
            count_all += 1;
            count_installed += usize::from(item.installed);
            count_not_installed += usize::from(not_installed);
            count_invalid += usize::from(item.invalid);
            let available = self.versions.get(&item.name).is_some_and(|state| state.available());
            count_updates += usize::from(available);
            let matches = match status_filter {
                StatusFilter::All => true,
                StatusFilter::Installed => item.installed,
                StatusFilter::NotInstalled => not_installed,
                StatusFilter::Invalid => item.invalid,
                StatusFilter::Updates => available,
            };
            if matches {
                let group = *order[indexed.group].get_or_insert_with(|| {
                    groups.push(Vec::new());
                    groups.len() - 1
                });
                groups[group].push(source);
                visible_count += 1;
            }
        }
        let mut rows = Vec::with_capacity(visible_count);
        let mut flip_positions = Vec::with_capacity(visible_count);
        let mut cursor_y = 0.0_f32;
        for (group, sources) in groups.into_iter().enumerate() {
            let show_heading = category != OTHER_CATEGORY;
            if show_heading {
                cursor_y += ESTIMATED_GROUP_HEADING_H;
            }
            let row_count = sources.len();
            for (position, source) in sources.into_iter().enumerate() {
                let item = &self.mods[source];
                flip_positions.push((item.name.clone(), cursor_y));
                cursor_y += ESTIMATED_ROW_H;
                rows.push(CachedModRow {
                    group,
                    position,
                    heading: show_heading && position == 0,
                    last: position + 1 == row_count,
                    name: item.name.clone(),
                    source,
                });
            }
            cursor_y += ESTIMATED_GROUP_GAP;
        }

        let filter_switched = self.cache.status_filter.is_some()
            && self.cache.selected_category == self.selected_category
            && (self.cache.status_filter != Some(self.status_filter)
                || self.cache.search_lower != search_lower);
        let motion = &theme.motion;
        let now_empty = rows.is_empty();
        if now_empty && (!self.was_empty || filter_switched) {
            self.empty_enter = OneShotTransition::start(now, motion.slide);
        } else if !now_empty && filter_switched {
            // 同分类筛选变化时，留存且移动的项播 260ms FLIP，新进入前 6 项播错峰入场
            self.list_enter = OneShotTransition::staggered(now, motion.stagger);
        }
        self.was_empty = now_empty;

        self.flip_tracker
            .sync_positions(category, flip_positions, now);

        let mut offset = self.row_list.logical_scroll_top();
        // 未测量的行也要占用滚动范围，首个长滚轮事件才不会被预绘距离截断。
        let estimate = (cursor_y / rows.len().max(1) as f32).max(ESTIMATED_ROW_H);
        self.row_list
            .reset_with_uniform_height(rows.len(), px(estimate));
        if self.cache.selected_category == self.selected_category
            && !filter_switched
            && !rows.is_empty()
            && let Some(previous) = self.cache.rows.get(offset.item_ix)
        {
            // 同一筛选条件下重扫，优先跟随原来的模组。条目已删除时停在最近的行。
            offset.item_ix = rows
                .iter()
                .position(|row| row.name == previous.name)
                .unwrap_or_else(|| offset.item_ix.min(rows.len() - 1));
            let current = &rows[offset.item_ix];
            if previous.heading != current.heading && current.name == previous.name {
                let delta = if current.heading {
                    ESTIMATED_GROUP_HEADING_H
                } else {
                    -ESTIMATED_GROUP_HEADING_H
                };
                offset.offset_in_item = (offset.offset_in_item + px(delta)).max(px(0.0));
            }
            self.row_list.scroll_to(offset);
        }
        self.cache = ModLibraryDerivedCache {
            valid: true,
            data_epoch: self.data_epoch,
            selected_category: self.selected_category.clone(),
            status_filter: Some(status_filter),
            search_lower: search_lower.to_string(),
            display_prefix: (category != ALL_CATEGORY).then(|| format!("{category}-")),
            count_all,
            count_installed,
            count_not_installed,
            count_invalid,
            count_updates,
            rows,
            estimated_row_height: px(estimate),
        };
    }
}

fn format_imported_at(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() >= 16 {
        trimmed
            .chars()
            .take(16)
            .collect::<String>()
            .replace('T', " ")
    } else if trimmed.is_empty() {
        "未知时间".to_string()
    } else {
        trimmed.to_string()
    }
}

fn mod_install_path(mods_directory: &str, mod_name: &str) -> PathBuf {
    if mods_directory.is_empty() || mod_name.is_empty() {
        return PathBuf::new();
    }
    Path::new(mods_directory).join(mod_name)
}
