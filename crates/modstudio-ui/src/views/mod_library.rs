//! 模组库主视图（1:1 复刻原版：墨黑角色侧栏＋4 色发光呼吸框＋大标题朱红条＋斜切黑底分组＋棕色圆角卡＋440px 暗墨滑出详情抽屉＋底部暗墨批量浮条）。
//!
//! 集成全套原版动效与高性能派生缓存：
//! - 缓存分类归一化、排序、计数、筛选与分组结果，避免动画帧重复 O(N) 计算；
//! - 主标题／侧栏 360ms 入场、列表前 6 组与前 6 行 300ms 错峰入场、同分类筛选／排序 260ms FLIP 位移补间；
//! - 详情抽屉 180ms 滑入／150ms 滑出退场与可中断反向过渡、更多操作菜单 200ms／120ms 弹出退场；
//! - 文件树 `MotionReveal` 240ms 高度展开收起＋箭头 90° 平滑旋转、底部批量操作栏 300ms 回弹入场／160ms 退场。

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::f32::consts::FRAC_PI_2;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::base::motion::MotionReveal;
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Anchor, AppContext as _, Bounds, Context, Entity, InteractiveElement as _, IntoElement,
    MouseButton, ParentElement as _, Pixels, StatefulInteractiveElement as _, Styled as _,
    Transformation, Window, anchored, canvas, div, point, px, radians, rgb, size,
};
use modstudio_core::cache::format_bytes;
use modstudio_core::config::{AppConfigData, AppConfigPatch};
use modstudio_core::logger::AppLogger;
use modstudio_mods::logic::{
    ALL_CATEGORY, OTHER_CATEGORY, category_for_mod, count_by_category, filter_by_category,
    group_by_secondary_name, normalize_categories, ordered_categories,
};
use modstudio_mods::scanner::scan_mod_library;
use modstudio_mods::{BatchModAction, Installation, ModFileEntry, ModInfo};

use crate::assets::{spinning_icon, svg_icon, svg_icon_transformed};
use crate::graphics::{
    CharacterWave, mod_group_viewport_border_overlay, popup_menu_separator, popup_menu_surface,
    trapezoid_group_heading,
};
use crate::motion::{
    InteractionSample, MAX_STAGGER_DELAY, MOTION_BATCH_BAR_IN, MOTION_CHARACTER_WAVE,
    MOTION_DRAWER_IN, MOTION_DRAWER_OUT, MOTION_EXIT, MOTION_NORMAL, MOTION_POPOVER_IN,
    MOTION_POPOVER_OUT, MOTION_SLOW, MOTION_STAGGER_ITEM, ModListFlipTracker, ModStatusKind,
    ModStatusTransitionTracker, MotionCurve, OneShotTransition, PresenceTransition,
    ScalarTransition, clamp_opacity, content_in_offset_y, stagger_delay,
};
use crate::views::modals::ActiveModal;
use crate::views::sidebar::{SidebarEntry, SidebarIcon, SidebarMotionState, render_sidebar};
use crate::{ModStudioApp, theme};

const ESTIMATED_GROUP_HEADING_H: f32 = 39.0;
const ESTIMATED_GROUP_GAP: f32 = 10.0;
const ESTIMATED_ROW_H: f32 = 67.0;
const RESCAN_SPIN_DURATION: Duration = Duration::from_millis(450);

