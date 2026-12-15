//! 分组设置工作区（严格对齐原版 `SettingsView`：5 项墨黑侧栏 ＋ 950px 居中极简表单 ＋ 胶囊开关）。

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::component::StyledExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{
    Editor, EditorState, GutterStyle, Input, InputEvent, InputState, TextDecoration,
    TextDecorationCollection,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Anchor, AppContext as _, Bounds, Context, Entity, FontStyle, FontWeight, HighlightStyle,
    InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton, ParentElement as _, Pixels,
    Role, SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Task,
    UnderlineStyle, Window, anchored, div, point, px, relative, rgb,
};
use modstudio_community::YoudaoCredentialsStatus;
use modstudio_community::youdao::{clear_credentials, get_credentials_status, save_credentials};
use modstudio_core::cache::{CacheKind, CacheSizes, format_bytes};
use modstudio_core::config::{
    AppConfigData, AppConfigPatch, ConfigFileConflict, read_config_file, save_config_file,
};
use modstudio_core::logger::AppLogger;
use modstudio_mods::logic::{normalize_categories, secondary_name_for_mod};

use crate::assets::svg_icon;
use crate::graphics::{popup_menu_separator, popup_menu_surface};
use crate::motion::{
    InteractionMotionBank, MAX_STAGGER_DELAY, MOTION_NORMAL, MOTION_POPOVER_IN, MOTION_POPOVER_OUT,
    MOTION_SLOW, MOTION_STAGGER_ITEM, MotionCurve, OneShotTransition, PresenceTransition,
    ScalarTransition, clamp_opacity, content_in_offset_y, stagger_delay,
};
use crate::views::sidebar::{SidebarEntry, SidebarIcon, SidebarMotionState, render_sidebar};
use crate::{ModStudioApp, theme};

const INI_AUTOSAVE_DELAY: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsSection {
    General,
    Workbench,
    Preferences,
    Translation,
    Advanced,
}

