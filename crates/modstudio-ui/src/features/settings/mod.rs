//! 设置页持有输入草稿、侧栏与分组菜单，跨页操作交给主壳。

#[cfg(test)]
mod tests;
mod view;
pub(crate) use view::render_group_picker;

use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::component::input::{EditorState, TextDecorationCollection};
use gpui::{
    AppContext as _, Bounds, Context, Entity, EventEmitter, Pixels, Subscription, Task, Window,
};
use modstudio_community::YoudaoCredentialsStatus;
use modstudio_community::youdao::{get_credentials_status, save_credentials};
use modstudio_core::cache::{CacheKind, CacheSizes, format_bytes, measure_cache_sizes};
use modstudio_core::config::{
    AppConfigData, AppConfigPatch, ConfigFileConflict, read_config_file, save_config_file,
};
use modstudio_core::logger::AppLogger;
use modstudio_ui_kit::form::{InputEvent, InputState};

use crate::app::Session;
use crate::app::sidebar::SidebarMotionState;
use crate::motion::{
    InteractionMotionBank, MAX_STAGGER_DELAY, MOTION_POPOVER_IN, MOTION_POPOVER_OUT, MOTION_SLOW,
    MOTION_STAGGER_ITEM, MotionCurve, OneShotTransition, PresenceTransition,
};
use modstudio_ui_kit::theme::ThemeManager;
use view::ini_decorations;

#[derive(Clone, Copy)]
pub(crate) enum PathField {
    Game,
    Backups,
    Background,
    Mapping,
}

impl PathField {
    pub(crate) fn patch(self, path: String) -> AppConfigPatch {
        let mut patch = AppConfigPatch::default();
        match self {
            Self::Game => patch.game_directory = Some(path),
            Self::Backups => patch.backups_directory = Some(path),
            Self::Background => patch.bg_service_exe = Some(path),
            Self::Mapping => patch.workbench_mapping = Some(path),
        }
        patch
    }
}

pub(crate) enum SettingsEvent {
    Update(Box<AppConfigPatch>),
    IniSaved(Box<AppConfigData>),
    Browse(PathField),
    ClearCache,
    ResetLayout,
}