/// 模组行右键上下文菜单快照与屏幕定位。
#[derive(Debug, Clone)]
pub struct ModContextMenu {
    pub mod_name: String,
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusFilter {
    All,
    Installed,
    NotInstalled,
    Invalid,
}

#[derive(Debug, Clone)]
pub struct ActiveWave {
    pub category: String,
    pub local_x: f32,
    pub local_y: f32,
    pub started_at: Instant,
}

#[derive(Debug, Clone)]
struct CachedModRow {
    name: String,
    display_name: String,
    installed: bool,
    invalid: bool,
    meta_line: String,
    bundle_badge: Option<String>,
}

#[derive(Debug, Clone)]
struct CachedModGroup {
    label: String,
    rows: Vec<CachedModRow>,
}

#[derive(Debug, Default)]
struct ModLibraryDerivedCache {
    valid: bool,
    data_epoch: u64,
    categories_raw: Vec<String>,
    category_order_raw: Vec<String>,
    selected_category: String,
    status_filter: Option<StatusFilter>,
    search_lower: String,
    normalized_categories: Vec<String>,
    ordered_categories: Vec<String>,
    category_counts: HashMap<String, usize>,
    count_all: usize,
    count_installed: usize,
    count_not_installed: usize,
    count_invalid: usize,
    visible_names: Vec<String>,
    grouped: Vec<CachedModGroup>,
}

pub struct ModLibraryState {
    pub selected_category: String,
    pub status_filter: StatusFilter,
    pub search_input: Entity<InputState>,
    pub selected_mod_name: Option<String>,
    pub expanded_dirs: HashSet<String>,
    pub batch_mode: bool,
    pub selected_batch: HashSet<String>,
    pub mods: Vec<ModInfo>,
    pub backups_unavailable: bool,
    scanning: bool,
    scan_generation: u64,
    pub(crate) open_first_on_scan: bool,
    pending_selection: Option<String>,
    pub active_wave: Option<ActiveWave>,
    data_epoch: u64,
    cache: ModLibraryDerivedCache,
    sidebar_motion: SidebarMotionState,
    header_enter: OneShotTransition,
    list_enter: OneShotTransition,
    empty_enter: OneShotTransition,
    was_empty: bool,
    flip_tracker: ModListFlipTracker,
    status_tracker: ModStatusTransitionTracker,
    list_viewport: Rc<RefCell<Option<Bounds<Pixels>>>>,
    batch_bar_presence: PresenceTransition<Vec<String>>,
    batch_invalid_menu: PresenceTransition<()>,
    batch_anchor: Rc<Cell<Bounds<Pixels>>>,
    more_anchor: Rc<Cell<Bounds<Pixels>>>,
    context_menu: PresenceTransition<ModContextMenu>,
    detail_presence: PresenceTransition<ModInfo>,
    detail_content_enter: OneShotTransition,
    detail_more_presence: PresenceTransition<()>,
    dir_reveal: HashMap<String, ScalarTransition>,
    rescan_spin_until: Option<Instant>,
}

impl ModStudioApp {
    pub(crate) fn refresh_mod_library(
        &mut self,
        selection: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let state = &mut self.mod_lib;
        if selection.is_some() {
            state.pending_selection = selection;
        }
        state.scan_generation = state.scan_generation.wrapping_add(1);
        if state.scanning {
            return;
        }
        state.scanning = true;
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            loop {
                let Ok((generation, paths)) = this.read_with(cx, |app, _| {
                    (
                        app.mod_lib.scan_generation,
                        modstudio_mods::repository::RepoPaths::from_config(&app.config),
                    )
                }) else {
                    return;
                };
                let result = runtime
                    .spawn_blocking(move || scan_mod_library(&paths.backups_dir, &paths.mods_dir))
                    .await
                    .map_err(anyhow::Error::from)
                    .and_then(|r| r);
                if !this
                    .update(cx, |view, cx| {
                        if view.mod_lib.scan_generation != generation {
                            return true;
                        }
                        view.mod_lib.scanning = false;
                        view.mod_lib.apply_scan(&view.config, result);
                        view.mod_lib.open_first_on_scan = false;
                        view.mod_lib.pending_selection = None;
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

    pub(crate) fn reset_mod_library(&mut self, cx: &mut Context<Self>) {
        self.mod_lib.mods.clear();
        self.mod_lib.backups_unavailable = true;
        self.mod_lib.pending_selection = None;
        self.mod_lib.clear_batch_selection(true);
        self.mod_lib.close_detail(Instant::now(), true);
        self.mod_lib.mark_filter_changed();
        self.refresh_mod_library(None, cx);
    }
}

impl ModLibraryState {
    pub fn new(
        config: &AppConfigData,
        window: &mut Window,
        cx: &mut Context<ModStudioApp>,
    ) -> Self {
        let now = Instant::now();
        let search_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("搜索当前分类的模组"));
        let selected_category = if config.restore_last_category && !config.last_category.is_empty()
        {
            config.last_category.clone()
        } else {
            ALL_CATEGORY.to_string()
        };

        Self {
            selected_category,
            status_filter: StatusFilter::All,
            search_input,
            selected_mod_name: None,
            expanded_dirs: HashSet::new(),
            batch_mode: false,
            selected_batch: HashSet::new(),
            mods: Vec::new(),
            backups_unavailable: true,
            scanning: false,
            scan_generation: 0,
            open_first_on_scan: false,
            pending_selection: None,
            active_wave: None,
            data_epoch: 0,
            cache: ModLibraryDerivedCache::default(),
            sidebar_motion: SidebarMotionState::new(),
            header_enter: OneShotTransition::start(now, MOTION_SLOW, MotionCurve::MotionOut),
            list_enter: OneShotTransition::start_staggered(
                now,
                MOTION_STAGGER_ITEM,
                MotionCurve::MotionOut,
                MAX_STAGGER_DELAY,
            ),
            empty_enter: OneShotTransition::start(now, MOTION_NORMAL, MotionCurve::MotionOut),
            was_empty: false,
            flip_tracker: ModListFlipTracker::default(),
            status_tracker: ModStatusTransitionTracker::default(),
            list_viewport: Rc::new(RefCell::new(None)),
            batch_bar_presence: PresenceTransition::new(
                MOTION_BATCH_BAR_IN,
                MotionCurve::MotionSettle,
                MOTION_EXIT,
                MotionCurve::EaseIn,
            ),
            batch_anchor: Rc::default(),
            more_anchor: Rc::default(),
            batch_invalid_menu: PresenceTransition::new(
                MOTION_POPOVER_IN,
                MotionCurve::MotionOut,
                MOTION_POPOVER_OUT,
                MotionCurve::EaseIn,
            ),
            context_menu: PresenceTransition::new(
                MOTION_POPOVER_IN,
                MotionCurve::MotionOut,
                MOTION_POPOVER_OUT,
                MotionCurve::EaseIn,
            ),
            detail_presence: PresenceTransition::new(
                MOTION_DRAWER_IN,
                MotionCurve::DrawerIn,
                MOTION_DRAWER_OUT,
                MotionCurve::DrawerOut,
            ),
            detail_content_enter: OneShotTransition::settled(),
            detail_more_presence: PresenceTransition::new(
                MOTION_POPOVER_IN,
                MotionCurve::MotionOut,
                MOTION_POPOVER_OUT,
                MotionCurve::EaseIn,
            ),
            dir_reveal: HashMap::new(),
            rescan_spin_until: None,
        }
    }

    fn apply_scan(&mut self, config: &AppConfigData, result: anyhow::Result<Vec<ModInfo>>) {
        self.data_epoch = self.data_epoch.wrapping_add(1);
        self.cache.valid = false;
        match result {
            Ok(list) => {
                let count = list.len();
                self.mods = list;
                if self.open_first_on_scan
                    && let Some(item) = self.mods.first()
                {
                    self.open_detail(item.name.clone(), Instant::now(), true);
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
                    Instant::now(),
                    false,
                );
                self.backups_unavailable = false;
                let existing: HashSet<&str> = self.mods.iter().map(|m| m.name.as_str()).collect();
                self.selected_batch
                    .retain(|name| existing.contains(name.as_str()));
                if self.selected_batch.is_empty() {
                    self.batch_mode = false;
                    if self.batch_bar_presence.is_open() {
                        self.batch_bar_presence.close(Instant::now(), false);
                    }
                }
                if let Some(selected) = &self.selected_mod_name {
                    if let Some(updated) = self.mods.iter().find(|m| m.name == *selected).cloned() {
                        if let Some(slot) = self.detail_presence.active_mut() {
                            *slot = updated;
                        }
                    } else {
                        self.selected_mod_name = None;
                        self.detail_presence.close(Instant::now(), false);
                        self.detail_more_presence.close(Instant::now(), false);
                    }
                }
                AppLogger::global().info(format!(
                    "模组库扫描完成：共 {} 个模组（目录：{}）",
                    count, config.backups_directory
                ));
            }
            Err(error) => {
                self.mods.clear();
                self.selected_batch.clear();
                self.batch_mode = false;
                self.batch_bar_presence.close(Instant::now(), false);
                self.backups_unavailable = true;
                self.selected_mod_name = None;
                self.detail_presence.close(Instant::now(), false);
                self.detail_more_presence.close(Instant::now(), false);
                AppLogger::global().warning(format!(
                    "模组库扫描失败：{}，{error:#}",
                    config.backups_directory
                ));
            }
        }
    }

    /// 触发页面／分类切入时的标题与列表错峰入场动画。
    pub fn trigger_entry_motion(&mut self, now: Instant, reduced_motion: bool) {
        if reduced_motion {
            self.header_enter = OneShotTransition::settled();
            self.list_enter = OneShotTransition::settled();
            self.empty_enter = OneShotTransition::settled();
            return;
        }
        self.header_enter = OneShotTransition::start(now, MOTION_SLOW, MotionCurve::MotionOut);
        self.list_enter = OneShotTransition::start_staggered(
            now,
            MOTION_STAGGER_ITEM,
            MotionCurve::MotionOut,
            MAX_STAGGER_DELAY,
        );
        self.empty_enter = OneShotTransition::start(now, MOTION_NORMAL, MotionCurve::MotionOut);
    }

    pub fn mark_filter_changed(&mut self) {
        self.cache.valid = false;
    }

    pub fn is_detail_open(&self) -> bool {
        self.detail_presence.is_open()
    }

    pub fn is_detail_more_open(&self) -> bool {
        self.detail_more_presence.is_open()
    }

    pub fn is_context_menu_open(&self) -> bool {
        self.context_menu.is_open()
    }

    pub fn is_batch_invalid_menu_open(&self) -> bool {
        self.batch_invalid_menu.is_open()
    }

    pub fn open_context_menu(
        &mut self,
        mod_name: String,
        x: f32,
        y: f32,
        now: Instant,
        reduced_motion: bool,
    ) {
        self.batch_invalid_menu.close(now, reduced_motion);
        self.context_menu
            .reopen(ModContextMenu { mod_name, x, y }, now, reduced_motion);
    }

    pub fn close_context_menu(&mut self, now: Instant, reduced_motion: bool) {
        self.context_menu.close(now, reduced_motion);
    }

    pub fn toggle_batch_invalid_menu(&mut self, now: Instant, reduced_motion: bool) {
        if self.batch_invalid_menu.is_open() {
            self.batch_invalid_menu.close(now, reduced_motion);
        } else {
            self.context_menu.close(now, reduced_motion);
            self.batch_invalid_menu.open((), now, reduced_motion);
        }
    }

    pub fn close_batch_invalid_menu(&mut self, now: Instant, reduced_motion: bool) {
        self.batch_invalid_menu.close(now, reduced_motion);
    }

    pub fn trigger_rescan_spin(&mut self, now: Instant, reduced_motion: bool) {
        if !reduced_motion {
            self.rescan_spin_until = Some(now + RESCAN_SPIN_DURATION);
        }
    }

    pub fn is_rescan_spinning(&self, now: Instant, reduced_motion: bool) -> bool {
        !reduced_motion && self.rescan_spin_until.is_some_and(|until| now < until)
    }

    pub fn has_selected_character_palette(&self) -> bool {
        theme::character_palette(&self.selected_category).is_some()
    }

    pub fn open_detail(&mut self, mod_name: String, now: Instant, reduced_motion: bool) {
        let Some(item) = self.mods.iter().find(|m| m.name == mod_name).cloned() else {
            return;
        };
        let switched_mod = self.selected_mod_name.as_deref() != Some(mod_name.as_str());
        self.selected_mod_name = Some(mod_name);
        self.context_menu.close(now, reduced_motion);
        self.batch_invalid_menu.close(now, reduced_motion);
        self.detail_more_presence.close(now, reduced_motion);
        if !self.detail_presence.is_open() || switched_mod {
            self.detail_content_enter = if reduced_motion {
                OneShotTransition::settled()
            } else {
                OneShotTransition::start(now, MOTION_SLOW, MotionCurve::MotionOut)
            };
        }
        self.detail_presence.open(item, now, reduced_motion);
    }

    pub fn close_detail(&mut self, now: Instant, reduced_motion: bool) {
        self.detail_presence.close(now, reduced_motion);
        self.detail_more_presence.close(now, reduced_motion);
    }

    pub fn toggle_detail_more(&mut self, now: Instant, reduced_motion: bool) {
        if self.detail_more_presence.is_open() {
            self.detail_more_presence.close(now, reduced_motion);
        } else {
            self.detail_more_presence.open((), now, reduced_motion);
        }
    }

    pub fn close_detail_more(&mut self, now: Instant, reduced_motion: bool) {
        self.detail_more_presence.close(now, reduced_motion);
    }

    pub fn sync_batch_presence(&mut self, now: Instant, reduced_motion: bool) {
        self.batch_mode = !self.selected_batch.is_empty();
        if self.selected_batch.is_empty() {
            self.batch_bar_presence.close(now, reduced_motion);
            self.batch_invalid_menu.close(now, reduced_motion);
        } else {
            let snapshot: Vec<String> = self.selected_batch.iter().cloned().collect();
            self.batch_bar_presence.open(snapshot, now, reduced_motion);
        }
    }

    pub fn clear_batch_selection(&mut self, reduced_motion: bool) {
        self.selected_batch.clear();
        self.sync_batch_presence(Instant::now(), reduced_motion);
    }

    pub fn toggle_dir_expanded(&mut self, key: String, now: Instant, reduced_motion: bool) {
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
        entry.set_target(
            target,
            MOTION_NORMAL,
            MotionCurve::MotionOut,
            now,
            reduced_motion,
        );
    }

    pub fn has_pending_motion(&self, now: Instant, reduced_motion: bool) -> bool {
        self.flip_tracker.is_active(now, reduced_motion)
            || self.status_tracker.is_active(now, reduced_motion)
            || self.sidebar_motion.is_active(now, reduced_motion)
            || self.empty_enter.is_active(now, reduced_motion)
            || self.list_enter.is_active(now, reduced_motion)
            || self.context_menu.is_animating(now, reduced_motion)
            || self.batch_invalid_menu.is_animating(now, reduced_motion)
            || self.is_rescan_spinning(now, reduced_motion)
    }

    /// 推进模组库全部短期／交互过渡动画，返回是否仍需要下一帧 vsync 刷新。
    pub fn advance_motion(&mut self, now: Instant, reduced_motion: bool) -> bool {
        let mut active = false;
        if let Some(wave) = &self.active_wave {
            if reduced_motion
                || now.saturating_duration_since(wave.started_at) >= MOTION_CHARACTER_WAVE
            {
                self.active_wave = None;
            } else {
                active = true;
            }
        }
        if let Some(until) = self.rescan_spin_until {
            if reduced_motion || now >= until {
                self.rescan_spin_until = None;
            } else {
                active = true;
            }
        }
        active |= self.sidebar_motion.advance(now, reduced_motion);
        active |= self.header_enter.advance(now, reduced_motion);
        active |= self.list_enter.advance(now, reduced_motion);
        active |= self.empty_enter.advance(now, reduced_motion);
        active |= self.flip_tracker.advance(now, reduced_motion);
        active |= self.status_tracker.advance(now, reduced_motion);
        active |= self.batch_bar_presence.advance(now, reduced_motion);
        active |= self.batch_invalid_menu.advance(now, reduced_motion);
        active |= self.context_menu.advance(now, reduced_motion);
        active |= self.detail_presence.advance(now, reduced_motion);
        active |= self.detail_content_enter.advance(now, reduced_motion);
        active |= self.detail_more_presence.advance(now, reduced_motion);

        self.dir_reveal.retain(|key, anim| {
            let running = anim.advance(now, reduced_motion);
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
        search_lower: &str,
        now: Instant,
        reduced_motion: bool,
    ) {
        let up_to_date = self.cache.valid
            && self.cache.data_epoch == self.data_epoch
            && self.cache.selected_category == self.selected_category
            && self.cache.status_filter == Some(self.status_filter)
            && self.cache.search_lower == search_lower
            && self.cache.categories_raw == config.categories
            && self.cache.category_order_raw == config.category_order;
        if up_to_date {
            return;
        }

        let normalized = normalize_categories(&config.categories);
        let ordered = ordered_categories(&normalized, &config.category_order);
        let counts = count_by_category(&self.mods, &normalized);

        let category = self.selected_category.as_str();
        let in_cat = filter_by_category(&self.mods, category, &normalized);
        let searched: Vec<&ModInfo> = in_cat
            .into_iter()
            .filter(|m| search_lower.is_empty() || m.name.to_lowercase().contains(search_lower))
            .collect();

        let count_all = searched.len();
        let count_installed = searched.iter().filter(|m| m.installed).count();
        let count_not_installed = searched
            .iter()
            .filter(|m| !m.installed && !m.invalid)
            .count();
        let count_invalid = searched.iter().filter(|m| m.invalid).count();

        let status_filter = self.status_filter;
        let visible: Vec<&ModInfo> = searched
            .into_iter()
            .filter(|m| match status_filter {
                StatusFilter::All => true,
                StatusFilter::Installed => m.installed,
                StatusFilter::NotInstalled => !m.installed && !m.invalid,
                StatusFilter::Invalid => m.invalid,
            })
            .collect();

        let visible_names: Vec<String> = visible.iter().map(|m| m.name.clone()).collect();
        let groups = group_by_secondary_name(&visible, &normalized);
        let show_heading = category != OTHER_CATEGORY;
        let prefix = if category != ALL_CATEGORY {
            Some(format!("{category}-"))
        } else {
            None
        };

        let mut cached_groups = Vec::with_capacity(groups.len());
        let mut flip_positions = Vec::with_capacity(visible_names.len());
        let mut cursor_y = 0.0_f32;

        for group in groups {
            let label = if group.secondary.is_empty() {
                "其他模组".to_string()
            } else {
                group.secondary
            };
            if show_heading {
                cursor_y += ESTIMATED_GROUP_HEADING_H;
            }
            let mut rows = Vec::with_capacity(group.mods.len());
            for item in group.mods {
                flip_positions.push((item.name.clone(), cursor_y));
                cursor_y += ESTIMATED_ROW_H;

                let display_name = prefix
                    .as_deref()
                    .and_then(|p| item.name.strip_prefix(p))
                    .map(str::to_string)
                    .unwrap_or_else(|| item.name.clone());
                let meta_line = format!(
                    "{}  ·  {}",
                    format_bytes(item.size_bytes),
                    format_imported_at(&item.imported_at)
                );
                let bundle_badge = item
                    .sub_mods
                    .as_ref()
                    .filter(|s| !s.is_empty())
                    .map(|subs| format!("整合包  ·  {} 个子模组", subs.len()));

                rows.push(CachedModRow {
                    name: item.name.clone(),
                    display_name,
                    installed: item.installed,
                    invalid: item.invalid,
                    meta_line,
                    bundle_badge,
                });
            }
            cursor_y += ESTIMATED_GROUP_GAP;
            cached_groups.push(CachedModGroup { label, rows });
        }

        let filter_switched = self.cache.valid
            && self.cache.selected_category == self.selected_category
            && (self.cache.status_filter != Some(self.status_filter)
                || self.cache.search_lower != search_lower);
        let now_empty = cached_groups.is_empty();
        if now_empty && (!self.was_empty || filter_switched) && !reduced_motion {
            self.empty_enter = OneShotTransition::start(now, MOTION_NORMAL, MotionCurve::MotionOut);
        } else if !now_empty && filter_switched && !reduced_motion {
            // 同分类筛选变化时，留存且移动的项播 260ms FLIP，新进入前 6 项播错峰入场
            self.list_enter = OneShotTransition::start_staggered(
                now,
                MOTION_STAGGER_ITEM,
                MotionCurve::MotionOut,
                MAX_STAGGER_DELAY,
            );
        }
        self.was_empty = now_empty;

        self.flip_tracker
            .sync_positions(category, flip_positions, now, reduced_motion);

        self.cache = ModLibraryDerivedCache {
            valid: true,
            data_epoch: self.data_epoch,
            categories_raw: config.categories.clone(),
            category_order_raw: config.category_order.clone(),
            selected_category: self.selected_category.clone(),
            status_filter: Some(status_filter),
            search_lower: search_lower.to_string(),
            normalized_categories: normalized,
            ordered_categories: ordered,
            category_counts: counts,
            count_all,
            count_installed,
            count_not_installed,
            count_invalid,
            visible_names,
            grouped: cached_groups,
        };
    }
}

pub fn render_mod_library_view(
    app: &mut ModStudioApp,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<> {
    let search_lower = app
        .mod_lib
        .search_input
        .read(cx)
        .value()
        .trim()
        .to_lowercase();
    let now = app.frame_now;
    let reduced = app.reduced_motion;
    app.mod_lib
        .ensure_derived_cache(&app.config, &search_lower, now, reduced);

    let sidebar = render_character_sidebar(app, cx);
    let library = render_mod_list(app, &search_lower, cx);

    div()
        .relative()
        .flex()
        .size_full()
        .min_h_0()
        .child(sidebar)
        .child(library)
}

/// 顶层渲染右侧通顶 440px 暗墨详情抽屉（支持 180ms 滑入／150ms 滑出退场与可中断反向过渡）。
pub fn render_mod_detail_overlay(
    app: &ModStudioApp,
    cx: &mut Context<ModStudioApp>,
) -> Option<impl IntoElement + use<>> {
    if !app.mod_lib.detail_presence.is_mounted() {
        return None;
    }
    let normalized = if app.mod_lib.cache.valid {
        app.mod_lib.cache.normalized_categories.clone()
    } else {
        normalize_categories(&app.config.categories)
    };
    render_mod_detail_drawer(app, &normalized, cx)
}

fn render_character_sidebar(
    app: &mut ModStudioApp,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<> {
    let now = app.frame_now;
    let reduced = app.reduced_motion;
    let enter_progress = app.page_enter_progress();
    let selected = app.mod_lib.selected_category.clone();
    let color_phase = app.character_color_phase();
    let active_wave = app.mod_lib.active_wave.clone();
    let ordered = app.mod_lib.cache.ordered_categories.clone();
    let counts = app.mod_lib.cache.category_counts.clone();

    let mut items = Vec::with_capacity(ordered.len());
    for (idx, cat) in ordered.iter().enumerate() {
        let count = counts.get(cat).copied().unwrap_or(0);
        let is_active = selected == *cat;
        let palette = theme::character_palette(cat);
        let icon = match app.avatars.get_or_load(cat) {
            Some(img_rc) => SidebarIcon::Avatar(img_rc),
            None => SidebarIcon::Svg("icons/blocks.svg"),
        };
        let wave = active_wave.as_ref().and_then(|w| {
            if w.category == *cat {
                let p = (now.saturating_duration_since(w.started_at).as_secs_f32()
                    / MOTION_CHARACTER_WAVE.as_secs_f32())
                .clamp(0.0, 1.0);
                Some(CharacterWave {
                    local_x: w.local_x,
                    local_y: w.local_y,
                    progress: p,
                })
            } else {
                None
            }
        });

        let target = cat.clone();
        let has_palette = palette.is_some();
        let on_select = cx.listener(move |this, &(local_x, local_y): &(f32, f32), window, cx| {
            let click_now = Instant::now();
            let changed = this.mod_lib.selected_category != target;
            this.mod_lib.selected_category = target.clone();
            this.mod_lib.status_filter = StatusFilter::All;
            this.mod_lib.close_detail(click_now, this.reduced_motion);
            this.mod_lib.clear_batch_selection(this.reduced_motion);
            this.mod_lib.mark_filter_changed();
            if changed {
                this.mod_lib
                    .trigger_entry_motion(click_now, this.reduced_motion);
            }
            if has_palette && !this.reduced_motion {
                this.mod_lib.active_wave = Some(ActiveWave {
                    category: target.clone(),
                    local_x,
                    local_y,
                    started_at: click_now,
                });
            }
            this.apply_config_patch(
                AppConfigPatch {
                    last_category: Some(target.clone()),
                    ..Default::default()
                },
                window,
                cx,
            );
            cx.notify();
        });
        items.push(SidebarEntry {
            id: format!("cat-char-{idx}").into(),
            label: cat.clone().into(),
            icon,
            count: Some(count),
            active: is_active,
            palette,
            wave,
            on_click: Box::new(move |_, local, window, cx| on_select(&local, window, cx)),
        });
    }

    let other_count = counts.get(OTHER_CATEGORY).copied().unwrap_or(0);
    let all_count = counts.get(ALL_CATEGORY).copied().unwrap_or(0);

    let on_other = cx.listener(|this, _: &(), window, cx| {
        let click_now = Instant::now();
        let changed = this.mod_lib.selected_category != OTHER_CATEGORY;
        this.mod_lib.selected_category = OTHER_CATEGORY.to_string();
        this.mod_lib.status_filter = StatusFilter::All;
        this.mod_lib.close_detail(click_now, this.reduced_motion);
        this.mod_lib.clear_batch_selection(this.reduced_motion);
        this.mod_lib.mark_filter_changed();
        if changed {
            this.mod_lib
                .trigger_entry_motion(click_now, this.reduced_motion);
        }
        this.apply_config_patch(
            AppConfigPatch {
                last_category: Some((OTHER_CATEGORY).to_string()),
                ..Default::default()
            },
            window,
            cx,
        );
        cx.notify();
    });
    let on_all = cx.listener(|this, _: &(), window, cx| {
        let click_now = Instant::now();
        let changed = this.mod_lib.selected_category != ALL_CATEGORY;
        this.mod_lib.selected_category = ALL_CATEGORY.to_string();
        this.mod_lib.status_filter = StatusFilter::All;
        this.mod_lib.close_detail(click_now, this.reduced_motion);
        this.mod_lib.clear_batch_selection(this.reduced_motion);
        this.mod_lib.mark_filter_changed();
        if changed {
            this.mod_lib
                .trigger_entry_motion(click_now, this.reduced_motion);
        }
        this.apply_config_patch(
            AppConfigPatch {
                last_category: Some((ALL_CATEGORY).to_string()),
                ..Default::default()
            },
            window,
            cx,
        );
        cx.notify();
    });

    let footer_items = vec![
        SidebarEntry {
            id: "cat-footer-other".into(),
            label: OTHER_CATEGORY.into(),
            icon: SidebarIcon::Svg("icons/blocks.svg"),
            count: Some(other_count),
            active: selected == OTHER_CATEGORY,
            palette: None,
            wave: None,
            on_click: Box::new(move |_, _, window, cx| on_other(&(), window, cx)),
        },
        SidebarEntry {
            id: "cat-footer-all".into(),
            label: "全部模组".into(),
            icon: SidebarIcon::Svg("icons/blocks.svg"),
            count: Some(all_count),
            active: selected == ALL_CATEGORY,
            palette: None,
            wave: None,
            on_click: Box::new(move |_, _, window, cx| on_all(&(), window, cx)),
        },
    ];

    render_sidebar(
        "mod-category-sidebar-scroll",
        items,
        footer_items,
        Some("暂无角色分类"),
        color_phase,
        enter_progress,
        reduced,
        now,
        &app.interactions,
        &mut app.mod_lib.sidebar_motion,
        cx,
    )
}

fn render_mod_list(
    app: &ModStudioApp,
    search: &str,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<> {
    let now = app.frame_now;
    let reduced = app.reduced_motion;
    let category = app.mod_lib.selected_category.clone();
    let heading_title = if category == ALL_CATEGORY {
        "全部模组".to_string()
    } else {
        category.clone()
    };
    let status_filter = app.mod_lib.status_filter;
    let selected_mod = app.mod_lib.selected_mod_name.clone();
    let detail_open = app.mod_lib.is_detail_open();
    let busy = app.busy_activity.is_some();
    let selected_batch = &app.mod_lib.selected_batch;
    let selection_mode = !selected_batch.is_empty();

    let cache = &app.mod_lib.cache;
    let count_all = cache.count_all;
    let count_installed = cache.count_installed;
    let count_not_installed = cache.count_not_installed;
    let count_invalid = cache.count_invalid;
    let visible_names = &cache.visible_names;
    let all_visible_selected =
        !visible_names.is_empty() && visible_names.iter().all(|n| selected_batch.contains(n));

    let header_p = app
        .mod_lib
        .header_enter
        .sample(now, Duration::ZERO, reduced)
        .0;
    let header_opacity = clamp_opacity(header_p);
    let header_offset_y = if reduced {
        0.0
    } else {
        content_in_offset_y(header_p)
    };

    let install_all_s = app.interaction_sample("mod-install-all");
    let install_all_bg = theme::lerp_hsla(
        theme::vermilion(),
        theme::vermilion_hover(),
        install_all_s.hover_fast,
    );
    let install_all_inset = install_all_s.press_inset(reduced);
    let install_all_btn = div()
        .id("mod-install-all")
        .relative()
        .h(px(36.0))
        .w(px(88.0))
        .flex_shrink_0()
        .cursor_pointer()
        .on_hover(ModStudioApp::bind_hover(cx, "mod-install-all"))
        .on_mouse_down(
            MouseButton::Left,
            ModStudioApp::bind_press_down(cx, "mod-install-all"),
        )
        .on_mouse_up(
            MouseButton::Left,
            ModStudioApp::bind_press_up(cx, "mod-install-all"),
        )
        .on_click(cx.listener(|this, _, _, cx| {
            this.start_install_or_uninstall_all(true, cx);
        }))
        .child(
            div()
                .absolute()
                .inset(px(install_all_inset))
                .rounded(px(6.0))
                .bg(install_all_bg)
                .border_1()
                .border_color(theme::vermilion())
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(14.0))
                .font_semibold()
                .text_color(theme::cream())
                .child("全部安装"),
        );

    let uninstall_all_s = app.interaction_sample("mod-uninstall-all");
    let uninstall_all_bg = theme::lerp_hsla(
        theme::cream(),
        theme::sand_pill(),
        uninstall_all_s.hover_fast,
    );
    let uninstall_all_inset = uninstall_all_s.press_inset(reduced);
    let uninstall_all_btn = div()
        .id("mod-uninstall-all")
        .relative()
        .h(px(36.0))
        .w(px(88.0))
        .flex_shrink_0()
        .cursor_pointer()
        .on_hover(ModStudioApp::bind_hover(cx, "mod-uninstall-all"))
        .on_mouse_down(
            MouseButton::Left,
            ModStudioApp::bind_press_down(cx, "mod-uninstall-all"),
        )
        .on_mouse_up(
            MouseButton::Left,
            ModStudioApp::bind_press_up(cx, "mod-uninstall-all"),
        )
        .on_click(cx.listener(|this, _, _, cx| {
            this.start_install_or_uninstall_all(false, cx);
        }))
        .child(
            div()
                .absolute()
                .inset(px(uninstall_all_inset))
                .rounded(px(6.0))
                .bg(uninstall_all_bg)
                .border_1()
                .border_color(theme::border_control())
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(14.0))
                .font_semibold()
                .text_color(theme::ink())
                .child("全部卸载"),
        );

    let refresh_s = app.interaction_sample("mod-rescan");
    let refresh_bg = theme::lerp_hsla(theme::cream(), theme::sand_pill(), refresh_s.hover_fast);
    let refresh_inset = refresh_s.press_inset(reduced);
    let refresh_spinning = app.mod_lib.is_rescan_spinning(now, reduced);
    let refresh_btn = div()
        .id("mod-rescan")
        .relative()
        .w(px(36.0))
        .h(px(36.0))
        .flex_shrink_0()
        .cursor_pointer()
        .on_hover(ModStudioApp::bind_hover(cx, "mod-rescan"))
        .on_mouse_down(
            MouseButton::Left,
            ModStudioApp::bind_press_down(cx, "mod-rescan"),
        )
        .on_mouse_up(
            MouseButton::Left,
            ModStudioApp::bind_press_up(cx, "mod-rescan"),
        )
        .on_click(cx.listener(|this, _, _, cx| {
            this.mod_lib
                .trigger_rescan_spin(Instant::now(), this.reduced_motion);
            this.refresh_mod_library(None, cx);
            cx.notify();
        }))
        .child(
            div()
                .absolute()
                .inset(px(refresh_inset))
                .rounded(px(6.0))
                .bg(refresh_bg)
                .border_1()
                .border_color(theme::border_control())
                .flex()
                .items_center()
                .justify_center()
                .child(spinning_icon(
                    "icons/refresh-cw.svg",
                    16.0,
                    theme::ink(),
                    refresh_spinning,
                )),
        );

    // 搜索框（原版：左放大镜图标 + 全宽米白输入框，高 36px，聚焦 140ms 朱红边框平滑高亮）
    let search_focus_t = app.interaction_sample("input-mod-search").hover_fast;
    let search_border =
        theme::lerp_hsla(theme::border_control(), theme::vermilion(), search_focus_t);
    let search_row = div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .h(px(36.0))
                .px(px(10.0))
                .rounded(px(6.0))
                .bg(theme::cream())
                .border_1()
                .border_color(search_border)
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(svg_icon("icons/search.svg", 15.0, theme::muted_ink()))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(Input::new(&app.mod_lib.search_input).appearance(false)),
                ),
        )
        .child(install_all_btn)
        .child(uninstall_all_btn)
        .child(refresh_btn);

    let filter_pill = |id: &'static str,
                       label: &'static str,
                       count: usize,
                       target: StatusFilter,
                       sample: InteractionSample,
                       cx: &mut Context<ModStudioApp>| {
        let active = status_filter == target;
        let bg = if active {
            theme::lerp_hsla(
                theme::vermilion(),
                theme::vermilion_hover(),
                sample.hover_fast,
            )
        } else {
            theme::lerp_hsla(theme::sand_pill(), rgb(0xdad0bf).into(), sample.hover_fast)
        };
        let press_inset = sample.press_inset(reduced);
        div()
            .id(id)
            .relative()
            .h(px(30.0))
            .px(px(13.0))
            .rounded(px(6.0))
            .cursor_pointer()
            .on_hover(ModStudioApp::bind_hover(cx, id))
            .on_mouse_down(MouseButton::Left, ModStudioApp::bind_press_down(cx, id))
            .on_mouse_up(MouseButton::Left, ModStudioApp::bind_press_up(cx, id))
            .on_click(cx.listener(move |this, _, _, cx| {
                if this.mod_lib.status_filter == target {
                    return;
                }
                this.mod_lib.status_filter = target;
                this.mod_lib.clear_batch_selection(this.reduced_motion);
                this.mod_lib.mark_filter_changed();
                cx.notify();
            }))
            .flex()
            .items_center()
            .child(
                div()
                    .absolute()
                    .inset(px(press_inset))
                    .rounded(px(6.0))
                    .bg(bg),
            )
            .child(
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .text_size(px(12.0))
                    .font_bold()
                    .text_color(if active { theme::cream() } else { theme::ink() })
                    .child(label)
                    .child(count.to_string()),
            )
    };

    let f_all = filter_pill(
        "f-all",
        "全部",
        count_all,
        StatusFilter::All,
        app.interaction_sample("f-all"),
        cx,
    );
    let f_ins = filter_pill(
        "f-ins",
        "已安装",
        count_installed,
        StatusFilter::Installed,
        app.interaction_sample("f-ins"),
        cx,
    );
    let f_un = filter_pill(
        "f-un",
        "未安装",
        count_not_installed,
        StatusFilter::NotInstalled,
        app.interaction_sample("f-un"),
        cx,
    );
    let f_inv = filter_pill(
        "f-inv",
        "失效",
        count_invalid,
        StatusFilter::Invalid,
        app.interaction_sample("f-inv"),
        cx,
    );

    let list_viewport_writer = Rc::clone(&app.mod_lib.list_viewport);
    let mut scroll = div()
        .id("mod-list-scroll")
        .relative()
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .on_scroll(cx.listener(|_, _, _, cx| {
            cx.notify();
        }))
        .pt(px(3.0))
        .pb(if selection_mode { px(110.0) } else { px(20.0) })
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(
            canvas(
                |_, _, _| (),
                move |bounds: Bounds<Pixels>, _, _, _| {
                    *list_viewport_writer.borrow_mut() = Some(bounds);
                },
            )
            .absolute()
            .inset_0(),
        );

    let empty_p = app
        .mod_lib
        .empty_enter
        .sample(now, Duration::ZERO, reduced)
        .0;

    if app.mod_lib.scanning && app.mod_lib.mods.is_empty() {
        scroll = scroll.child(render_empty_library_state(
            "正在扫描模组库……",
            "",
            None,
            empty_p,
            reduced,
        ));
    } else if app.mod_lib.backups_unavailable {
        scroll = scroll.child(render_empty_library_state(
            "无法读取模组备份目录",
            "请前往「设置」检查并配置正确的模组备份目录。",
            None,
            empty_p,
            reduced,
        ));
    } else if cache.grouped.is_empty() {
        let filtered = !search.is_empty() || status_filter != StatusFilter::All;
        let action_btn = if filtered {
            div()
                .id("empty-clear-filter")
                .h(px(36.0))
                .px(px(16.0))
                .rounded(px(6.0))
                .bg(theme::cream())
                .border_1()
                .border_color(theme::border_control())
                .cursor_pointer()
                .hover(|s| s.bg(theme::sand_pill()))
                .flex()
                .items_center()
                .text_size(px(14.0))
                .font_semibold()
                .text_color(theme::ink())
                .on_click(cx.listener(|this, _, window, cx| {
                    this.mod_lib
                        .search_input
                        .update(cx, |s, cx| s.set_value(String::new(), window, cx));
                    this.mod_lib.status_filter = StatusFilter::All;
                    this.mod_lib.mark_filter_changed();
                    cx.notify();
                }))
                .child("清空筛选")
        } else {
            div()
                .id("empty-import-mod")
                .h(px(36.0))
                .px(px(16.0))
                .rounded(px(6.0))
                .bg(theme::vermilion())
                .cursor_pointer()
                .hover(|s| s.bg(theme::vermilion_hover()))
                .flex()
                .items_center()
                .text_size(px(14.0))
                .font_semibold()
                .text_color(theme::cream())
                .on_click(cx.listener(|this, _, window, cx| {
                    this.pick_and_enqueue_archives(window, cx);
                }))
                .child("导入模组")
        };
        scroll = scroll.child(render_empty_library_state(
            if filtered {
                "没有匹配的模组"
            } else {
                "该分类还没有模组"
            },
            if filtered {
                "试试其他搜索词，或清空筛选条件。"
            } else {
                "导入压缩包，开始整理你的异环模组。"
            },
            Some(action_btn),
            empty_p,
            reduced,
        ));
    } else {
        let show_heading = category != OTHER_CATEGORY;
        for (g_idx, group) in cache.grouped.iter().enumerate() {
            let group_alpha = stagger_delay(g_idx)
                .map(|delay| clamp_opacity(app.mod_lib.list_enter.sample(now, delay, reduced).0))
                .unwrap_or(1.0);
            let row_count = group.rows.len();

            let mut group_rows = div()
                .relative()
                .w_full()
                .p(px(2.0))
                .rounded(px(8.0))
                .overflow_hidden()
                .flex()
                .flex_col();

            for (m_idx, item) in group.rows.iter().enumerate() {
                let is_last = m_idx + 1 == row_count;
                let is_active = detail_open && selected_mod.as_deref() == Some(item.name.as_str());
                let is_checked = selected_batch.contains(&item.name);

                let row_hover_key = format!("mod-row::{}", item.name);
                let row_sample = app.interaction_sample(&row_hover_key);

                // 列表错峰入场与同分类 FLIP 位移补间（FLIP 优先，避免叠加跳动）
                let (row_offset_y, row_alpha) = if let Some((flip_dy, flip_op)) =
                    app.mod_lib.flip_tracker.sample(&item.name, now, reduced)
                {
                    (flip_dy, flip_op)
                } else if let Some(delay) = stagger_delay(m_idx) {
                    let p = app.mod_lib.list_enter.sample(now, delay, reduced).0;
                    let dy = if reduced { 0.0 } else { content_in_offset_y(p) };
                    (dy, clamp_opacity(p))
                } else {
                    (0.0, 1.0)
                };

                // 原版 `.mod-row` 240ms 平滑背景过渡
                let row_bg = if is_active || is_checked {
                    theme::mod_row_active()
                } else {
                    theme::lerp_hsla(
                        theme::mod_row_bg(),
                        theme::mod_row_hover(),
                        row_sample.hover_normal,
                    )
                };

                // 原版 `.mod-status` 状态变更 240ms 淡入与 140ms 颜色平滑过渡
                let status_kind = ModStatusKind::from_flags(item.installed, item.invalid);
                let (status_icon, status_text, target_status_color) = status_visual(status_kind);
                let (status_color, status_alpha) = if let Some((prev_kind, color_t, fade_alpha)) =
                    app.mod_lib.status_tracker.sample(&item.name, now, reduced)
                {
                    let (_, _, prev_color) = status_visual(prev_kind);
                    (
                        theme::lerp_hsla(prev_color, target_status_color, color_t),
                        fade_alpha,
                    )
                } else {
                    (target_status_color, 1.0)
                };

                let name_for_open = item.name.clone();
                let name_for_check = item.name.clone();
                let name_for_action = item.name.clone();
                let name_for_ctx = item.name.clone();
                let installed = item.installed;
                let invalid = item.invalid;

                let act_key = format!("mod-act::{}", item.name);
                let act_sample = app.interaction_sample(&act_key);
                let install_btn_base_bg = if installed || invalid {
                    theme::cream()
                } else {
                    theme::vermilion()
                };
                let install_btn_fg = if installed || invalid {
                    theme::ink()
                } else {
                    theme::cream()
                };
                let install_btn_border = if installed || invalid {
                    theme::border_control()
                } else {
                    theme::vermilion()
                };
                let install_btn_hover = if installed || invalid {
                    theme::sand_pill()
                } else {
                    theme::vermilion_hover()
                };
                let install_btn_bg = theme::lerp_hsla(
                    install_btn_base_bg,
                    install_btn_hover,
                    act_sample.hover_fast,
                );
                let install_btn_inset = act_sample.press_inset(reduced);
                let install_label = if installed {
                    "卸载"
                } else if invalid {
                    "仍要安装"
                } else {
                    "安装"
                };

                let action_btn = div()
                    .id(("mod-act", g_idx * 10000 + m_idx))
                    .relative()
                    .h(px(32.0))
                    .min_w(px(64.0))
                    .px(px(12.0))
                    .flex_shrink_0()
                    .cursor_pointer()
                    .on_hover(ModStudioApp::bind_hover(cx, act_key.clone()))
                    .on_mouse_down(
                        MouseButton::Left,
                        ModStudioApp::bind_press_down(cx, act_key.clone()),
                    )
                    .on_mouse_up(MouseButton::Left, ModStudioApp::bind_press_up(cx, act_key))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if busy {
                            return;
                        }
                        if installed {
                            this.start_uninstall_mod(name_for_action.clone(), cx);
                        } else {
                            this.start_install_mod(name_for_action.clone(), cx);
                        }
                    }))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .absolute()
                            .inset(px(install_btn_inset))
                            .rounded(px(6.0))
                            .bg(install_btn_bg)
                            .border_1()
                            .border_color(install_btn_border),
                    )
                    .child(
                        div()
                            .relative()
                            .text_size(px(12.0))
                            .font_semibold()
                            .text_color(install_btn_fg)
                            .child(install_label),
                    );

                // 原版复选框：批量模式或已选中常显，平时随行悬停 140ms 平滑渐显
                let checkbox_alpha = if selection_mode || is_checked {
                    1.0
                } else {
                    row_sample.hover_fast
                };
                let checkbox = div()
                    .id(("mod-chk", g_idx * 10000 + m_idx))
                    .w(px(22.0))
                    .h(px(22.0))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.mod_lib.selected_batch.remove(&name_for_check) {
                            this.mod_lib.selected_batch.insert(name_for_check.clone());
                        }
                        this.mod_lib
                            .sync_batch_presence(Instant::now(), this.reduced_motion);
                        cx.notify();
                    }))
                    .child(
                        div()
                            .opacity(checkbox_alpha)
                            .w(px(16.0))
                            .h(px(16.0))
                            .rounded(px(4.0))
                            .border_1()
                            .border_color(if is_checked {
                                theme::vermilion()
                            } else {
                                theme::muted_ink()
                            })
                            .bg(if is_checked {
                                theme::vermilion()
                            } else {
                                gpui_kit::transparent_black()
                            })
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(is_checked, |c| {
                                c.child(svg_icon("icons/check.svg", 12.0, theme::cream()))
                            }),
                    );