impl SettingsSection {
    fn title(self) -> &'static str {
        match self {
            Self::General => "通用",
            Self::Workbench => "工作台",
            Self::Preferences => "操作偏好",
            Self::Translation => "有道翻译",
            Self::Advanced => "高级",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CacheSizesState {
    Loading,
    Loaded(CacheSizes),
    Error,
}

impl CacheSizesState {
    pub fn format_total(self) -> String {
        match self {
            Self::Loading => "读取中…".to_string(),
            Self::Loaded(sizes) => format_bytes(sizes.total()),
            Self::Error => "无法读取".to_string(),
        }
    }

    pub fn format_kind(self, kind: CacheKind) -> String {
        match self {
            Self::Loading => "读取中…".to_string(),
            Self::Loaded(sizes) => format_bytes(sizes.get(kind)),
            Self::Error => "无法读取".to_string(),
        }
    }
}

pub struct SettingsViewState {
    pub section: SettingsSection,
    pub(crate) group_picker: PresenceTransition<InteractionMotionBank>,
    group_anchor: Rc<Cell<Bounds<Pixels>>>,
    pub game_dir_input: Entity<InputState>,
    pub backups_dir_input: Entity<InputState>,
    pub bg_service_exe_input: Entity<InputState>,
    pub aes_key_input: Entity<InputState>,
    pub mapping_input: Entity<InputState>,
    pub youdao_id_input: Entity<InputState>,
    pub youdao_secret_input: Entity<InputState>,
    pub youdao_status: YoudaoCredentialsStatus,
    ini_editor: Entity<EditorState>,
    ini_highlighting: TextDecorationCollection,
    ini_original: Option<String>,
    ini_error: Option<String>,
    ini_conflict: bool,
    ini_save_task: Option<Task<()>>,
    pub cache_sizes: CacheSizesState,
    cache_sizes_request_id: u64,
    _subscriptions: Vec<Subscription>,
    sidebar_motion: SidebarMotionState,
    heading_enter: OneShotTransition,
    items_enter: OneShotTransition,
    toggle_anims: HashMap<&'static str, ScalarTransition>,
}

impl SettingsViewState {
    pub fn new(
        config: &AppConfigData,
        window: &mut Window,
        cx: &mut Context<ModStudioApp>,
    ) -> Self {
        let game_dir_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder("游戏安装根目录");
            s.set_value(config.game_directory.clone(), window, cx);
            s
        });
        let backups_dir_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder("模组备份目录");
            s.set_value(config.backups_directory.clone(), window, cx);
            s
        });
        let bg_service_exe_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx)
                .placeholder("选择 SmartBackground 可执行文件（.exe），留空则不启用");
            s.set_value(config.bg_service_exe.clone(), window, cx);
            s
        });
        let aes_key_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder("0x 开头的 64 位十六进制密钥");
            s.set_value(config.workbench_aes_key.clone(), window, cx);
            s
        });
        let mapping_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder("留空则使用内置映射文件。");
            s.set_value(config.workbench_mapping.clone(), window, cx);
            s
        });
        let youdao_status = if cfg!(test) {
            YoudaoCredentialsStatus::default()
        } else {
            get_credentials_status().unwrap_or_default()
        };
        let initial_youdao_id = youdao_status.app_id.clone();
        let youdao_id_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder("有道智云大模型翻译应用 ID");
            s.set_value(initial_youdao_id, window, cx);
            s
        });
        let youdao_secret_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("有道应用密钥（更新应用 ID 时留空可沿用已保存密钥）")
        });

        let (ini_original, ini_error) = if cfg!(test) {
            (Some(String::new()), None)
        } else {
            match read_config_file() {
                Ok(raw) => (Some(raw), None),
                Err(error) => (None, Some(format!("{error:#}"))),
            }
        };
        let ini_text = ini_original
            .as_deref()
            .map(normalize_ini_text)
            .unwrap_or_default();
        let ini_editor = cx.new(|cx| {
            let mut editor = EditorState::new(window, cx).soft_wrap(false);
            editor.set_value(ini_text, window, cx);
            editor
        });

        let ini_highlighting = ini_editor.update(cx, |editor, cx| {
            editor.create_decorations_collection(ini_decorations(editor.value().as_ref()), cx)
        });

        let now = Instant::now();
        let mut toggle_anims = HashMap::new();
        toggle_anims.insert(
            "set-toggle-pack",
            ScalarTransition::new(if config.auto_use_last_packaging_path {
                1.0
            } else {
                0.0
            }),
        );
        toggle_anims.insert(
            "set-toggle-restore",
            ScalarTransition::new(if config.restore_last_category {
                1.0
            } else {
                0.0
            }),
        );
        toggle_anims.insert(
            "set-toggle-gb-install",
            ScalarTransition::new(if config.gamebanana_install_after_download {
                1.0
            } else {
                0.0
            }),
        );
        toggle_anims.insert(
            "set-toggle-fps",
            ScalarTransition::new(if config.fps_counter_enabled { 1.0 } else { 0.0 }),
        );

        let subscriptions = vec![
            cx.subscribe_in(
                &game_dir_input,
                window,
                |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::Focus | InputEvent::Blur => {
                        this.interactions.set_focus(
                            "input-set-game",
                            matches!(event, InputEvent::Focus),
                            Instant::now(),
                            this.reduced_motion,
                        );
                        if matches!(event, InputEvent::Blur) {
                            this.commit_game_dir(window, cx);
                        }
                        cx.notify();
                    }
                    InputEvent::PressEnter { .. } => {
                        this.commit_game_dir(window, cx);
                    }
                    _ => {}
                },
            ),
            cx.subscribe_in(
                &backups_dir_input,
                window,
                |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::Focus | InputEvent::Blur => {
                        this.interactions.set_focus(
                            "input-set-backups",
                            matches!(event, InputEvent::Focus),
                            Instant::now(),
                            this.reduced_motion,
                        );
                        if matches!(event, InputEvent::Blur) {
                            this.commit_backups_dir(window, cx);
                        }
                        cx.notify();
                    }
                    InputEvent::PressEnter { .. } => {
                        this.commit_backups_dir(window, cx);
                    }
                    _ => {}
                },
            ),
            cx.subscribe_in(
                &bg_service_exe_input,
                window,
                |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::Focus | InputEvent::Blur => {
                        this.interactions.set_focus(
                            "input-set-bg-exe",
                            matches!(event, InputEvent::Focus),
                            Instant::now(),
                            this.reduced_motion,
                        );
                        if matches!(event, InputEvent::Blur) {
                            this.commit_bg_service_exe(window, cx);
                        }
                        cx.notify();
                    }
                    InputEvent::PressEnter { .. } => {
                        this.commit_bg_service_exe(window, cx);
                    }
                    _ => {}
                },
            ),
            cx.subscribe_in(
                &aes_key_input,
                window,
                |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::Focus | InputEvent::Blur => {
                        this.interactions.set_focus(
                            "input-set-aes",
                            matches!(event, InputEvent::Focus),
                            Instant::now(),
                            this.reduced_motion,
                        );
                        if matches!(event, InputEvent::Blur) {
                            this.commit_aes_key(window, cx);
                        }
                        cx.notify();
                    }
                    InputEvent::PressEnter { .. } => {
                        this.commit_aes_key(window, cx);
                    }
                    _ => {}
                },
            ),
            cx.subscribe_in(
                &mapping_input,
                window,
                |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::Focus | InputEvent::Blur => {
                        this.interactions.set_focus(
                            "input-set-mapping",
                            matches!(event, InputEvent::Focus),
                            Instant::now(),
                            this.reduced_motion,
                        );
                        if matches!(event, InputEvent::Blur) {
                            this.commit_workbench_mapping(window, cx);
                        }
                        cx.notify();
                    }
                    InputEvent::PressEnter { .. } => {
                        this.commit_workbench_mapping(window, cx);
                    }
                    _ => {}
                },
            ),
            cx.subscribe_in(
                &youdao_id_input,
                window,
                |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::Focus | InputEvent::Blur => {
                        this.interactions.set_focus(
                            "input-set-youdao-id",
                            matches!(event, InputEvent::Focus),
                            Instant::now(),
                            this.reduced_motion,
                        );
                        if matches!(event, InputEvent::Blur) {
                            this.commit_youdao_credentials(window, cx);
                        }
                        cx.notify();
                    }
                    InputEvent::PressEnter { .. } => {
                        this.commit_youdao_credentials(window, cx);
                    }
                    _ => {}
                },
            ),
            cx.subscribe_in(
                &youdao_secret_input,
                window,
                |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::Focus | InputEvent::Blur => {
                        this.interactions.set_focus(
                            "input-set-youdao-secret",
                            matches!(event, InputEvent::Focus),
                            Instant::now(),
                            this.reduced_motion,
                        );
                        if matches!(event, InputEvent::Blur) {
                            this.commit_youdao_credentials(window, cx);
                        }
                        cx.notify();
                    }
                    InputEvent::PressEnter { .. } => {
                        this.commit_youdao_credentials(window, cx);
                    }
                    _ => {}
                },
            ),
            cx.subscribe_in(&ini_editor, window, |this, editor, event, window, cx| {
                if matches!(event, InputEvent::Change) {
                    let decorations = ini_decorations(editor.read(cx).value().as_ref());
                    this.settings.ini_highlighting.set(decorations, cx);
                    if !this.settings.ini_conflict {
                        this.settings.ini_error = None;
                        this.settings.ini_save_task = this.settings.ini_dirty(cx).then(|| {
                            cx.spawn_in(window, async move |view, cx| {
                                cx.background_executor().timer(INI_AUTOSAVE_DELAY).await;
                                let _ = cx.update(|window, cx| {
                                    let _ = view.update(cx, |this, cx| {
                                        this.commit_ini_file(window, cx);
                                    });
                                });
                            })
                        });
                    }
                    cx.notify();
                }
            }),
        ];

        Self {
            section: SettingsSection::General,
            group_picker: PresenceTransition::new(
                MOTION_POPOVER_IN,
                MotionCurve::MotionOut,
                MOTION_POPOVER_OUT,
                MotionCurve::EaseIn,
            ),
            group_anchor: Rc::default(),
            game_dir_input,
            backups_dir_input,
            bg_service_exe_input,
            aes_key_input,
            mapping_input,
            youdao_id_input,
            youdao_secret_input,
            youdao_status,
            ini_editor,
            ini_highlighting,
            ini_original,
            ini_error,
            ini_conflict: false,
            ini_save_task: None,
            cache_sizes: CacheSizesState::Loading,
            cache_sizes_request_id: 0,
            _subscriptions: subscriptions,
            sidebar_motion: SidebarMotionState::new(),
            heading_enter: OneShotTransition::start(now, MOTION_SLOW, MotionCurve::MotionOut),
            items_enter: OneShotTransition::start_staggered(
                now,
                MOTION_STAGGER_ITEM,
                MotionCurve::MotionOut,
                MAX_STAGGER_DELAY,
            ),
            toggle_anims,
        }
    }

    pub fn trigger_entry_motion(&mut self, now: Instant, reduced_motion: bool) {
        if reduced_motion {
            self.heading_enter = OneShotTransition::settled();
            self.items_enter = OneShotTransition::settled();
            return;
        }
        self.heading_enter = OneShotTransition::start(now, MOTION_SLOW, MotionCurve::MotionOut);
        self.items_enter = OneShotTransition::start_staggered(
            now,
            MOTION_STAGGER_ITEM,
            MotionCurve::MotionOut,
            MAX_STAGGER_DELAY,
        );
    }

    pub fn animate_toggle(
        &mut self,
        id: &'static str,
        next_checked: bool,
        now: Instant,
        reduced_motion: bool,
    ) {
        let initial = if next_checked { 0.0 } else { 1.0 };
        let entry = self
            .toggle_anims
            .entry(id)
            .or_insert_with(|| ScalarTransition::new(initial));
        entry.set_target(
            if next_checked { 1.0 } else { 0.0 },
            MOTION_NORMAL,
            MotionCurve::MotionSettle,
            now,
            reduced_motion,
        );
    }

    fn toggle_thumb_t(
        &self,
        id: &'static str,
        checked: bool,
        now: Instant,
        reduced_motion: bool,
    ) -> f32 {
        self.toggle_anims
            .get(id)
            .map(|anim| anim.value(now, reduced_motion).clamp(0.0, 1.0))
            .unwrap_or(if checked { 1.0 } else { 0.0 })
    }

    pub fn has_pending_motion(&self, now: Instant, reduced_motion: bool) -> bool {
        self.sidebar_motion.is_active(now, reduced_motion)
            || self.group_picker.is_animating(now, reduced_motion)
    }

    pub fn advance_motion(&mut self, now: Instant, reduced_motion: bool) -> bool {
        let mut active = false;
        active |= self.sidebar_motion.advance(now, reduced_motion);
        active |= self.heading_enter.advance(now, reduced_motion);
        active |= self.items_enter.advance(now, reduced_motion);
        active |= self.group_picker.advance(now, reduced_motion);
        if let Some(items) = self.group_picker.value_mut() {
            active |= items.advance(now, reduced_motion);
        }
        for anim in self.toggle_anims.values_mut() {
            active |= anim.advance(now, reduced_motion);
        }
        active
    }

    pub fn sync_from_config(
        &mut self,
        config: &AppConfigData,
        window: &mut Window,
        cx: &mut Context<ModStudioApp>,
    ) {
        set_input_if_changed(&self.game_dir_input, &config.game_directory, window, cx);
        set_input_if_changed(
            &self.backups_dir_input,
            &config.backups_directory,
            window,
            cx,
        );
        set_input_if_changed(
            &self.bg_service_exe_input,
            &config.bg_service_exe,
            window,
            cx,
        );
        set_input_if_changed(&self.aes_key_input, &config.workbench_aes_key, window, cx);
        set_input_if_changed(&self.mapping_input, &config.workbench_mapping, window, cx);
        self.refresh_ini_text(window, cx);
    }

    fn ini_dirty(&self, cx: &gpui_kit::App) -> bool {
        self.ini_original.as_deref().is_some_and(|original| {
            self.ini_editor.read(cx).value().as_ref() != normalize_ini_text(original)
        })
    }

    pub(crate) fn refresh_ini_text(&mut self, window: &mut Window, cx: &mut Context<ModStudioApp>) {
        if !self.ini_dirty(cx) {
            self.reload_ini_text(window, cx);
        }
    }

    fn reload_ini_text(&mut self, window: &mut Window, cx: &mut Context<ModStudioApp>) {
        match read_config_file() {
            Ok(raw) => {
                let text = normalize_ini_text(&raw);
                self.ini_original = Some(raw);
                self.ini_error = None;
                self.ini_conflict = false;
                self.ini_save_task = None;
                if self.ini_editor.read(cx).value().as_ref() != text {
                    let decorations = ini_decorations(&text);
                    self.ini_editor
                        .update(cx, |editor, cx| editor.set_value(text, window, cx));
                    self.ini_highlighting.set(decorations, cx);
                }
            }
            Err(error) => self.ini_error = Some(format!("{error:#}")),
        }
    }

    pub fn begin_cache_sizes_refresh(&mut self) -> u64 {
        self.cache_sizes_request_id = self.cache_sizes_request_id.wrapping_add(1);
        self.cache_sizes = CacheSizesState::Loading;
        self.cache_sizes_request_id
    }

    pub fn finish_cache_sizes_refresh(&mut self, request_id: u64, sizes: Option<CacheSizes>) {
        if self.cache_sizes_request_id != request_id {
            return;
        }
        self.cache_sizes = match sizes {
            Some(sizes) => CacheSizesState::Loaded(sizes),
            None => CacheSizesState::Error,
        };
    }
}