impl EventEmitter<SettingsEvent> for SettingsPage {}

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
    fn format_total(self) -> String {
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

pub(crate) struct SettingsPage {
    pub(crate) section: SettingsSection,
    pub(crate) group_picker: PresenceTransition<InteractionMotionBank>,
    group_anchor: Rc<Cell<Bounds<Pixels>>>,
    game_dir_input: Entity<InputState>,
    backups_dir_input: Entity<InputState>,
    bg_service_exe_input: Entity<InputState>,
    aes_key_input: Entity<InputState>,
    mapping_input: Entity<InputState>,
    youdao_id_input: Entity<InputState>,
    youdao_secret_input: Entity<InputState>,
    youdao_status: YoudaoCredentialsStatus,
    ini_editor: Entity<EditorState>,
    ini_highlighting: TextDecorationCollection,
    ini_original: Option<String>,
    ini_error: Option<String>,
    ini_conflict: bool,
    ini_save_task: Option<Task<()>>,
    pub(crate) cache_sizes: CacheSizesState,
    cache_query: Option<Task<()>>,
    visible: bool,
    groups: Option<Vec<String>>,
    frame_now: Instant,
    reduced_motion: bool,
    _subscriptions: Vec<Subscription>,
    sidebar_motion: SidebarMotionState,
    sidebar_enter: OneShotTransition,
    heading_enter: OneShotTransition,
    items_enter: OneShotTransition,
}

impl SettingsPage {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let config = Session::config(cx).clone();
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
            let mut s = InputState::new(window, cx).placeholder("选择程序，留空则不启用");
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
            get_credentials_status().unwrap_or_else(|error| {
                AppLogger::global().warning(format!("读取有道凭据状态失败：{error:#}"));
                YoudaoCredentialsStatus::default()
            })
        };
        let initial_youdao_id = youdao_status.app_id.clone();
        let youdao_id_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder("有道智云大模型翻译应用 ID");
            s.set_value(initial_youdao_id, window, cx);
            s
        });
        let youdao_secret_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("留空可沿用已保存的密钥")
                .masked(true)
        });

        let ini_editor = cx.new(|cx| EditorState::new(window, cx).soft_wrap(false));
        let ini_highlighting = ini_editor.update(cx, |editor, cx| {
            editor.create_decorations_collection(Vec::new(), cx)
        });
        let now = Instant::now();
        let mut on_commit = |input: &Entity<InputState>, section| {
            cx.subscribe_in(
                input,
                window,
                move |page, _, event: &InputEvent, window, cx| {
                    if page.section == section
                        && matches!(event, InputEvent::Blur | InputEvent::PressEnter { .. })
                    {
                        page.commit_section(window, cx);
                    }
                },
            )
        };
        let subscriptions = vec![
            on_commit(&game_dir_input, SettingsSection::General),
            on_commit(&backups_dir_input, SettingsSection::General),
            on_commit(&bg_service_exe_input, SettingsSection::General),
            on_commit(&aes_key_input, SettingsSection::Workbench),
            on_commit(&mapping_input, SettingsSection::Workbench),
            on_commit(&youdao_id_input, SettingsSection::Translation),
            on_commit(&youdao_secret_input, SettingsSection::Translation),
            cx.subscribe(&ini_editor, |this, editor, event, cx| {
                if matches!(event, InputEvent::Change) {
                    let decorations = ini_decorations(
                        editor.read(cx).value().as_ref(),
                        ThemeManager::current(cx).colors,
                    );
                    this.ini_highlighting.set(decorations, cx);
                    if !this.ini_conflict {
                        this.ini_error = None;
                        this.ini_save_task = this.ini_dirty(cx).then(|| {
                            cx.spawn(async move |view, cx| {
                                cx.background_executor().timer(INI_AUTOSAVE_DELAY).await;
                                let _ = view.update(cx, |this, cx| this.commit_ini_file(cx));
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
            ini_original: None,
            ini_error: None,
            ini_conflict: false,
            ini_save_task: None,
            cache_sizes: CacheSizesState::Loading,
            cache_query: None,
            visible: false,
            groups: None,
            frame_now: now,
            reduced_motion: cx.reduce_motion(),
            _subscriptions: subscriptions,
            sidebar_motion: SidebarMotionState::new(),
            sidebar_enter: OneShotTransition::settled(),
            heading_enter: OneShotTransition::settled(),
            items_enter: OneShotTransition::settled(),
        }
    }

    fn trigger_entry_motion(&mut self, now: Instant, reduced_motion: bool) {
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

    fn has_pending_motion(&self, now: Instant, reduced_motion: bool) -> bool {
        self.sidebar_motion.is_active(now, reduced_motion)
            || self.group_picker.is_animating(now, reduced_motion)
    }

    fn advance_motion(&mut self, now: Instant, reduced_motion: bool) -> bool {
        let mut active = false;
        active |= self.sidebar_motion.advance(now, reduced_motion);
        active |= self.sidebar_enter.advance(now, reduced_motion);
        active |= self.heading_enter.advance(now, reduced_motion);
        active |= self.items_enter.advance(now, reduced_motion);
        active |= self.group_picker.advance(now, reduced_motion);
        if let Some(items) = self.group_picker.value_mut() {
            active |= items.advance(now, reduced_motion);
        }
        active
    }

    pub(crate) fn show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.visible = true;
        let now = Instant::now();
        self.trigger_entry_motion(now, cx.reduce_motion());
        self.sidebar_enter = self.heading_enter;
        self.refresh_section(window, cx);
    }

    pub(crate) fn hide(&mut self) {
        self.visible = false;
        self.cache_query = None;
    }

    fn refresh_section(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.section {
            SettingsSection::General => self.refresh_cache_sizes(cx),
            SettingsSection::Advanced => self.refresh_ini_text(window, cx),
            SettingsSection::Preferences => self.prune_groups(cx),
            _ => {}
        }
    }

    pub(crate) fn set_groups(&mut self, groups: Option<Vec<String>>, cx: &mut Context<Self>) {
        self.groups = groups;
        if self.visible && self.section == SettingsSection::Preferences {
            self.prune_groups(cx);
            cx.notify();
        }
    }

    fn prune_groups(&self, cx: &mut Context<Self>) {
        if let Some(available) = &self.groups {
            let mut groups = Session::config(cx).exclusive_install_exempt_groups.clone();
            groups.retain(|name| available.contains(name));
            self.save_exempt_groups(groups, cx);
        }
    }

    pub(crate) fn sync_from_config(
        &mut self,
        next: &AppConfigData,
        failed: Option<&AppConfigPatch>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let previous = Session::config(cx);
        // 只回填已变动或保存失败的字段，保留其余尚未提交的内容。
        for (input, value, changed, reset) in [
            (
                &self.game_dir_input,
                &next.game_directory,
                &previous.game_directory,
                failed.is_some_and(|p| p.game_directory.is_some()),
            ),
            (
                &self.backups_dir_input,
                &next.backups_directory,
                &previous.backups_directory,
                failed.is_some_and(|p| p.backups_directory.is_some()),
            ),
            (
                &self.bg_service_exe_input,
                &next.bg_service_exe,
                &previous.bg_service_exe,
                failed.is_some_and(|p| p.bg_service_exe.is_some()),
            ),
            (
                &self.aes_key_input,
                &next.workbench_aes_key,
                &previous.workbench_aes_key,
                failed.is_some_and(|p| p.workbench_aes_key.is_some()),
            ),
            (
                &self.mapping_input,
                &next.workbench_mapping,
                &previous.workbench_mapping,
                failed.is_some_and(|p| p.workbench_mapping.is_some()),
            ),
        ]
        .map(|(input, value, old, reset)| (input, value, value != old, reset))
        {
            if changed || reset {
                set_input_if_changed(input, value, window, cx);
            }
        }
        if self.visible && self.section == SettingsSection::Advanced {
            self.refresh_ini_text(window, cx);
        }
    }

    fn ini_dirty(&self, cx: &gpui::App) -> bool {
        self.ini_original.as_deref().is_some_and(|original| {
            self.ini_editor.read(cx).value().as_ref() != normalize_ini_text(original)
        })
    }

    fn refresh_ini_text(&mut self, window: &mut Window, cx: &mut Context<SettingsPage>) {
        if !self.ini_dirty(cx) {
            self.reload_ini_text(window, cx);
        }
    }

    fn reload_ini_text(&mut self, window: &mut Window, cx: &mut Context<SettingsPage>) {
        match read_config_file() {
            Ok(raw) => {
                let text = normalize_ini_text(&raw);
                self.ini_original = Some(raw);
                self.ini_error = None;
                self.ini_conflict = false;
                self.ini_save_task = None;
                if self.ini_editor.read(cx).value().as_ref() != text {
                    let decorations = ini_decorations(&text, ThemeManager::current(cx).colors);
                    self.ini_editor
                        .update(cx, |editor, cx| editor.set_value(text, window, cx));
                    self.ini_highlighting.set(decorations, cx);
                }
            }
            Err(error) => {
                let message = format!("读取 INI 失败：{error:#}");
                AppLogger::global().error(&message);
                self.ini_error = Some(message);
            }
        }
    }

    pub(crate) fn refresh_cache_sizes(&mut self, cx: &mut Context<Self>) {
        if !self.visible || self.section != SettingsSection::General {
            return;
        }
        self.cache_sizes = CacheSizesState::Loading;
        let query = cx
            .background_executor()
            .spawn(async { measure_cache_sizes() });
        self.cache_query = Some(cx.spawn(async move |page, cx| {
            let measured = query.await;
            let _ = page.update(cx, |page, cx| {
                page.cache_sizes = match measured {
                    Ok(sizes) => CacheSizesState::Loaded(sizes),
                    Err(_) => CacheSizesState::Error,
                };
                cx.notify();
            });
        }));
        cx.notify();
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
    cx: &mut Context<SettingsPage>,
) {
    if input.read(cx).value().as_ref() != target {
        input.update(cx, |s, cx| s.set_value(target.to_string(), window, cx));
    }
}

impl SettingsPage {
    fn commit_section(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(patch) = self.flush(window, cx) {
            cx.emit(SettingsEvent::Update(Box::new(patch)));
        }
    }

    pub(crate) fn flush(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AppConfigPatch> {
        let mut patch = AppConfigPatch::default();
        match self.section {
            SettingsSection::General => {
                patch.game_directory = self.changed_path(PathField::Game, window, cx);
                patch.backups_directory = self.changed_path(PathField::Backups, window, cx);
                patch.bg_service_exe = self.changed_path(PathField::Background, window, cx);
            }
            SettingsSection::Workbench => {
                let aes = self.aes_key_input.read(cx).value().trim().to_string();
                if aes == Session::config(cx).workbench_aes_key {
                    set_input_if_changed(&self.aes_key_input, &aes, window, cx);
                } else {
                    patch.workbench_aes_key = Some(aes);
                }
                patch.workbench_mapping = self.changed_path(PathField::Mapping, window, cx);
            }
            SettingsSection::Preferences => {}
            SettingsSection::Advanced => self.commit_ini_file(cx),
            SettingsSection::Translation => self.commit_youdao_credentials(window, cx),
        }
        (patch.game_directory.is_some()
            || patch.backups_directory.is_some()
            || patch.bg_service_exe.is_some()
            || patch.workbench_aes_key.is_some()
            || patch.workbench_mapping.is_some())
        .then_some(patch)
    }

    fn changed_path(
        &self,
        field: PathField,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        let config = Session::config(cx);
        let (input, current) = match field {
            PathField::Game => (&self.game_dir_input, &config.game_directory),
            PathField::Backups => (&self.backups_dir_input, &config.backups_directory),
            PathField::Background => (&self.bg_service_exe_input, &config.bg_service_exe),
            PathField::Mapping => (&self.mapping_input, &config.workbench_mapping),
        };
        let value = normalize_path_input(input.read(cx).value().as_ref());
        if value == *current {
            set_input_if_changed(input, &value, window, cx);
            return None;
        }
        if value.is_empty() && matches!(field, PathField::Game | PathField::Backups) {
            let label = if matches!(field, PathField::Game) {
                "游戏安装目录"
            } else {
                "模组备份目录"
            };
            AppLogger::global().warning(format!("{label}不能为空，已恢复为原配置"));
            set_input_if_changed(input, &current.clone(), window, cx);
            return None;
        }
        if matches!(field, PathField::Background)
            && !value.is_empty()
            && !Path::new(&value).is_file()
        {
            AppLogger::global().warning(format!("指定的背景服务程序不存在，未保存：{value}"));
            return None;
        }
        Some(value)
    }

    fn save_exempt_groups(&self, groups: Vec<String>, cx: &mut Context<Self>) {
        if groups != Session::config(cx).exclusive_install_exempt_groups {
            cx.emit(SettingsEvent::Update(Box::new(AppConfigPatch {
                exclusive_install_exempt_groups: Some(groups),
                ..Default::default()
            })));
        }
    }

    fn commit_youdao_credentials(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let app_id = self.youdao_id_input.read(cx).value().trim().to_string();
        let app_secret = self.youdao_secret_input.read(cx).value().trim().to_string();

        if app_id.is_empty() {
            return;
        }
        if app_secret.is_empty()
            && (!self.youdao_status.configured || app_id == self.youdao_status.app_id)
        {
            return;
        }

        match save_credentials(&app_id, &app_secret) {
            Ok(status) => {
                self.youdao_status = status;
                set_input_if_changed(&self.youdao_id_input, &app_id, window, cx);
                set_input_if_changed(&self.youdao_secret_input, "", window, cx);
                cx.notify();
            }
            Err(error) => {
                AppLogger::global().error(format!("保存有道凭据失败：{error:#}"));
            }
        }
    }

    fn commit_ini_file(&mut self, cx: &mut Context<Self>) {
        self.ini_save_task = None;
        if self.ini_conflict || self.ini_editor.read(cx).is_composing() || !self.ini_dirty(cx) {
            return;
        }
        let Some(original) = self.ini_original.as_deref() else {
            return;
        };
        let content = self.ini_editor.read(cx).value().to_string();
        match save_config_file(original, &content) {
            Ok(next) => {
                self.ini_original = Some(content);
                cx.emit(SettingsEvent::IniSaved(Box::new(next)));
                AppLogger::global().info("已保存 INI 配置文件");
            }
            Err(error) => {
                let message = format!("保存 INI 失败：{error:#}");
                self.ini_conflict = error.is::<ConfigFileConflict>();
                self.ini_error = Some(message.clone());
                AppLogger::global().error(message);
            }
        }
        cx.notify();
    }
}

fn normalize_ini_text(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}