                // 原版 `.mod-package-icon`（37×40px 框线包裹／整合包图标，悬停行 240ms --motion-out 上浮 -1px）
                let pkg_icon_shift_y = if reduced {
                    0.0
                } else {
                    -row_sample.hover_normal
                };
                let pkg_icon_path = if item.bundle_badge.is_some() {
                    "icons/layers.svg"
                } else {
                    "icons/package.svg"
                };
                let package_icon = div()
                    .relative()
                    .top(px(pkg_icon_shift_y))
                    .w(px(37.0))
                    .h(px(40.0))
                    .flex_shrink_0()
                    .rounded(px(6.0))
                    .border_1()
                    .border_color(theme::mod_package_border())
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(svg_icon(pkg_icon_path, 23.0, theme::ink()));

                let row_el = div()
                    .id(("mod-row", g_idx * 10000 + m_idx))
                    .relative()
                    .top(px(row_offset_y))
                    .opacity(row_alpha)
                    .w_full()
                    .min_h(px(66.0))
                    .px(px(9.0))
                    .py(px(10.0))
                    .bg(row_bg)
                    .cursor_pointer()
                    .on_hover(ModStudioApp::bind_hover(cx, row_hover_key))
                    .flex()
                    .items_center()
                    .gap(px(9.0))
                    .when(!is_last, |el| el.border_b_1().border_color(theme::rule()))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, ev: &gpui_kit::MouseDownEvent, window, cx| {
                            if busy {
                                return;
                            }
                            let vp = window.viewport_size();
                            let max_x = (f32::from(vp.width) - 210.0).max(8.0);
                            let max_y = (f32::from(vp.height) - 390.0).max(40.0);
                            let x = f32::from(ev.position.x).clamp(8.0, max_x);
                            let y = f32::from(ev.position.y).clamp(40.0, max_y);
                            this.mod_lib.open_context_menu(
                                name_for_ctx.clone(),
                                x,
                                y,
                                Instant::now(),
                                this.reduced_motion,
                            );
                            cx.notify();
                        }),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let click_now = Instant::now();
                        this.mod_lib
                            .close_context_menu(click_now, this.reduced_motion);
                        if !this.mod_lib.selected_batch.is_empty() {
                            if !this.mod_lib.selected_batch.remove(&name_for_open) {
                                this.mod_lib.selected_batch.insert(name_for_open.clone());
                            }
                            this.mod_lib
                                .sync_batch_presence(click_now, this.reduced_motion);
                        } else {
                            this.mod_lib.open_detail(
                                name_for_open.clone(),
                                click_now,
                                this.reduced_motion,
                            );
                        }
                        cx.notify();
                    }))
                    .when(is_active, |el| {
                        el.child(
                            div()
                                .absolute()
                                .left_0()
                                .top_0()
                                .bottom_0()
                                .w(px(3.0))
                                .bg(theme::vermilion()),
                        )
                    })
                    .child(checkbox)
                    .child(package_icon)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .ml(px(3.0))
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .text_size(px(15.0))
                                    .font_bold()
                                    .text_color(theme::ink())
                                    .truncate()
                                    .child(item.display_name.clone()),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .text_size(px(10.0))
                                    .text_color(theme::muted_ink())
                                    .when_some(item.bundle_badge.clone(), |meta, badge| {
                                        meta.child(
                                            div()
                                                .font_extrabold()
                                                .text_color(theme::vermilion())
                                                .child(badge),
                                        )
                                    })
                                    .child(item.meta_line.clone()),
                            ),
                    )
                    .child(
                        div()
                            .opacity(status_alpha)
                            .flex()
                            .items_center()
                            .gap(px(4.0))
                            .flex_shrink_0()
                            .text_size(px(11.0))
                            .font_semibold()
                            .text_color(status_color)
                            .child(svg_icon(status_icon, 14.0, status_color))
                            .child(status_text),
                    )
                    .child(action_btn);

                group_rows = group_rows.child(row_el);
            }

            // 视口贴边动态裁剪 8px 圆角棕色边框叠层
            group_rows = group_rows.child(mod_group_viewport_border_overlay(Rc::clone(
                &app.mod_lib.list_viewport,
            )));

            let mut group_box = div().opacity(group_alpha).flex().flex_col();
            if show_heading {
                group_box = group_box.child(trapezoid_group_heading(group.label.clone()));
            }
            group_box = group_box.child(group_rows);
            scroll = scroll.child(group_box);
        }
    }

    // 底部居中悬浮暗墨批量操作胶囊（对齐 `.batch-surface`＋`MotionPresence` 300ms 回弹入场／160ms 淡出退场＋「标记失效」下拉菜单）
    let batch_bar = app
        .mod_lib
        .batch_bar_presence
        .sample(now, reduced)
        .map(|frame| {
            let names = frame.value.clone();
            let count = names.len();
            let interactive = !frame.exiting;
            let bar_alpha = clamp_opacity(frame.progress);
            let bar_offset_y = if reduced || frame.exiting {
                0.0
            } else {
                content_in_offset_y(frame.progress)
            };
            let visible_for_all = visible_names.clone();

            let make_batch_btn = |id: &'static str,
                                  icon: &'static str,
                                  label: &'static str,
                                  action: BatchModAction,
                                  sample: InteractionSample,
                                  cx: &mut Context<ModStudioApp>| {
                let targets = names.clone();
                let bg = theme::lerp_hsla(
                    theme::cream(),
                    theme::sand_pill(),
                    if interactive { sample.hover_fast } else { 0.0 },
                );
                let inset = if interactive {
                    sample.press_inset(reduced)
                } else {
                    0.0
                };
                div()
                    .id(id)
                    .relative()
                    .h(px(30.0))
                    .px(px(10.0))
                    .when(interactive, |b| {
                        b.cursor_pointer()
                            .on_hover(ModStudioApp::bind_hover(cx, id))
                            .on_mouse_down(MouseButton::Left, ModStudioApp::bind_press_down(cx, id))
                            .on_mouse_up(MouseButton::Left, ModStudioApp::bind_press_up(cx, id))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.mod_lib
                                    .close_batch_invalid_menu(Instant::now(), this.reduced_motion);
                                this.start_batch_action(action, targets.clone(), cx);
                            }))
                    })
                    .flex()
                    .items_center()
                    .child(div().absolute().inset(px(inset)).rounded(px(6.0)).bg(bg))
                    .child(
                        div()
                            .relative()
                            .flex()
                            .items_center()
                            .gap(px(5.0))
                            .text_size(px(11.0))
                            .font_semibold()
                            .text_color(theme::ink())
                            .child(svg_icon(icon, 13.0, theme::ink()))
                            .child(label),
                    )
            };

            let all_s = app.interaction_sample("batch-select-all");
            let b_all = div()
                .id("batch-select-all")
                .relative()
                .h(px(30.0))
                .px(px(10.0))
                .when(interactive, |b| {
                    b.cursor_pointer()
                        .on_hover(ModStudioApp::bind_hover(cx, "batch-select-all"))
                        .on_mouse_down(
                            MouseButton::Left,
                            ModStudioApp::bind_press_down(cx, "batch-select-all"),
                        )
                        .on_mouse_up(
                            MouseButton::Left,
                            ModStudioApp::bind_press_up(cx, "batch-select-all"),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if all_visible_selected {
                                this.mod_lib.selected_batch.clear();
                            } else {
                                for n in &visible_for_all {
                                    this.mod_lib.selected_batch.insert(n.clone());
                                }
                            }
                            this.mod_lib
                                .sync_batch_presence(Instant::now(), this.reduced_motion);
                            cx.notify();
                        }))
                })
                .flex()
                .items_center()
                .child(
                    div()
                        .absolute()
                        .inset(px(if interactive {
                            all_s.press_inset(reduced)
                        } else {
                            0.0
                        }))
                        .rounded(px(6.0))
                        .bg(theme::lerp_hsla(
                            theme::cream(),
                            theme::sand_pill(),
                            if interactive { all_s.hover_fast } else { 0.0 },
                        )),
                )
                .child(
                    div()
                        .relative()
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .text_size(px(11.0))
                        .font_semibold()
                        .text_color(theme::ink())
                        .child(svg_icon("icons/list-checks.svg", 13.0, theme::ink()))
                        .child("全选"),
                );

            let b_ins = make_batch_btn(
                "batch-ins",
                "icons/download.svg",
                "安装",
                BatchModAction::Install,
                app.interaction_sample("batch-ins"),
                cx,
            );
            let b_un = make_batch_btn(
                "batch-un",
                "icons/package-open.svg",
                "卸载",
                BatchModAction::Uninstall,
                app.interaction_sample("batch-un"),
                cx,
            );
            let b_re = make_batch_btn(
                "batch-re",
                "icons/refresh-ccw.svg",
                "重新安装",
                BatchModAction::Reinstall,
                app.interaction_sample("batch-re"),
                cx,
            );

            // 批量「标记失效」按钮＋原版 `.menu-surface` 暖白黑框下拉菜单（200ms 弹出／120ms 退场）
            let inv_s = app.interaction_sample("batch-inv-trigger");
            let batch_anchor = app.mod_lib.batch_anchor.clone();
            let b_inv_group = div()
                .relative()
                .child(
                    div()
                        .id("batch-inv-trigger")
                        .relative()
                        .h(px(30.0))
                        .px(px(10.0))
                        .when(interactive, |b| {
                            b.cursor_pointer()
                                .on_hover(ModStudioApp::bind_hover(cx, "batch-inv-trigger"))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    ModStudioApp::bind_press_down(cx, "batch-inv-trigger"),
                                )
                                .on_mouse_up(
                                    MouseButton::Left,
                                    ModStudioApp::bind_press_up(cx, "batch-inv-trigger"),
                                )
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.mod_lib.toggle_batch_invalid_menu(
                                        Instant::now(),
                                        this.reduced_motion,
                                    );
                                    cx.notify();
                                }))
                        })
                        .flex()
                        .items_center()
                        .child(
                            div()
                                .absolute()
                                .inset(px(if interactive {
                                    inv_s.press_inset(reduced)
                                } else {
                                    0.0
                                }))
                                .rounded(px(6.0))
                                .bg(theme::lerp_hsla(
                                    theme::cream(),
                                    theme::sand_pill(),
                                    if interactive { inv_s.hover_fast } else { 0.0 },
                                )),
                        )
                        .child(
                            div()
                                .relative()
                                .flex()
                                .items_center()
                                .gap(px(5.0))
                                .text_size(px(11.0))
                                .font_semibold()
                                .text_color(theme::ink())
                                .child(svg_icon("icons/triangle-alert.svg", 13.0, theme::ink()))
                                .child("标记失效"),
                        ),
                )
                .on_children_prepainted(move |bounds, _, _| batch_anchor.set(bounds[0]));

            let names_for_del = names.clone();
            let del_s = app.interaction_sample("batch-del");
            let b_del = div()
                .id("batch-del")
                .relative()
                .h(px(30.0))
                .px(px(10.0))
                .when(interactive, |b| {
                    b.cursor_pointer()
                        .on_hover(ModStudioApp::bind_hover(cx, "batch-del"))
                        .on_mouse_down(
                            MouseButton::Left,
                            ModStudioApp::bind_press_down(cx, "batch-del"),
                        )
                        .on_mouse_up(
                            MouseButton::Left,
                            ModStudioApp::bind_press_up(cx, "batch-del"),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.mod_lib
                                .close_batch_invalid_menu(Instant::now(), this.reduced_motion);
                            this.open_modal(
                                ActiveModal::ConfirmBatchDelete {
                                    mod_names: names_for_del.clone(),
                                },
                                cx,
                            );
                        }))
                })
                .flex()
                .items_center()
                .child(
                    div()
                        .absolute()
                        .inset(px(if interactive {
                            del_s.press_inset(reduced)
                        } else {
                            0.0
                        }))
                        .rounded(px(6.0))
                        .bg(theme::lerp_hsla(
                            theme::destructive(),
                            theme::vermilion_hover(),
                            if interactive { del_s.hover_fast } else { 0.0 },
                        )),
                )
                .child(
                    div()
                        .relative()
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .text_size(px(11.0))
                        .font_semibold()
                        .text_color(theme::cream())
                        .child(svg_icon("icons/trash.svg", 13.0, theme::cream()))
                        .child("删除"),
                );

            let cancel_s = app.interaction_sample("batch-cancel");
            let b_cancel = div()
                .id("batch-cancel")
                .relative()
                .h(px(30.0))
                .px(px(10.0))
                .when(interactive, |b| {
                    b.cursor_pointer()
                        .on_hover(ModStudioApp::bind_hover(cx, "batch-cancel"))
                        .on_mouse_down(
                            MouseButton::Left,
                            ModStudioApp::bind_press_down(cx, "batch-cancel"),
                        )
                        .on_mouse_up(
                            MouseButton::Left,
                            ModStudioApp::bind_press_up(cx, "batch-cancel"),
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.mod_lib.clear_batch_selection(this.reduced_motion);
                            cx.notify();
                        }))
                })
                .flex()
                .items_center()
                .child(
                    div()
                        .absolute()
                        .inset(px(if interactive {
                            cancel_s.press_inset(reduced)
                        } else {
                            0.0
                        }))
                        .rounded(px(6.0))
                        .bg(theme::lerp_hsla(
                            theme::cream(),
                            theme::sand_pill(),
                            if interactive {
                                cancel_s.hover_fast
                            } else {
                                0.0
                            },
                        )),
                )
                .child(
                    div()
                        .relative()
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .text_size(px(11.0))
                        .font_semibold()
                        .text_color(theme::ink())
                        .child(svg_icon("icons/x.svg", 13.0, theme::ink()))
                        .child("取消"),
                );

            div()
                .absolute()
                .bottom(px(20.0 - bar_offset_y))
                .left_0()
                .right_0()
                .opacity(bar_alpha)
                .flex()
                .justify_center()
                .child(
                    div()
                        .occlude()
                        .p(px(10.0))
                        .rounded(px(12.0))
                        .bg(theme::ink())
                        .border_1()
                        .border_color(rgb(0x8a8377))
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .px(px(8.0))
                                .text_size(px(12.0))
                                .font_semibold()
                                .text_color(theme::paper())
                                .child(format!("已选 {count} 个")),
                        )
                        .child(div().w(px(1.0)).h(px(20.0)).bg(theme::dark_rule()))
                        .child(b_all)
                        .child(b_ins)
                        .child(b_un)
                        .child(b_re)
                        .child(b_inv_group)
                        .child(b_del)
                        .child(div().w(px(1.0)).h(px(20.0)).bg(theme::dark_rule()))
                        .child(b_cancel),
                )
        });

    div()
        .relative()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .flex()
        .flex_col()
        .px(px(18.0))
        .pb(px(16.0))
        .bg(theme::surface_paper())
        .child(
            div()
                .relative()
                .top(px(header_offset_y))
                .opacity(header_opacity)
                .flex_shrink_0()
                .pt(px(18.0))
                .flex()
                .flex_col()
                .child(
                    div()
                        .min_h(px(74.0))
                        .pb(px(14.0))
                        .flex()
                        .flex_col()
                        .justify_end()
                        .child(
                            div()
                                .flex()
                                .items_end()
                                .gap(px(12.0))
                                .child(
                                    div()
                                        .text_size(px(40.0))
                                        .font_black()
                                        .line_height(px(44.0))
                                        .text_color(theme::ink())
                                        .child(heading_title),
                                )
                                .child(
                                    div()
                                        .w(px(38.0))
                                        .h(px(4.0))
                                        .mb(px(8.0))
                                        .bg(theme::vermilion()),
                                ),
                        )
                        .child(
                            div()
                                .mt(px(8.0))
                                .text_size(px(12.0))
                                .text_color(theme::ink())
                                .child(format!(
                                    "{count_all} 个模组  ·  {count_installed} 个已安装"
                                )),
                        ),
                )
                .child(search_row)
                .child(
                    div()
                        .py(px(12.0))
                        .pb(px(10.0))
                        .mb(px(6.0))
                        .border_b_1()
                        .border_color(theme::rule())
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(f_all)
                        .child(f_ins)
                        .child(f_un)
                        .child(f_inv),
                ),
        )
        .child(scroll)
        .when_some(batch_bar, |root, bar| root.child(bar))
}