fn normalize_path_input(raw: &str) -> String {
    raw.trim()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_string()
}

fn set_input_if_changed(
    input: &Entity<InputState>,
    target: &str,
    window: &mut Window,
    cx: &mut Context<ModStudioApp>,
) {
    if input.read(cx).value().as_ref() != target {
        input.update(cx, |s, cx| s.set_value(target.to_string(), window, cx));
    }
}

impl ModStudioApp {
    pub(crate) fn flush_current_settings_section(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.flush_settings_section(self.settings.section, window, cx);
    }

    fn flush_settings_section(
        &mut self,
        section: SettingsSection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match section {
            SettingsSection::General => {
                self.commit_game_dir(window, cx);
                self.commit_backups_dir(window, cx);
                self.commit_bg_service_exe(window, cx);
            }
            SettingsSection::Workbench => {
                self.commit_aes_key(window, cx);
                self.commit_workbench_mapping(window, cx);
            }
            SettingsSection::Preferences => {}
            SettingsSection::Advanced => self.commit_ini_file(window, cx),
            SettingsSection::Translation => {
                self.commit_youdao_credentials(window, cx);
            }
        }
    }

    fn commit_game_dir(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let value = normalize_path_input(self.settings.game_dir_input.read(cx).value().as_ref());
        if value.is_empty() {
            AppLogger::global().warning("游戏安装目录不能为空，已恢复为原配置");
            set_input_if_changed(
                &self.settings.game_dir_input,
                &self.config.game_directory,
                window,
                cx,
            );
            cx.notify();
            return;
        }
        if value == self.config.game_directory {
            set_input_if_changed(&self.settings.game_dir_input, &value, window, cx);
            return;
        }
        self.apply_config_patch(
            AppConfigPatch {
                game_directory: Some(value),
                ..Default::default()
            },
            window,
            cx,
        );
        cx.notify();
    }

    fn commit_backups_dir(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let value = normalize_path_input(self.settings.backups_dir_input.read(cx).value().as_ref());
        if value.is_empty() {
            AppLogger::global().warning("模组备份目录不能为空，已恢复为原配置");
            set_input_if_changed(
                &self.settings.backups_dir_input,
                &self.config.backups_directory,
                window,
                cx,
            );
            cx.notify();
            return;
        }
        if value == self.config.backups_directory {
            set_input_if_changed(&self.settings.backups_dir_input, &value, window, cx);
            return;
        }
        self.apply_config_patch(
            AppConfigPatch {
                backups_directory: Some(value),
                ..Default::default()
            },
            window,
            cx,
        );
        cx.notify();
    }

    fn commit_bg_service_exe(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let value =
            normalize_path_input(self.settings.bg_service_exe_input.read(cx).value().as_ref());
        if value == self.config.bg_service_exe {
            set_input_if_changed(&self.settings.bg_service_exe_input, &value, window, cx);
            return;
        }
        if !value.is_empty() && !Path::new(&value).is_file() {
            AppLogger::global().warning(format!("指定的背景服务程序不存在，未保存：{value}"));
            return;
        }
        self.apply_config_patch(
            AppConfigPatch {
                bg_service_exe: Some(value),
                ..Default::default()
            },
            window,
            cx,
        );
        cx.notify();
    }

    fn commit_aes_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let aes = self
            .settings
            .aes_key_input
            .read(cx)
            .value()
            .trim()
            .to_string();
        if aes == self.config.workbench_aes_key {
            set_input_if_changed(&self.settings.aes_key_input, &aes, window, cx);
            return;
        }
        self.apply_config_patch(
            AppConfigPatch {
                workbench_aes_key: Some(aes),
                ..Default::default()
            },
            window,
            cx,
        );
        cx.notify();
    }

    fn commit_workbench_mapping(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let value = normalize_path_input(self.settings.mapping_input.read(cx).value().as_ref());
        if value == self.config.workbench_mapping {
            set_input_if_changed(&self.settings.mapping_input, &value, window, cx);
            return;
        }
        self.apply_config_patch(
            AppConfigPatch {
                workbench_mapping: Some(value),
                ..Default::default()
            },
            window,
            cx,
        );
        cx.notify();
    }

    fn available_exempt_groups(&self) -> Option<Vec<&str>> {
        if self.mod_lib.backups_unavailable {
            return None;
        }
        let categories = normalize_categories(&self.config.categories);
        let mut seen = HashSet::new();
        Some(
            self.mod_lib
                .mods
                .iter()
                .map(|item| secondary_name_for_mod(item, &categories))
                .filter(|group| !group.is_empty() && seen.insert(*group))
                .collect(),
        )
    }

    fn save_exempt_groups(
        &mut self,
        groups: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if groups != self.config.exclusive_install_exempt_groups {
            self.apply_config_patch(
                AppConfigPatch {
                    exclusive_install_exempt_groups: Some(groups.clone()),
                    ..Default::default()
                },
                window,
                cx,
            );
            if self.config.exclusive_install_exempt_groups == groups {
                cx.notify();
            }
        }
    }

    fn commit_youdao_credentials(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let app_id = self
            .settings
            .youdao_id_input
            .read(cx)
            .value()
            .trim()
            .to_string();
        let app_secret = self
            .settings
            .youdao_secret_input
            .read(cx)
            .value()
            .trim()
            .to_string();

        if app_id.is_empty() {
            return;
        }
        if app_secret.is_empty()
            && (!self.settings.youdao_status.configured
                || app_id == self.settings.youdao_status.app_id)
        {
            return;
        }

        match save_credentials(&app_id, &app_secret) {
            Ok(status) => {
                self.settings.youdao_status = status;
                set_input_if_changed(&self.settings.youdao_id_input, &app_id, window, cx);
                set_input_if_changed(&self.settings.youdao_secret_input, "", window, cx);
                cx.notify();
            }
            Err(error) => {
                AppLogger::global().error(format!("保存有道凭据失败：{error:#}"));
            }
        }
    }

    fn commit_ini_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.ini_save_task = None;
        if self.settings.ini_conflict
            || self.settings.ini_editor.read(cx).is_composing()
            || !self.settings.ini_dirty(cx)
        {
            return;
        }
        let Some(original) = self.settings.ini_original.as_deref() else {
            return;
        };
        let content = self.settings.ini_editor.read(cx).value().to_string();
        match save_config_file(original, &content) {
            Ok(next) => {
                self.settings.ini_original = Some(content);
                self.apply_saved_config(next, window, cx);
                AppLogger::global().info("已保存 INI 配置文件");
            }
            Err(error) => {
                let message = format!("保存 INI 失败：{error:#}");
                self.settings.ini_conflict = error.is::<ConfigFileConflict>();
                self.settings.ini_error = Some(message.clone());
                AppLogger::global().error(message);
            }
        }
        cx.notify();
    }
}