fn render_empty_library_state(
    title: &'static str,
    description: &'static str,
    action: Option<gpui_kit::Stateful<gpui_kit::Div>>,
    enter_progress: f32,
    reduced_motion: bool,
) -> impl IntoElement + use<> {
    let opacity = clamp_opacity(enter_progress);
    let offset_y = if reduced_motion {
        0.0
    } else {
        content_in_offset_y(enter_progress)
    };
    div()
        .relative()
        .top(px(offset_y))
        .opacity(opacity)
        .w_full()
        .min_h(px(280.0))
        .p(px(24.0))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(14.0))
        .child(svg_icon("icons/blocks.svg", 42.0, rgb(0x9a8d7a).into()))
        .child(
            div()
                .text_size(px(19.0))
                .font_bold()
                .text_color(theme::ink())
                .child(title),
        )
        .child(
            div()
                .text_size(px(12.0))
                .text_color(rgb(0x766b5e))
                .child(description),
        )
        .when_some(action, |col, btn| col.child(btn))
}

/// 1:1 复刻原版 `.app-drawer` 440px 暗墨右侧滑出详情抽屉（支持 180ms 滑入／150ms 滑出退场＋内部 360ms 内容过渡＋文件树平滑展开旋转）。
fn render_mod_detail_drawer(
    app: &ModStudioApp,
    categories: &[String],
    cx: &mut Context<ModStudioApp>,
) -> Option<impl IntoElement + use<>> {
    let now = app.frame_now;
    let reduced = app.reduced_motion;
    let frame = app.mod_lib.detail_presence.sample(now, reduced)?;
    let item = frame.value.clone();
    let interactive = !frame.exiting;
    let busy = app.busy_activity.is_some();

    let drawer_progress = clamp_opacity(frame.progress);
    let slide_offset = if reduced {
        0.0
    } else {
        (1.0 - drawer_progress) * 440.0
    };
    let overlay_bg = theme::rgb_with_alpha(0x000000, 0.28 * drawer_progress);

    let content_p = app
        .mod_lib
        .detail_content_enter
        .sample(now, Duration::ZERO, reduced)
        .0;
    let content_alpha = clamp_opacity(content_p);
    let content_offset_y = if reduced {
        0.0
    } else {
        content_in_offset_y(content_p)
    };

    let (status_icon, status_text, status_color) = if item.invalid {
        ("icons/triangle-alert.svg", "已失效", theme::warning())
    } else if item.installed {
        ("icons/check.svg", "已安装", theme::success())
    } else {
        ("icons/circle.svg", "未安装", theme::muted_ink())
    };

    let file_count = count_files(&item.files);
    let mod_category = category_for_mod(&item, categories);

    let name_rename = item.name.clone();
    let rename_btn = div()
        .id("drawer-rename-mod")
        .w(px(28.0))
        .h(px(28.0))
        .rounded(px(6.0))
        .when(interactive, |b| {
            b.cursor_pointer()
                .hover(|s| s.bg(theme::window_control_hover()))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.open_modal_with_text(
                        ActiveModal::RenameMod {
                            mod_name: name_rename.clone(),
                        },
                        name_rename.clone(),
                        window,
                        cx,
                    );
                }))
        })
        .flex()
        .items_center()
        .justify_center()
        .child(svg_icon("icons/pencil.svg", 17.0, theme::ink_muted()));

    // 整合包子模组区
    let bundle_section = item
        .sub_mods
        .as_ref()
        .filter(|s| !s.is_empty())
        .map(|subs| {
            let mut list = div()
                .p(px(6.0))
                .rounded(px(8.0))
                .border_1()
                .border_color(theme::dark_panel_border())
                .flex()
                .flex_col()
                .gap(px(2.0));
            for (idx, sub) in subs.iter().enumerate() {
                let m_t = item.name.clone();
                let c_t = sub.name.clone();
                let next_en = !sub.enabled;
                let m_r = item.name.clone();
                let c_r = sub.name.clone();
                list = list.child(
                    div()
                        .px(px(8.0))
                        .py(px(6.0))
                        .rounded(px(4.0))
                        .hover(|s| s.bg(theme::rgb_with_alpha(0xffffff, 0.05)))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id(("drawer-sub-toggle", idx))
                                .flex_1()
                                .min_w_0()
                                .when(interactive, |b| {
                                    b.cursor_pointer().on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.start_toggle_sub_mod(
                                                m_t.clone(),
                                                c_t.clone(),
                                                next_en,
                                                cx,
                                            );
                                        },
                                    ))
                                })
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .child(svg_icon(
                                    if sub.enabled {
                                        "icons/check.svg"
                                    } else {
                                        "icons/circle.svg"
                                    },
                                    14.0,
                                    if sub.enabled {
                                        rgb(0x7ac79b).into()
                                    } else {
                                        theme::ink_muted()
                                    },
                                ))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(px(13.0))
                                        .text_color(theme::paper())
                                        .child(sub.name.clone()),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(theme::ink_muted())
                                .child(format_bytes(sub.size_bytes)),
                        )
                        .child(
                            div()
                                .id(("drawer-sub-ren", idx))
                                .p(px(3.0))
                                .rounded(px(4.0))
                                .when(interactive, |b| {
                                    b.cursor_pointer()
                                        .hover(|s| s.bg(theme::window_control_hover()))
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.open_modal_with_text(
                                                ActiveModal::RenameSubMod {
                                                    mod_name: m_r.clone(),
                                                    child_name: c_r.clone(),
                                                },
                                                c_r.clone(),
                                                window,
                                                cx,
                                            );
                                        }))
                                })
                                .child(svg_icon("icons/pencil.svg", 13.0, theme::ink_muted())),
                        ),
                );
            }
            div()
                .mb(px(20.0))
                .flex()
                .flex_col()
                .child(drawer_section_heading("子模组"))
                .child(list)
        });

    // 文件树面板（360ms 入场＋文件夹 240ms MotionReveal 展开收起与箭头 90° 旋转）
    let mut file_panel = div()
        .relative()
        .top(px(content_offset_y))
        .opacity(content_alpha)
        .p(px(6.0))
        .rounded(px(8.0))
        .border_1()
        .border_color(theme::dark_panel_border())
        .flex()
        .flex_col()
        .gap(px(2.0));
    if item.files.is_empty() {
        file_panel = file_panel.child(
            div()
                .p(px(14.0))
                .text_size(px(13.0))
                .text_color(theme::ink_muted())
                .child("此模组暂无文件"),
        );
    } else {
        let mut idx_counter = 0usize;
        let tree_rows = build_file_tree_elements(
            &item.name,
            &item.files,
            "",
            0,
            &app.mod_lib.expanded_dirs,
            &app.mod_lib.dir_reveal,
            now,
            reduced,
            interactive,
            &mut idx_counter,
            cx,
        );
        file_panel = file_panel.children(tree_rows);
    }

    // 元数据面板（360ms 入场）
    let meta_panel = div()
        .relative()
        .top(px(content_offset_y))
        .opacity(content_alpha)
        .p(px(12.0))
        .rounded(px(8.0))
        .border_1()
        .border_color(theme::dark_panel_border())
        .flex()
        .flex_col()
        .gap(px(10.0))
        .when_some(item.installation, |panel, method| {
            let label = match method {
                Installation::HardLink => "硬链接",
                Installation::Copy => "复制安装",
                Installation::NeedsRepair => "需要修复，请检查源文件后重新安装",
            };
            panel.child(drawer_meta_row("安装方式", label.to_string()))
        })
        .child(drawer_meta_row("文件大小", format_bytes(item.size_bytes)))
        .child(drawer_meta_row("文件数量", format!("{file_count} 个")))
        .child(drawer_meta_row(
            "导入时间",
            format_imported_at(&item.imported_at),
        ))
        .child(drawer_meta_row("角色分类", mod_category.to_string()))
        .child(drawer_meta_row("源目录", item.source_path.clone()));

    // 底部 2 列 6 按钮网格 + 底部 43px 主按钮
    let n_repack = item.name.clone();
    let n_reins = item.name.clone();
    let n_add = item.name.clone();
    let src_open = item.source_path.clone();
    let ins_open = app.config.mods_directory.clone();
    let installed = item.installed;

    let b_repack = drawer_white_btn(
        "d-act-repack",
        "icons/package.svg",
        "重新打包",
        busy || !interactive,
        app.interaction_sample("d-act-repack"),
        reduced,
        cx.listener(move |this, _, window, cx| {
            this.start_repackage_mod(n_repack.clone(), window, cx)
        }),
        cx,
    );
    let b_reins = drawer_white_btn(
        "d-act-reins",
        "icons/refresh-cw.svg",
        if item.installation == Some(Installation::NeedsRepair) {
            "修复安装"
        } else {
            "重新安装"
        },
        busy || !installed || !interactive,
        app.interaction_sample("d-act-reins"),
        reduced,
        cx.listener(move |this, _, _, cx| this.start_reinstall_mod(n_reins.clone(), cx)),
        cx,
    );
    let b_add = drawer_white_btn(
        "d-act-add",
        "icons/folder-input.svg",
        "添加",
        busy || !interactive,
        app.interaction_sample("d-act-add"),
        reduced,
        cx.listener(move |this, _, window, cx| {
            this.start_add_from_archive(n_add.clone(), window, cx)
        }),
        cx,
    );
    let b_open_src = drawer_white_btn(
        "d-act-open-src",
        "icons/folder-open.svg",
        "打开源目录",
        !interactive,
        app.interaction_sample("d-act-open-src"),
        reduced,
        move |_, _, _| {
            crate::open_path_detached(src_open.clone());
        },
        cx,
    );
    let b_open_ins = drawer_white_btn(
        "d-act-open-ins",
        "icons/folder-open.svg",
        "打开安装目录",
        !installed || !interactive,
        app.interaction_sample("d-act-open-ins"),
        reduced,
        move |_, _, _| {
            crate::open_path_detached(ins_open.clone());
        },
        cx,
    );
    let b_more = drawer_white_btn(
        "d-act-more",
        "icons/ellipsis.svg",
        "更多操作",
        !interactive,
        app.interaction_sample("d-act-more"),
        reduced,
        cx.listener(|this, _, _, cx| {
            this.mod_lib
                .toggle_detail_more(Instant::now(), this.reduced_motion);
            cx.notify();
        }),
        cx,
    );

    let more_anchor = app.mod_lib.more_anchor.clone();
    let n_primary = item.name.clone();
    let primary_s = app.interaction_sample("d-act-primary");
    let primary_bg = if installed {
        theme::lerp_hsla(
            theme::cream(),
            theme::sand_pill(),
            if interactive {
                primary_s.hover_fast
            } else {
                0.0
            },
        )
    } else {
        theme::lerp_hsla(
            theme::vermilion(),
            theme::vermilion_hover(),
            if interactive {
                primary_s.hover_fast
            } else {
                0.0
            },
        )
    };
    let primary_inset = if interactive {
        primary_s.press_inset(reduced)
    } else {
        0.0
    };
    let primary_scale = if interactive {
        primary_s.press_scale(reduced)
    } else {
        1.0
    };
    let primary_btn = div()
        .id("d-act-primary")
        .relative()
        .mt(px(8.0))
        .w_full()
        .h(px(43.0))
        .when(interactive, |b| {
            b.cursor_pointer()
                .on_hover(ModStudioApp::bind_hover(cx, "d-act-primary"))
                .on_mouse_down(
                    MouseButton::Left,
                    ModStudioApp::bind_press_down(cx, "d-act-primary"),
                )
                .on_mouse_up(
                    MouseButton::Left,
                    ModStudioApp::bind_press_up(cx, "d-act-primary"),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    if busy {
                        return;
                    }
                    if installed {
                        this.start_uninstall_mod(n_primary.clone(), cx);
                    } else {
                        this.start_install_mod(n_primary.clone(), cx);
                    }
                }))
        })
        .child(
            div()
                .absolute()
                .inset(px(primary_inset))
                .rounded(px(6.0))
                .bg(primary_bg)
                .border_1()
                .border_color(if installed {
                    theme::border_control()
                } else {
                    theme::vermilion()
                })
                .flex()
                .items_center()
                .justify_center()
                .gap(px(8.0))
                .text_size(px(15.0))
                .font_semibold()
                .text_color(if installed {
                    theme::ink()
                } else {
                    theme::cream()
                })
                .child(svg_icon_transformed(
                    "icons/package-open.svg",
                    17.0,
                    if installed {
                        theme::ink()
                    } else {
                        theme::cream()
                    },
                    Transformation::scale(size(primary_scale, primary_scale)),
                ))
                .child(if installed { "卸载" } else { "安装" }),
        );

    Some(
        div()
            .id("mod-detail-drawer-overlay")
            .absolute()
            .inset_0()
            .overflow_hidden()
            .flex()
            .child(
                // 左侧点击关闭抽屉的模态遮罩（随抽屉进退场同步淡入淡出，阻断底层全部鼠标交互）
                div()
                    .id("drawer-backdrop")
                    .flex_1()
                    .h_full()
                    .bg(overlay_bg)
                    .when(interactive, |b| {
                        b.on_click(cx.listener(|this, _, _, cx| {
                            this.mod_lib
                                .close_detail(Instant::now(), this.reduced_motion);
                            cx.notify();
                        }))
                    }),
            )
            .child(
                div()
                    .id("mod-detail-drawer-panel")
                    .w(px(440.0))
                    .h_full()
                    .mr(px(-slide_offset))
                    .flex_shrink_0()
                    .bg(theme::dark_panel())
                    .text_color(theme::paper())
                    .border_l(px(3.0))
                    .border_color(theme::dark_border())
                    .flex()
                    .flex_col()
                    .child(
                        // 抽屉顶栏
                        div()
                            .flex_shrink_0()
                            .px(px(30.0))
                            .pt(px(60.0))
                            .pb(px(22.0))
                            .bg(theme::dark_header())
                            .border_b_1()
                            .border_color(theme::dark_rule())
                            .flex()
                            .flex_col()
                            .items_start()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .w_full()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(
                                        div()
                                            .text_size(px(28.0))
                                            .font_extrabold()
                                            .line_height(px(34.0))
                                            .text_color(theme::paper())
                                            .child(item.name.clone()),
                                    )
                                    .child(rename_btn),
                            )
                            .child(
                                div()
                                    .px(px(8.0))
                                    .py(px(4.0))
                                    .rounded(px(4.0))
                                    .bg(theme::cream())
                                    .flex()
                                    .items_center()
                                    .gap(px(4.0))
                                    .text_size(px(11.0))
                                    .font_semibold()
                                    .text_color(status_color)
                                    .child(svg_icon(status_icon, 14.0, status_color))
                                    .child(status_text),
                            ),
                    )
                    .child(
                        // 抽屉滚区
                        div()
                            .id("drawer-body-scroll")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .px(px(22.0))
                            .pt(px(18.0))
                            .pb(px(24.0))
                            .flex()
                            .flex_col()
                            .when_some(bundle_section, |body, sec| body.child(sec))
                            .child(drawer_section_heading("文件"))
                            .child(file_panel)
                            .child(div().mt(px(24.0)).child(drawer_section_heading("信息")))
                            .child(meta_panel),
                    )
                    .child(
                        // 抽屉底栏操作区
                        div()
                            .flex_shrink_0()
                            .px(px(22.0))
                            .pt(px(12.0))
                            .pb(px(16.0))
                            .border_t_1()
                            .border_color(theme::dark_rule())
                            .flex()
                            .flex_col()
                            .on_children_prepainted(move |bounds, _, _| more_anchor.set(bounds[0]))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(8.0))
                                    .child(div().flex().gap(px(8.0)).child(b_repack).child(b_reins))
                                    .child(div().flex().gap(px(8.0)).child(b_add).child(b_open_src))
                                    .child(
                                        div().flex().gap(px(8.0)).child(b_open_ins).child(b_more),
                                    ),
                            )
                            .child(primary_btn),
                    ),
            ),
    )
}