pub fn render_settings_view(
    app: &mut ModStudioApp,
    window: &mut Window,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<> {
    let active_section = app.settings.section;
    let now = app.frame_now;
    let reduced = app.reduced_motion;
    let sidebar_enter = app.page_enter_progress();
    let heading_p = app
        .settings
        .heading_enter
        .sample(now, Duration::ZERO, reduced)
        .0;
    let heading_alpha = clamp_opacity(heading_p);
    let heading_offset_y = if reduced {
        0.0
    } else {
        content_in_offset_y(heading_p)
    };

    let defs = [
        (
            "set-nav-general",
            "通用",
            "icons/sliders-horizontal.svg",
            SettingsSection::General,
        ),
        (
            "set-nav-workbench",
            "工作台",
            "icons/wrench.svg",
            SettingsSection::Workbench,
        ),
        (
            "set-nav-preferences",
            "操作偏好",
            "icons/settings.svg",
            SettingsSection::Preferences,
        ),
        (
            "set-nav-translation",
            "有道翻译",
            "icons/globe.svg",
            SettingsSection::Translation,
        ),
        (
            "set-nav-advanced",
            "高级",
            "icons/wrench.svg",
            SettingsSection::Advanced,
        ),
    ];

    let sidebar_items: Vec<SidebarEntry> = defs
        .into_iter()
        .map(|(id, label, icon_path, target)| {
            let on_select = cx.listener(move |this, _: &(), window, cx| {
                let prev = this.settings.section;
                let switched = prev != target;
                if switched {
                    this.flush_settings_section(prev, window, cx);
                }
                this.settings.section = target;
                if switched {
                    this.settings
                        .trigger_entry_motion(Instant::now(), this.reduced_motion);
                }
                if target == SettingsSection::General {
                    this.refresh_cache_sizes(cx);
                } else if target == SettingsSection::Advanced {
                    this.settings.refresh_ini_text(window, cx);
                }
                cx.notify();
            });
            SidebarEntry {
                id: id.into(),
                label: label.into(),
                icon: SidebarIcon::Svg(icon_path),
                count: None,
                active: active_section == target,
                palette: None,
                wave: None,
                on_click: Box::new(move |_, _, window, cx| on_select(&(), window, cx)),
            }
        })
        .collect();

    let sidebar = render_sidebar(
        "settings-sidebar-scroll",
        sidebar_items,
        Vec::new(),
        None,
        0.0,
        sidebar_enter,
        reduced,
        now,
        &app.interactions,
        &mut app.settings.sidebar_motion,
        cx,
    );

    let body = match active_section {
        SettingsSection::General => render_general_section(app, cx).into_any_element(),
        SettingsSection::Workbench => render_workbench_section(app, cx).into_any_element(),
        SettingsSection::Preferences => {
            render_preferences_section(app, window, cx).into_any_element()
        }
        SettingsSection::Translation => render_translation_section(app, cx).into_any_element(),
        SettingsSection::Advanced => render_advanced_section(app, window, cx).into_any_element(),
    };

    div().flex().size_full().min_h_0().child(sidebar).child(
        div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .bg(theme::surface_paper())
            .child(
                div()
                    .relative()
                    .top(px(heading_offset_y))
                    .opacity(heading_alpha)
                    .flex_shrink_0()
                    .px(px(28.0))
                    .pt(px(25.0))
                    .pb(px(20.0))
                    .border_b_1()
                    .border_color(theme::rule())
                    .child(
                        div()
                            .text_size(px(28.0))
                            .font_black()
                            .text_color(theme::ink())
                            .child(active_section.title()),
                    ),
            )
            .child(
                div()
                    .id("settings-content-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(28.0))
                    .py(px(32.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(
                        div()
                            .w_full()
                            .max_w(px(950.0))
                            .flex()
                            .flex_col()
                            .gap(px(27.0))
                            .child(body),
                    ),
            ),
    )
}

fn render_general_section(
    app: &ModStudioApp,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<> {
    let total_cache = app.settings.cache_sizes.format_total();
    let bg_configured = !app.config.bg_service_exe.trim().is_empty();
    let bg_help = if !bg_configured {
        "当前状态：未配置路径（纯底色降级中）。配置 .exe 路径后，启动管理器时自动启动背景服务；留空则使用暖白纸面底色。"
    } else if app.bg_connected {
        "当前状态：已连接 SmartBackground 服务。启动管理器时自动启动此程序；留空则使用暖白纸面底色。"
    } else {
        "当前状态：等待 SmartBackground 上线（纯底色降级中）。启动管理器时自动启动此程序；留空则使用暖白纸面底色。"
    };

    let browse_game = secondary_icon_button(
        app,
        "set-browse-game",
        "icons/folder-open.svg",
        "浏览",
        cx.listener(|this, _, window, cx| {
            let dialog = rfd::AsyncFileDialog::new()
                .set_parent(window)
                .set_title("选择游戏安装目录");
            this.run_file_dialog(
                window,
                cx,
                dialog.pick_folder(),
                |this, handle, window, cx| {
                    let path = handle.path().to_string_lossy().replace('\\', "/");
                    this.apply_config_patch(
                        AppConfigPatch {
                            game_directory: Some(path),
                            ..Default::default()
                        },
                        window,
                        cx,
                    );
                    cx.notify();
                },
            );
        }),
        cx,
    );

    let browse_backups = secondary_icon_button(
        app,
        "set-browse-backups",
        "icons/folder-open.svg",
        "浏览",
        cx.listener(|this, _, window, cx| {
            let dialog = rfd::AsyncFileDialog::new()
                .set_parent(window)
                .set_title("选择模组备份目录");
            this.run_file_dialog(
                window,
                cx,
                dialog.pick_folder(),
                |this, handle, window, cx| {
                    let path = handle.path().to_string_lossy().replace('\\', "/");
                    this.apply_config_patch(
                        AppConfigPatch {
                            backups_directory: Some(path),
                            ..Default::default()
                        },
                        window,
                        cx,
                    );
                    cx.notify();
                },
            );
        }),
        cx,
    );

    let browse_bg_exe = secondary_icon_button(
        app,
        "set-browse-bg-exe",
        "icons/folder-open.svg",
        "浏览",
        cx.listener(|this, _, window, cx| {
            let dialog = rfd::AsyncFileDialog::new()
                .set_parent(window)
                .set_title("选择 SmartBackground 背景服务程序（.exe）")
                .add_filter("可执行文件", &["exe"]);
            this.run_file_dialog(
                window,
                cx,
                dialog.pick_file(),
                |this, handle, window, cx| {
                    let path = handle.path().to_string_lossy().replace('\\', "/");
                    this.apply_config_patch(
                        AppConfigPatch {
                            bg_service_exe: Some(path),
                            ..Default::default()
                        },
                        window,
                        cx,
                    );
                    cx.notify();
                },
            );
        }),
        cx,
    );

    let clear_cache_btn = secondary_icon_button(
        app,
        "set-clear-cache",
        "icons/trash.svg",
        "清除缓存",
        cx.listener(|this, _, _, cx| {
            this.open_clear_cache_modal(cx);
        }),
        cx,
    );

    div()
        .flex()
        .flex_col()
        .gap(px(27.0))
        .child(stagger_settings_item(
            app,
            0,
            settings_field_row(
                "游戏安装目录",
                "选择包含 Client 目录的游戏根目录。",
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .w_full()
                    .child(settings_input_wrap(
                        app,
                        "input-set-game",
                        &app.settings.game_dir_input,
                    ))
                    .child(browse_game),
            ),
        ))
        .child(stagger_settings_item(
            app,
            1,
            settings_field_row(
                "模组备份目录",
                "导入的模组保存在此，安装时复制到游戏目录。",
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .w_full()
                    .child(settings_input_wrap(
                        app,
                        "input-set-backups",
                        &app.settings.backups_dir_input,
                    ))
                    .child(browse_backups),
            ),
        ))
        .child(stagger_settings_item(
            app,
            2,
            settings_field_row(
                "SmartBackground 背景服务程序",
                bg_help,
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .w_full()
                    .child(settings_input_wrap(
                        app,
                        "input-set-bg-exe",
                        &app.settings.bg_service_exe_input,
                    ))
                    .child(browse_bg_exe),
            ),
        ))
        .child(stagger_settings_item(
            app,
            3,
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(30.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_size(px(15.0))
                                .font_bold()
                                .text_color(theme::ink())
                                .child("应用缓存"),
                        )
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(theme::help_ink())
                                .child(format!("当前缓存大小：{total_cache}")),
                        ),
                )
                .child(clear_cache_btn),
        ))
}

fn render_workbench_section(
    app: &ModStudioApp,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<> {
    let browse_mapping = secondary_icon_button(
        app,
        "set-browse-mapping",
        "icons/folder-open.svg",
        "浏览",
        cx.listener(|this, _, window, cx| {
            let dialog = rfd::AsyncFileDialog::new()
                .set_parent(window)
                .set_title("选择属性映射文件（.usmap）")
                .add_filter("Unreal 映射文件", &["usmap"]);
            this.run_file_dialog(
                window,
                cx,
                dialog.pick_file(),
                |this, handle, window, cx| {
                    let path = handle.path().to_string_lossy().replace('\\', "/");
                    this.apply_config_patch(
                        AppConfigPatch {
                            workbench_mapping: Some(path),
                            ..Default::default()
                        },
                        window,
                        cx,
                    );
                    cx.notify();
                },
            );
        }),
        cx,
    );

    div()
        .flex()
        .flex_col()
        .gap(px(27.0))
        .child(stagger_settings_item(
            app,
            0,
            settings_field_row(
                "AES 密钥",
                "用于读取游戏的加密容器。",
                settings_input_wrap(app, "input-set-aes", &app.settings.aes_key_input),
            ),
        ))
        .child(stagger_settings_item(
            app,
            1,
            settings_field_row(
                "属性映射文件",
                "用于解析游戏资源的属性，请选择与游戏版本匹配的 .usmap 文件。",
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .w_full()
                    .child(settings_input_wrap(
                        app,
                        "input-set-mapping",
                        &app.settings.mapping_input,
                    ))
                    .child(browse_mapping),
            ),
        ))
}

fn render_preferences_section(
    app: &ModStudioApp,
    window: &Window,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<> {
    let auto_pack = app.config.auto_use_last_packaging_path;
    let restore_cat = app.config.restore_last_category;
    let auto_install_gb = app.config.gamebanana_install_after_download;
    let available_groups = app.available_exempt_groups();
    let saved_groups = &app.config.exclusive_install_exempt_groups;
    let selected_groups: HashSet<&str> = saved_groups
        .iter()
        .map(String::as_str)
        .filter(|group| {
            available_groups
                .as_ref()
                .is_none_or(|groups| groups.contains(group))
        })
        .collect();
    if available_groups.as_ref().is_some_and(|groups| {
        saved_groups
            .iter()
            .any(|group| !groups.contains(&group.as_str()))
    }) {
        cx.defer_in(window, |this, window, cx| {
            if this.active_page == crate::AppPage::Settings
                && this.settings.section == SettingsSection::Preferences
                && let Some(available) = this.available_exempt_groups()
            {
                let groups = this
                    .config
                    .exclusive_install_exempt_groups
                    .iter()
                    .filter(|group| available.contains(&group.as_str()))
                    .cloned()
                    .collect();
                this.save_exempt_groups(groups, window, cx);
            }
        });
    }
    let groups_available = available_groups.is_some();
    let anchor = app.settings.group_anchor.clone();
    let trigger_id = "set-exempt-groups-trigger";
    let sample = if groups_available {
        app.interaction_sample(trigger_id)
    } else {
        Default::default()
    };
    let label = format!("已选 {} 个分组", selected_groups.len());
    let group_picker = div()
        .id(trigger_id)
        .debug_selector(|| trigger_id.into())
        .role(Role::Button)
        .aria_label(format!("独占安装豁免分组，{label}"))
        .aria_expanded(app.settings.group_picker.is_open())
        .relative()
        .flex_shrink_0()
        .h(px(36.0))
        .px(px(17.0))
        .opacity(if groups_available { 1.0 } else { 0.45 })
        .when(groups_available, |el| {
            el.tab_index(0)
                .cursor_pointer()
                .on_hover(ModStudioApp::bind_hover(cx, trigger_id))
                .on_mouse_down(
                    MouseButton::Left,
                    ModStudioApp::bind_press_down(cx, trigger_id),
                )
                .on_mouse_up(
                    MouseButton::Left,
                    ModStudioApp::bind_press_up(cx, trigger_id),
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.settings.group_picker.open(
                        InteractionMotionBank::default(),
                        Instant::now(),
                        this.reduced_motion,
                    );
                    cx.notify();
                }))
        })
        .flex()
        .items_center()
        .gap(px(8.0))
        .text_size(px(16.0))
        .line_height(px(24.0))
        .text_color(theme::ink())
        .child(
            div()
                .absolute()
                .inset(px(sample.press_inset(app.reduced_motion)))
                .rounded(px(6.0))
                .border_1()
                .border_color(theme::border_control())
                .bg(theme::lerp_hsla(
                    rgb(0xfffcf5).into(),
                    rgb(0xe6ded1).into(),
                    sample.hover_fast,
                )),
        )
        .child(label)
        .child(svg_icon("icons/chevron-down.svg", 16.0, theme::ink()));

    let pack_t = app.settings.toggle_thumb_t(
        "set-toggle-pack",
        auto_pack,
        app.frame_now,
        app.reduced_motion,
    );
    let restore_t = app.settings.toggle_thumb_t(
        "set-toggle-restore",
        restore_cat,
        app.frame_now,
        app.reduced_motion,
    );
    let gb_t = app.settings.toggle_thumb_t(
        "set-toggle-gb-install",
        auto_install_gb,
        app.frame_now,
        app.reduced_motion,
    );

    div()
        .flex()
        .flex_col()
        .gap(px(27.0))
        .child(stagger_settings_item(
            app,
            0,
            settings_toggle_row(
                "set-toggle-pack",
                "重新打包时使用上次的源文件夹",
                "关闭后，每次重新打包都会选择源文件夹。",
                auto_pack,
                pack_t,
                cx.listener(move |this, _, window, cx| {
                    let next = !auto_pack;
                    this.settings.animate_toggle(
                        "set-toggle-pack",
                        next,
                        Instant::now(),
                        this.reduced_motion,
                    );
                    this.apply_config_patch(
                        AppConfigPatch {
                            auto_use_last_packaging_path: Some(next),
                            ..Default::default()
                        },
                        window,
                        cx,
                    );
                    cx.notify();
                }),
            ),
        ))
        .child(stagger_settings_item(
            app,
            1,
            settings_toggle_row(
                "set-toggle-restore",
                "启动时恢复上次打开的分类",
                "关闭后，启动时显示全部模组。",
                restore_cat,
                restore_t,
                cx.listener(move |this, _, window, cx| {
                    let next = !restore_cat;
                    this.settings.animate_toggle(
                        "set-toggle-restore",
                        next,
                        Instant::now(),
                        this.reduced_motion,
                    );
                    this.apply_config_patch(
                        AppConfigPatch {
                            restore_last_category: Some(next),
                            ..Default::default()
                        },
                        window,
                        cx,
                    );
                    cx.notify();
                }),
            ),
        ))
        .child(stagger_settings_item(
            app,
            2,
            settings_toggle_row(
                "set-toggle-gb-install",
                "社区模组下载完成后自动安装",
                "开启后，从 GameBanana 或 AyakaMods 下载的模组导入完毕将直接安装。",
                auto_install_gb,
                gb_t,
                cx.listener(move |this, _, window, cx| {
                    let next = !auto_install_gb;
                    this.settings.animate_toggle(
                        "set-toggle-gb-install",
                        next,
                        Instant::now(),
                        this.reduced_motion,
                    );
                    this.apply_config_patch(
                        AppConfigPatch {
                            gamebanana_install_after_download: Some(next),
                            ..Default::default()
                        },
                        window,
                        cx,
                    );
                    cx.notify();
                }),
            ),
        ))
        .child(stagger_settings_item(
            app,
            3,
            settings_field_row(
                "独占安装豁免分组",
                if groups_available {
                    "选中的分组允许同时安装多个模组。"
                } else {
                    "无法读取模组分组。"
                },
                div()
                    .flex()
                    .justify_end()
                    .child(group_picker)
                    .on_children_prepainted(move |bounds, _, _| anchor.set(bounds[0])),
            ),
        ))
}

pub fn render_group_picker(
    app: &ModStudioApp,
    window: &Window,
    cx: &mut Context<ModStudioApp>,
) -> Option<impl IntoElement + use<>> {
    let frame = app
        .settings
        .group_picker
        .sample(app.frame_now, app.reduced_motion)?;
    let anchor = app.settings.group_anchor.get();
    let gap = px(4.0);
    let margin = px(8.0);
    let space = anchor
        .top()
        .max(window.viewport_size().height - anchor.bottom());
    let groups = app.available_exempt_groups().unwrap_or_default();
    let menu_item = |id: String, checked: Option<bool>, cx: &mut Context<ModStudioApp>| {
        let t = frame
            .value
            .sample(&id, app.frame_now, app.reduced_motion)
            .hover_fast;
        let fg = theme::lerp_hsla(theme::ink(), rgb(0x9c2e26).into(), t);
        div()
            .id(SharedString::from(id.clone()))
            .debug_selector(|| id.clone())
            .role(Role::MenuItem)
            .relative()
            .flex_shrink_0()
            .mx(px(4.0))
            .px(px(8.0))
            .py(px(6.0))
            .rounded(px(6.0))
            .text_size(px(14.0))
            .line_height(px(20.0))
            .text_color(fg)
            .bg(rgb(0xf5e5e0).opacity(t))
            .when(!frame.exiting, |el| {
                el.tab_index(0)
                    .on_hover(cx.listener(move |this, &hovered: &bool, _, cx| {
                        if let Some(items) = this.settings.group_picker.active_mut() {
                            items.set_hover(
                                id.clone(),
                                hovered,
                                Instant::now(),
                                this.reduced_motion,
                            );
                            cx.notify();
                        }
                    }))
            })
            .when_some(checked, |el, checked| {
                el.role(Role::MenuItemCheckBox)
                    .aria_toggled(checked.into())
                    .pl(px(32.0))
                    .when(checked, |el| {
                        el.child(
                            div()
                                .absolute()
                                .left(px(7.0))
                                .top_0()
                                .bottom_0()
                                .flex()
                                .items_center()
                                .child(svg_icon("icons/check.svg", 16.0, fg)),
                        )
                    })
            })
    };
    let clear = menu_item("set-exempt-groups-clear".into(), None, cx)
        .child("清除")
        .on_click(cx.listener(|this, _, window, cx| {
            cx.stop_propagation();
            this.settings
                .group_picker
                .close(Instant::now(), this.reduced_motion);
            this.save_exempt_groups(Vec::new(), window, cx);
            cx.notify();
        }));
    let options = div()
        .id("set-exempt-groups-options")
        .debug_selector(|| "set-exempt-groups-options".into())
        .role(Role::Menu)
        // 扣除菜单外壳的双侧描边及上下各 4px 的内边距。
        .max_w(px(320.0 - 2.0))
        .max_h((space - margin - gap - px(10.0)).max(px(0.0)))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .on_click(|_, _, cx| cx.stop_propagation())
        .child(clear)
        .child(div().flex_shrink_0().child(popup_menu_separator()))
        .children(groups.into_iter().map(|group| {
            let group = group.to_owned();
            let checked = app.config.exclusive_install_exempt_groups.contains(&group);
            menu_item(format!("set-exempt-group::{group}"), Some(checked), cx)
                .child(group.clone())
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    let mut groups = this.config.exclusive_install_exempt_groups.clone();
                    if checked {
                        groups.retain(|saved| saved != &group);
                    } else {
                        groups.push(group.clone());
                    }
                    this.save_exempt_groups(groups, window, cx);
                }))
        }));
    Some(
        anchored()
            .anchor(Anchor::TopLeft)
            .attach(anchor, Anchor::BottomLeft)
            .offset(point(px(0.), gap))
            .snap_to_window_with_margin(margin)
            .child(popup_menu_surface(
                128.0,
                frame.progress,
                frame.exiting,
                app.reduced_motion,
                options,
            )),
    )
}

fn render_translation_section(
    app: &ModStudioApp,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<> {
    let clear_btn = secondary_icon_button(
        app,
        "set-youdao-clear",
        "icons/trash.svg",
        "清除凭据",
        cx.listener(|this, _, window, cx| {
            match clear_credentials() {
                Ok(status) => {
                    this.settings.youdao_status = status;
                    set_input_if_changed(&this.settings.youdao_id_input, "", window, cx);
                    set_input_if_changed(&this.settings.youdao_secret_input, "", window, cx);
                }
                Err(error) => {
                    AppLogger::global().error(format!("清除有道凭据失败：{error:#}"));
                }
            }
            cx.notify();
        }),
        cx,
    );

    div()
        .flex()
        .flex_col()
        .gap(px(27.0))
        .children((!app.settings.youdao_status.configured).then(|| {
            stagger_settings_item(
                app,
                0,
                div()
                    .text_size(px(12.0))
                    .text_color(theme::help_ink())
                    .child(
                        "尚未配置凭据。请填写有道智云大模型翻译应用 ID 与应用密钥（使用独立 DPAPI 文件加密保存）。",
                    ),
            )
        }))
        .child(stagger_settings_item(
            app,
            1,
            settings_field_row(
                "应用 ID",
                "有道智云控制台创建的大模型翻译应用 ID。",
                settings_input_wrap(app, "input-set-youdao-id", &app.settings.youdao_id_input),
            ),
        ))
        .child(stagger_settings_item(
            app,
            2,
            settings_field_row(
                "应用密钥",
                "仅当前 Windows 用户可读的 DPAPI 加密密文存储。",
                settings_input_wrap(
                    app,
                    "input-set-youdao-secret",
                    &app.settings.youdao_secret_input,
                ),
            ),
        ))
        .child(stagger_settings_item(
            app,
            3,
            div().flex().justify_end().gap(px(10.0)).child(clear_btn),
        ))
}

fn render_advanced_section(
    app: &ModStudioApp,
    window: &Window,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<> {
    let fps_enabled = app.config.fps_counter_enabled;
    let config_path = app.config.config_path.display().to_string();

    let loaded = app.settings.ini_original.is_some();
    let dirty = app.settings.ini_dirty(cx);
    let conflict = app.settings.ini_conflict;
    let editor_height = (f32::from(window.viewport_size().height) * 0.48).clamp(220.0, 460.0);
    let reload_ini = Button::new("set-ini-reload")
        .secondary()
        .label(if conflict && dirty {
            "放弃修改并重新加载"
        } else {
            "重新加载"
        })
        .on_click(cx.listener(|this, _, window, cx| {
            this.settings.reload_ini_text(window, cx);
            cx.notify();
        }));

    let fps_t = app.settings.toggle_thumb_t(
        "set-toggle-fps",
        fps_enabled,
        app.frame_now,
        app.reduced_motion,
    );

    let ini_panel_progress = app
        .settings
        .items_enter
        .sample(
            app.frame_now,
            stagger_delay(1).unwrap_or(MAX_STAGGER_DELAY),
            app.reduced_motion,
        )
        .0;
    let ini_panel_opacity = clamp_opacity(ini_panel_progress);

    div()
        .flex()
        .flex_col()
        .gap(px(27.0))
        .child(stagger_settings_item(
            app,
            0,
            settings_toggle_row(
                "set-toggle-fps",
                "显示帧率",
                "仅用于性能诊断，开启后在窗口左上角显示实时帧率角标。",
                fps_enabled,
                fps_t,
                cx.listener(move |this, _, window, cx| {
                    this.commit_ini_file(window, cx);
                    let next = !this.config.fps_counter_enabled;
                    this.settings.animate_toggle(
                        "set-toggle-fps",
                        next,
                        Instant::now(),
                        this.reduced_motion,
                    );
                    this.apply_config_patch(
                        AppConfigPatch {
                            fps_counter_enabled: Some(next),
                            ..Default::default()
                        },
                        window,
                        cx,
                    );
                    cx.notify();
                }),
            ),
        ))
        .child(
            div()
                .id("set-ini-panel")
                // 编辑器底板、行号栏和当前行分别绘制，父层淡入会让背景重复叠加。
                .relative()
                .top(px(content_in_offset_y(ini_panel_progress)))
                .w_full()
                .flex()
                .flex_col()
                .gap(px(12.0))
                .pb(px(24.0))
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    let key = &event.keystroke;
                    if key.key.eq_ignore_ascii_case("s")
                        && (key.modifiers.control || key.modifiers.platform)
                    {
                        cx.stop_propagation();
                        this.commit_ini_file(window, cx);
                    }
                }))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .opacity(ini_panel_opacity)
                        .child(
                            div()
                                .text_size(px(15.0))
                                .font_bold()
                                .text_color(theme::ink())
                                .child("配置文件"),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(theme::help_ink())
                                .child(config_path),
                        ),
                )
                .children(loaded.then(|| {
                    div()
                        .rounded(px(8.0))
                        .overflow_hidden()
                        .bg(theme::cream())
                        .border_1()
                        .border_color(theme::rule())
                        // GPUI clips child elements to a rectangle. Keep the gutter inside the curved border.
                        .p(px(4.0))
                        .child(
                            Editor::new(&app.settings.ini_editor)
                                .h(px(editor_height))
                                .w_full()
                                .appearance(false)
                                .text_size(px(13.0))
                                .line_height(relative(1.65))
                                .gutter_style(
                                    GutterStyle::default()
                                        .with_line_number_color(rgb(0x625b51).into()),
                                )
                                .aria_label("NteModManager.ini 配置文件"),
                        )
                }))
                .children(app.settings.ini_error.iter().map(|error| {
                    div()
                        .text_size(px(12.0))
                        .text_color(theme::vermilion())
                        .opacity(ini_panel_opacity)
                        .child(error.clone())
                }))
                .children((conflict || !loaded).then(|| {
                    div()
                        .flex()
                        .justify_end()
                        .opacity(ini_panel_opacity)
                        .child(reload_ini)
                })),
        )
}