fn drawer_section_heading(title: &'static str) -> impl IntoElement + use<> {
    div()
        .mb(px(14.0))
        .flex()
        .items_center()
        .gap(px(10.0))
        .child(div().w(px(3.0)).h(px(17.0)).bg(theme::section_accent()))
        .child(
            div()
                .text_size(px(17.0))
                .font_semibold()
                .text_color(rgb(0xf3e9dc))
                .child(title),
        )
}

fn drawer_meta_row(label: &'static str, value: String) -> impl IntoElement + use<> {
    div()
        .flex()
        .items_start()
        .gap(px(10.0))
        .text_size(px(12.0))
        .child(
            div()
                .w(px(64.0))
                .flex_shrink_0()
                .text_color(theme::ink_muted())
                .child(label),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_color(theme::paper())
                .child(value),
        )
}

#[allow(clippy::too_many_arguments)]
fn drawer_white_btn<F>(
    id: &'static str,
    icon_path: &'static str,
    label: &'static str,
    disabled: bool,
    sample: InteractionSample,
    reduced_motion: bool,
    on_click: F,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<F>
where
    F: Fn(&gpui_kit::ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
{
    let bg = theme::lerp_hsla(
        theme::cream(),
        theme::sand_pill(),
        if disabled { 0.0 } else { sample.hover_fast },
    );
    let inset = if disabled {
        0.0
    } else {
        sample.press_inset(reduced_motion)
    };
    let icon_scale = if disabled {
        1.0
    } else {
        sample.press_scale(reduced_motion)
    };

    div()
        .id(id)
        .relative()
        .flex_1()
        .min_w_0()
        .h(px(36.0))
        .opacity(if disabled { 0.45 } else { 1.0 })
        .when(!disabled, |b| {
            b.cursor_pointer()
                .on_hover(ModStudioApp::bind_hover(cx, id))
                .on_mouse_down(MouseButton::Left, ModStudioApp::bind_press_down(cx, id))
                .on_mouse_up(MouseButton::Left, ModStudioApp::bind_press_up(cx, id))
                .on_click(on_click)
        })
        .child(
            div()
                .absolute()
                .inset(px(inset))
                .px(px(8.0))
                .rounded(px(6.0))
                .bg(bg)
                .border_1()
                .border_color(theme::border_control())
                .flex()
                .items_center()
                .justify_center()
                .gap(px(6.0))
                .text_size(px(12.0))
                .font_semibold()
                .text_color(theme::ink())
                .child(svg_icon_transformed(
                    icon_path,
                    15.0,
                    theme::ink(),
                    Transformation::scale(size(icon_scale, icon_scale)),
                ))
                .child(label),
        )
}

/// 渲染原版 `.menu-item`（140ms 平滑悬停淡入浅桃红高亮或危险红高亮）。
#[allow(clippy::too_many_arguments)]
fn render_menu_item<F>(
    id: &'static str,
    icon_path: &'static str,
    label: &'static str,
    destructive: bool,
    interactive: bool,
    sample: InteractionSample,
    on_click: F,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<F>
where
    F: Fn(&gpui_kit::ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
{
    let t = if interactive { sample.hover_fast } else { 0.0 };
    let (bg, fg) = if destructive {
        (
            theme::lerp_hsla(
                gpui_kit::transparent_black(),
                theme::menu_destructive_hover(),
                t,
            ),
            theme::destructive(),
        )
    } else {
        (
            theme::lerp_hsla(gpui_kit::transparent_black(), theme::peach(), t),
            theme::lerp_hsla(theme::ink(), theme::menu_accent_fg(), t),
        )
    };
    div()
        .id(id)
        .mx(px(4.0))
        .px(px(8.0))
        .py(px(6.0))
        .rounded(px(6.0))
        .bg(bg)
        .when(interactive, |b| {
            b.cursor_pointer()
                .on_hover(ModStudioApp::bind_hover(cx, id))
                .on_click(on_click)
        })
        .flex()
        .items_center()
        .gap(px(8.0))
        .text_size(px(13.0))
        .text_color(fg)
        .child(svg_icon(icon_path, 15.0, fg))
        .child(label)
}

/// 顶层渲染模组行右键上下文菜单（1:1 复刻原版 `ModCardMenu` 与 `.menu-surface` 200ms 弹出／120ms 退场动效）。
pub fn render_mod_context_menu_overlay(
    app: &ModStudioApp,
    cx: &mut Context<ModStudioApp>,
) -> Option<impl IntoElement + use<>> {
    let now = app.frame_now;
    let reduced = app.reduced_motion;
    let frame = app.mod_lib.context_menu.sample(now, reduced)?;
    let ctx = frame.value.clone();
    let item = app
        .mod_lib
        .mods
        .iter()
        .find(|m| m.name == ctx.mod_name)
        .cloned()?;
    let interactive = !frame.exiting;
    let is_selected = app.mod_lib.selected_batch.contains(&item.name);
    let installed = item.installed;
    let invalid = item.invalid;

    let n_detail = item.name.clone();
    let n_select = item.name.clone();
    let n_toggle = item.name.clone();
    let n_reins = item.name.clone();
    let n_rename = item.name.clone();
    let n_repack = item.name.clone();
    let n_add = item.name.clone();
    let n_rep = item.name.clone();
    let n_exp = item.name.clone();
    let src_open = item.source_path.clone();
    let ins_open = app.config.mods_directory.clone();
    let n_inv = item.name.clone();
    let n_del = item.name.clone();

    let mut menu_items = div()
        .flex()
        .flex_col()
        .child(render_menu_item(
            "ctx-detail",
            "icons/info.svg",
            "查看详情",
            false,
            interactive,
            app.interaction_sample("ctx-detail"),
            cx.listener(move |this, _, _, cx| {
                let t = Instant::now();
                this.mod_lib.close_context_menu(t, this.reduced_motion);
                this.mod_lib
                    .open_detail(n_detail.clone(), t, this.reduced_motion);
                cx.notify();
            }),
            cx,
        ))
        .child(render_menu_item(
            "ctx-select",
            "icons/list-checks.svg",
            if is_selected {
                "取消选中"
            } else {
                "选中"
            },
            false,
            interactive,
            app.interaction_sample("ctx-select"),
            cx.listener(move |this, _, _, cx| {
                let t = Instant::now();
                this.mod_lib.close_context_menu(t, this.reduced_motion);
                if !this.mod_lib.selected_batch.remove(&n_select) {
                    this.mod_lib.selected_batch.insert(n_select.clone());
                }
                this.mod_lib.sync_batch_presence(t, this.reduced_motion);
                cx.notify();
            }),
            cx,
        ))
        .child(popup_menu_separator())
        .child(render_menu_item(
            "ctx-install",
            "icons/package-open.svg",
            if installed {
                "卸载"
            } else if invalid {
                "仍要安装"
            } else {
                "安装"
            },
            false,
            interactive,
            app.interaction_sample("ctx-install"),
            cx.listener(move |this, _, _, cx| {
                this.mod_lib
                    .close_context_menu(Instant::now(), this.reduced_motion);
                if installed {
                    this.start_uninstall_mod(n_toggle.clone(), cx);
                } else {
                    this.start_install_mod(n_toggle.clone(), cx);
                }
            }),
            cx,
        ));

    if installed {
        menu_items = menu_items.child(render_menu_item(
            "ctx-reinstall",
            "icons/refresh-cw.svg",
            "重新安装",
            false,
            interactive,
            app.interaction_sample("ctx-reinstall"),
            cx.listener(move |this, _, _, cx| {
                this.mod_lib
                    .close_context_menu(Instant::now(), this.reduced_motion);
                this.start_reinstall_mod(n_reins.clone(), cx);
            }),
            cx,
        ));
    }

    menu_items = menu_items
        .child(popup_menu_separator())
        .child(render_menu_item(
            "ctx-rename",
            "icons/pencil.svg",
            "重命名",
            false,
            interactive,
            app.interaction_sample("ctx-rename"),
            cx.listener(move |this, _, window, cx| {
                this.mod_lib
                    .close_context_menu(Instant::now(), this.reduced_motion);
                this.open_modal_with_text(
                    ActiveModal::RenameMod {
                        mod_name: n_rename.clone(),
                    },
                    n_rename.clone(),
                    window,
                    cx,
                );
            }),
            cx,
        ))
        .child(render_menu_item(
            "ctx-repack",
            "icons/package.svg",
            "重新打包",
            false,
            interactive,
            app.interaction_sample("ctx-repack"),
            cx.listener(move |this, _, window, cx| {
                this.mod_lib
                    .close_context_menu(Instant::now(), this.reduced_motion);
                this.start_repackage_mod(n_repack.clone(), window, cx);
            }),
            cx,
        ))
        .child(render_menu_item(
            "ctx-add",
            "icons/folder-input.svg",
            "添加",
            false,
            interactive,
            app.interaction_sample("ctx-add"),
            cx.listener(move |this, _, window, cx| {
                this.mod_lib
                    .close_context_menu(Instant::now(), this.reduced_motion);
                this.start_add_from_archive(n_add.clone(), window, cx);
            }),
            cx,
        ))
        .child(render_menu_item(
            "ctx-replace",
            "icons/circle-arrow-up.svg",
            "更新／替换",
            false,
            interactive,
            app.interaction_sample("ctx-replace"),
            cx.listener(move |this, _, window, cx| {
                this.mod_lib
                    .close_context_menu(Instant::now(), this.reduced_motion);
                this.start_replace_from_archive(n_rep.clone(), window, cx);
            }),
            cx,
        ))
        .child(render_menu_item(
            "ctx-export",
            "icons/download.svg",
            "导出",
            false,
            interactive,
            app.interaction_sample("ctx-export"),
            cx.listener(move |this, _, window, cx| {
                this.mod_lib
                    .close_context_menu(Instant::now(), this.reduced_motion);
                this.start_export_zip(n_exp.clone(), window, cx);
            }),
            cx,
        ))
        .child(popup_menu_separator())
        .child(render_menu_item(
            "ctx-open-src",
            "icons/folder-open.svg",
            "打开源目录",
            false,
            interactive,
            app.interaction_sample("ctx-open-src"),
            cx.listener(move |this, _, _, cx| {
                this.mod_lib
                    .close_context_menu(Instant::now(), this.reduced_motion);
                crate::open_path_detached(src_open.clone());
                cx.notify();
            }),
            cx,
        ));

    if installed {
        menu_items = menu_items.child(render_menu_item(
            "ctx-open-ins",
            "icons/folder-open.svg",
            "打开安装目录",
            false,
            interactive,
            app.interaction_sample("ctx-open-ins"),
            cx.listener(move |this, _, _, cx| {
                this.mod_lib
                    .close_context_menu(Instant::now(), this.reduced_motion);
                crate::open_path_detached(ins_open.clone());
                cx.notify();
            }),
            cx,
        ));
    }

    menu_items = menu_items
        .child(popup_menu_separator())
        .child(render_menu_item(
            "ctx-invalid",
            "icons/triangle-alert.svg",
            if invalid {
                "取消失效标记"
            } else {
                "标记为失效"
            },
            false,
            interactive,
            app.interaction_sample("ctx-invalid"),
            cx.listener(move |this, _, _, cx| {
                this.mod_lib
                    .close_context_menu(Instant::now(), this.reduced_motion);
                this.start_toggle_invalid(n_inv.clone(), !invalid, cx);
            }),
            cx,
        ))
        .child(popup_menu_separator())
        .child(render_menu_item(
            "ctx-delete",
            "icons/trash.svg",
            "删除模组",
            true,
            interactive,
            app.interaction_sample("ctx-delete"),
            cx.listener(move |this, _, _, cx| {
                this.mod_lib
                    .close_context_menu(Instant::now(), this.reduced_motion);
                this.open_modal(
                    ActiveModal::ConfirmDeleteMod {
                        mod_name: n_del.clone(),
                    },
                    cx,
                );
            }),
            cx,
        ));

    Some(
        anchored()
            .position(point(px(ctx.x), px(ctx.y)))
            .snap_to_window()
            .child(popup_menu_surface(
                196.0,
                frame.progress,
                frame.exiting,
                reduced,
                menu_items,
            )),
    )
}

pub fn render_batch_menu_overlay(
    app: &ModStudioApp,
    cx: &mut Context<ModStudioApp>,
) -> Option<impl IntoElement + use<>> {
    let reduced = app.reduced_motion;
    let frame = app
        .mod_lib
        .batch_invalid_menu
        .sample(app.frame_now, reduced)?;
    let names = app.mod_lib.batch_bar_presence.value()?;
    let names_mark_inv = names.clone();
    let names_unmark_inv = names.clone();
    let interactive = !frame.exiting && app.mod_lib.batch_bar_presence.is_open();
    let item_mark = render_menu_item(
        "batch-menu-mark-inv",
        "icons/triangle-alert.svg",
        "标记为失效",
        false,
        interactive,
        app.interaction_sample("batch-menu-mark-inv"),
        cx.listener(move |this, _, _, cx| {
            this.mod_lib
                .close_batch_invalid_menu(Instant::now(), this.reduced_motion);
            this.start_batch_action(BatchModAction::MarkInvalid, names_mark_inv.clone(), cx);
        }),
        cx,
    );
    let item_unmark = render_menu_item(
        "batch-menu-unmark-inv",
        "icons/check.svg",
        "取消失效标记",
        false,
        interactive,
        app.interaction_sample("batch-menu-unmark-inv"),
        cx.listener(move |this, _, _, cx| {
            this.mod_lib
                .close_batch_invalid_menu(Instant::now(), this.reduced_motion);
            this.start_batch_action(BatchModAction::UnmarkInvalid, names_unmark_inv.clone(), cx);
        }),
        cx,
    );
    Some(
        anchored()
            .anchor(Anchor::BottomRight)
            .attach(app.mod_lib.batch_anchor.get(), Anchor::TopRight)
            .offset(point(px(0.), px(-8.)))
            .snap_to_window()
            .child(popup_menu_surface(
                150.0,
                frame.progress,
                frame.exiting,
                reduced,
                div().flex().flex_col().child(item_mark).child(item_unmark),
            )),
    )
}

pub fn render_more_menu_overlay(
    app: &ModStudioApp,
    cx: &mut Context<ModStudioApp>,
) -> Option<impl IntoElement + use<>> {
    let reduced = app.reduced_motion;
    let frame = app
        .mod_lib
        .detail_more_presence
        .sample(app.frame_now, reduced)?;
    let item = app.mod_lib.detail_presence.value()?;
    let invalid = item.invalid;
    let interactive = !frame.exiting && app.mod_lib.is_detail_open();
    let n_rep = item.name.clone();
    let n_exp = item.name.clone();
    let n_inv = item.name.clone();
    let n_del = item.name.clone();
    let menu_list = div()
        .flex()
        .flex_col()
        .child(render_menu_item(
            "d-more-replace",
            "icons/circle-arrow-up.svg",
            "更新／替换",
            false,
            interactive,
            app.interaction_sample("d-more-replace"),
            cx.listener(move |this, _, window, cx| {
                this.mod_lib
                    .close_detail_more(Instant::now(), this.reduced_motion);
                this.start_replace_from_archive(n_rep.clone(), window, cx);
            }),
            cx,
        ))
        .child(render_menu_item(
            "d-more-export",
            "icons/download.svg",
            "导出",
            false,
            interactive,
            app.interaction_sample("d-more-export"),
            cx.listener(move |this, _, window, cx| {
                this.mod_lib
                    .close_detail_more(Instant::now(), this.reduced_motion);
                this.start_export_zip(n_exp.clone(), window, cx);
            }),
            cx,
        ))
        .child(popup_menu_separator())
        .child(render_menu_item(
            "d-more-invalid",
            "icons/triangle-alert.svg",
            if invalid {
                "取消失效标记"
            } else {
                "标记为失效"
            },
            false,
            interactive,
            app.interaction_sample("d-more-invalid"),
            cx.listener(move |this, _, _, cx| {
                this.mod_lib
                    .close_detail_more(Instant::now(), this.reduced_motion);
                this.start_toggle_invalid(n_inv.clone(), !invalid, cx);
            }),
            cx,
        ))
        .child(popup_menu_separator())
        .child(render_menu_item(
            "d-more-delete",
            "icons/trash.svg",
            "删除模组",
            true,
            interactive,
            app.interaction_sample("d-more-delete"),
            cx.listener(move |this, _, _, cx| {
                this.mod_lib
                    .close_detail_more(Instant::now(), this.reduced_motion);
                this.open_modal(
                    ActiveModal::ConfirmDeleteMod {
                        mod_name: n_del.clone(),
                    },
                    cx,
                );
            }),
            cx,
        ));
    Some(
        anchored()
            .anchor(Anchor::BottomRight)
            .attach(app.mod_lib.more_anchor.get(), Anchor::TopRight)
            .offset(point(px(0.), px(-10.)))
            .snap_to_window()
            .child(popup_menu_surface(
                188.0,
                frame.progress,
                frame.exiting,
                reduced,
                menu_list,
            )),
    )
}

fn status_visual(kind: ModStatusKind) -> (&'static str, &'static str, gpui_kit::Hsla) {
    match kind {
        ModStatusKind::Invalid => ("icons/triangle-alert.svg", "已失效", theme::warning()),
        ModStatusKind::Installed => ("icons/check.svg", "已安装", theme::success()),
        ModStatusKind::Uninstalled => ("icons/circle.svg", "未安装", theme::muted_ink()),
    }
}

#[allow(clippy::too_many_arguments)]
fn build_file_tree_elements(
    mod_name: &str,
    entries: &[ModFileEntry],
    base_rel: &str,
    depth: usize,
    expanded: &HashSet<String>,
    dir_reveal: &HashMap<String, ScalarTransition>,
    now: Instant,
    reduced_motion: bool,
    interactive: bool,
    counter: &mut usize,
    cx: &mut Context<ModStudioApp>,
) -> Vec<gpui_kit::AnyElement> {
    let mut out = Vec::with_capacity(entries.len());
    for entry in entries {
        let rel = if base_rel.is_empty() {
            entry.name.clone()
        } else {
            format!("{base_rel}/{}", entry.name)
        };
        let key = format!("{mod_name}::{rel}");
        let idx = *counter;
        *counter += 1;

        if entry.directory {
            let is_open = expanded.contains(&key);
            let reveal_progress = dir_reveal
                .get(&key)
                .map(|anim| anim.value(now, reduced_motion).clamp(0.0, 1.0))
                .unwrap_or(if is_open { 1.0 } else { 0.0 });
            let k_click = key.clone();

            let chevron = svg_icon_transformed(
                "icons/chevron-right.svg",
                13.0,
                theme::ink_muted(),
                Transformation::rotate(radians(FRAC_PI_2 * reveal_progress)),
            );

            let header = div()
                .id(("ft-dir", idx))
                .pl(px(8.0 + depth as f32 * 14.0))
                .pr(px(8.0))
                .py(px(5.0))
                .rounded(px(4.0))
                .when(interactive, |b| {
                    b.cursor_pointer()
                        .hover(|s| s.bg(theme::rgb_with_alpha(0xffffff, 0.05)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.mod_lib.toggle_dir_expanded(
                                k_click.clone(),
                                Instant::now(),
                                this.reduced_motion,
                            );
                            cx.notify();
                        }))
                })
                .flex()
                .items_center()
                .gap(px(6.0))
                .text_size(px(13.0))
                .text_color(theme::paper())
                .child(chevron)
                .child(svg_icon("icons/folder.svg", 14.0, theme::ink_muted()))
                .child(div().flex_1().truncate().child(entry.name.clone()));

            let mut node = div().w_full().flex().flex_col().child(header);
            if reveal_progress > 0.005 {
                let child_el = if entry.children.is_empty() {
                    div()
                        .pl(px(26.0 + (depth + 1) as f32 * 14.0))
                        .py(px(4.0))
                        .text_size(px(11.0))
                        .text_color(theme::ink_muted())
                        .child("空文件夹")
                        .into_any_element()
                } else {
                    let sub_rows = build_file_tree_elements(
                        mod_name,
                        &entry.children,
                        &rel,
                        depth + 1,
                        expanded,
                        dir_reveal,
                        now,
                        reduced_motion,
                        interactive && is_open,
                        counter,
                        cx,
                    );
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .children(sub_rows)
                        .into_any_element()
                };
                node = node.child(MotionReveal::new(
                    ("ft-reveal", idx),
                    reveal_progress,
                    child_el,
                ));
            }
            out.push(node.into_any_element());
        } else {
            let lower = entry.name.to_ascii_lowercase();
            let is_pkg =
                lower.ends_with(".pak") || lower.ends_with(".ucas") || lower.ends_with(".utoc");
            let m_ren = mod_name.to_string();
            let r_ren = rel.clone();
            let f_name = entry.name.clone();
            let row = div()
                .id(("ft-file", idx))
                .pl(px(10.0 + depth as f32 * 14.0))
                .pr(px(8.0))
                .py(px(5.0))
                .rounded(px(4.0))
                .hover(|s| s.bg(theme::rgb_with_alpha(0xffffff, 0.05)))
                .flex()
                .items_center()
                .gap(px(8.0))
                .text_size(px(13.0))
                .text_color(theme::paper())
                .child(svg_icon("icons/file.svg", 14.0, theme::ink_muted()))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(entry.name.clone()),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(theme::ink_muted())
                        .child(format_bytes(entry.size_bytes)),
                )
                .child(
                    div()
                        .id(("ft-ren", idx))
                        .p(px(2.0))
                        .rounded(px(4.0))
                        .when(interactive, |b| {
                            b.cursor_pointer()
                                .hover(|s| s.bg(theme::window_control_hover()))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.open_modal_with_text(
                                        ActiveModal::RenameFile {
                                            mod_name: m_ren.clone(),
                                            rel_path: r_ren.clone(),
                                            is_package_file: is_pkg,
                                        },
                                        f_name.clone(),
                                        window,
                                        cx,
                                    );
                                }))
                        })
                        .child(svg_icon("icons/pencil.svg", 12.0, theme::ink_muted())),
                );
            out.push(row.into_any_element());
        }
    }
    out
}

fn count_files(entries: &[ModFileEntry]) -> usize {
    entries
        .iter()
        .map(|e| {
            if e.directory {
                count_files(&e.children)
            } else {
                1
            }
        })
        .sum()
}

fn format_imported_at(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() >= 16 {
        trimmed[..16].replace('T', " ")
    } else if trimmed.is_empty() {
        "未知时间".to_string()
    } else {
        trimmed.to_string()
    }
}

/// 调整配置文件中的分类显示顺序并立即持久化。
pub fn swap_category_order(
    app: &mut ModStudioApp,
    from_idx: usize,
    to_idx: usize,
    window: &mut Window,
    cx: &mut Context<ModStudioApp>,
) {
    let config = &app.config;
    let normalized = normalize_categories(&config.categories);
    let mut ordered = ordered_categories(&normalized, &config.category_order);
    if from_idx >= ordered.len() || to_idx >= ordered.len() || from_idx == to_idx {
        return;
    }
    ordered.swap(from_idx, to_idx);
    app.apply_config_patch(
        AppConfigPatch {
            category_order: Some(ordered),
            ..Default::default()
        },
        window,
        cx,
    );
}