fn normalize_ini_text(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

fn ini_decorations(text: &str) -> Vec<TextDecoration> {
    let mut offset = 0;
    let mut decorations = Vec::new();
    for raw in text.split_inclusive('\n') {
        let line = raw.trim();
        let start = offset + raw.len() - raw.trim_start().len();
        offset += raw.len();
        if line.is_empty() {
            continue;
        }
        let end = start + line.len();
        let style = if line.starts_with([';', '#']) {
            HighlightStyle {
                color: Some(rgb(0x625b51).into()),
                font_style: Some(FontStyle::Italic),
                ..Default::default()
            }
        } else if line.starts_with('[')
            && line.ends_with(']')
            && !line[1..line.len() - 1].trim().is_empty()
        {
            HighlightStyle {
                color: Some(rgb(0x9c362c).into()),
                font_weight: Some(FontWeight::BOLD),
                ..Default::default()
            }
        } else if let Some((key, _)) = line.split_once('=')
            && !key.trim_end().is_empty()
        {
            let separator = start + key.len();
            decorations.push(TextDecoration::new(
                start..separator,
                HighlightStyle {
                    color: Some(rgb(0x244e76).into()),
                    ..Default::default()
                },
            ));
            if separator + 1 < end {
                decorations.push(TextDecoration::new(
                    separator + 1..end,
                    HighlightStyle {
                        color: Some(rgb(0x316149).into()),
                        ..Default::default()
                    },
                ));
            }
            continue;
        } else {
            HighlightStyle {
                color: Some(theme::vermilion()),
                underline: Some(UnderlineStyle {
                    thickness: px(1.0),
                    wavy: true,
                    color: Some(theme::vermilion()),
                }),
                ..Default::default()
            }
        };
        decorations.push(TextDecoration::new(start..end, style));
    }
    decorations
}

/// 原版 `.settings-field` 两列对齐表单行。
fn settings_field_row(
    label: &'static str,
    help: &'static str,
    control: impl IntoElement,
) -> impl IntoElement {
    div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(20.0))
        .child(
            div()
                .w(px(320.0))
                .flex_shrink_0()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .text_size(px(15.0))
                        .font_bold()
                        .text_color(theme::ink())
                        .child(label),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(theme::help_ink())
                        .child(help),
                ),
        )
        .child(div().flex_1().min_w(px(240.0)).child(control))
}

/// 原版 `.settings-content > *` 300ms 错峰入场包装器（延迟 `0 / 24 / 48 / 72ms`）。
fn stagger_settings_item(
    app: &ModStudioApp,
    index: usize,
    child: impl IntoElement,
) -> impl IntoElement {
    let reduced = app.reduced_motion;
    let delay = stagger_delay(index).unwrap_or(MAX_STAGGER_DELAY);
    let p = app
        .settings
        .items_enter
        .sample(app.frame_now, delay, reduced)
        .0;
    let offset_y = if reduced { 0.0 } else { content_in_offset_y(p) };
    div()
        .relative()
        .top(px(offset_y))
        .opacity(clamp_opacity(p))
        .w_full()
        .child(child)
}

/// 原版 `.settings-toggle` 开关行（右侧为 36×20 圆胶囊开关，带 240ms `--motion-settle` 滑块与轨道色同步过渡）。
fn settings_toggle_row<F>(
    id: &'static str,
    title: &'static str,
    help: &str,
    _checked: bool,
    thumb_t: f32,
    on_click: F,
) -> impl IntoElement + use<F>
where
    F: Fn(&gpui_kit::ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
{
    let help = help.to_string();
    let thumb_left = 2.0 + thumb_t * 16.0;
    let track_bg = theme::lerp_hsla(
        theme::rgb_with_alpha(0x20201e, 0.16),
        theme::vermilion(),
        thumb_t,
    );
    div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(30.0))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .text_size(px(15.0))
                        .font_bold()
                        .text_color(theme::ink())
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(theme::help_ink())
                        .child(help),
                ),
        )
        .child(
            div()
                .id(id)
                .w(px(36.0))
                .h(px(20.0))
                .rounded_full()
                .cursor_pointer()
                .flex_shrink_0()
                .relative()
                .bg(track_bg)
                .on_click(on_click)
                .child(
                    div()
                        .absolute()
                        .top(px(2.0))
                        .left(px(thumb_left))
                        .w(px(16.0))
                        .h(px(16.0))
                        .rounded_full()
                        .bg(gpui_kit::rgb(0xffffff))
                        .border_1()
                        .border_color(theme::rgb_with_alpha(0x000000, 0.12)),
                ),
        )
}

fn settings_input_wrap(
    app: &ModStudioApp,
    focus_key: &'static str,
    state: &Entity<InputState>,
) -> impl IntoElement + use<> {
    let border = theme::lerp_hsla(
        theme::border_control(),
        theme::vermilion(),
        app.interaction_sample(focus_key).hover_fast,
    );
    div()
        .flex_1()
        .min_w_0()
        .h(px(36.0))
        .px(px(10.0))
        .rounded(px(6.0))
        .bg(theme::cream())
        .border_1()
        .border_color(border)
        .flex()
        .items_center()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(Input::new(state).appearance(false)),
        )
}

fn secondary_icon_button<F>(
    app: &ModStudioApp,
    id: &'static str,
    icon_path: &'static str,
    label: &'static str,
    on_click: F,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<F>
where
    F: Fn(&gpui_kit::ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
{
    let sample = app.interaction_sample(id);
    let bg = theme::lerp_hsla(theme::cream(), theme::sand_pill(), sample.hover_fast);
    let inset = sample.press_inset(app.reduced_motion);
    div()
        .id(id)
        .relative()
        .h(px(36.0))
        .px(px(14.0))
        .flex_shrink_0()
        .cursor_pointer()
        .on_hover(ModStudioApp::bind_hover(cx, id))
        .on_mouse_down(MouseButton::Left, ModStudioApp::bind_press_down(cx, id))
        .on_mouse_up(MouseButton::Left, ModStudioApp::bind_press_up(cx, id))
        .on_click(on_click)
        .flex()
        .items_center()
        .child(
            div()
                .absolute()
                .inset(px(inset))
                .rounded(px(6.0))
                .bg(bg)
                .border_1()
                .border_color(theme::border_control()),
        )
        .child(
            div()
                .relative()
                .flex()
                .items_center()
                .gap(px(7.0))
                .text_size(px(14.0))
                .font_semibold()
                .text_color(theme::ink())
                .child(svg_icon(icon_path, 15.0, theme::ink()))
                .child(label),
        )
}
