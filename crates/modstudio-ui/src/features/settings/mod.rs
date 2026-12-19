//! 设置页持有输入草稿、侧栏与分组菜单，跨页操作交给主壳。

#[cfg(test)]
#[path = "../../tests/features/settings.rs"]
mod tests;
mod view;
pub(crate) use view::render_group_picker;

use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    AppContext as _, Bounds, Context, Entity, EventEmitter, Pixels, Subscription, Task, Window,
};
use modstudio_community::YoudaoCredentialsStatus;
use modstudio_community::youdao::{get_credentials_status, save_credentials};
use modstudio_core::cache::{CacheKind, CacheSizes, format_bytes, measure_cache_sizes};
use modstudio_core::config::{
    AppConfigData, AppConfigPatch, ConfigFileConflict, normalize_path_input, save_config_file,
    save_game_config_file,
};
use modstudio_core::logger::AppLogger;
use modstudio_ui_kit::editor::CodeDocument;
use modstudio_ui_kit::form::{InputEvent, InputState};

use crate::app::Session;
use crate::app::sidebar::SidebarMotionState;
use modstudio_ui_kit::dropdown::DropdownMenuState;
use modstudio_ui_kit::motion::{OneShotTransition, PresenceTransition};
use modstudio_ui_kit::theme::ThemeManager;
use view::ini_highlights;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum PathField {
    Game,
    Launcher,
    Mods,
    Paks,
    Backups,
    Mapping,
    Exports,
    Background,
}

impl PathField {
    fn section(self) -> SettingsSection {
        match self {
            Self::Mapping | Self::Exports => SettingsSection::Workbench,
            _ => SettingsSection::General,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Game => "游戏安装目录",
            Self::Launcher => "游戏启动器",
            Self::Mods => "模组安装目录",
            Self::Paks => "游戏资源目录（Paks）",
            Self::Backups => "模组备份目录",
            Self::Mapping => "属性映射文件",
            Self::Exports => "导出目录",
            Self::Background => "SmartBackground 背景服务程序",
        }
    }

    fn value(self, config: &AppConfigData) -> &str {
        match self {
            Self::Game => &config.game_directory,
            Self::Launcher => &config.game_launcher,
            Self::Mods => &config.mods_directory,
            Self::Paks => &config.paks_directory,
            Self::Backups => &config.backups_directory,
            Self::Mapping => &config.workbench_mapping,
            Self::Exports => &config.workbench_exports,
            Self::Background => &config.bg_service_exe,
        }
    }

    fn set(self, patch: &mut AppConfigPatch, path: String) {
        match self {
            Self::Game => patch.game_directory = Some(path),
            Self::Launcher => patch.game_launcher = Some(path),
            Self::Mods => patch.mods_directory = Some(path),
            Self::Paks => patch.paks_directory = Some(path),
            Self::Backups => patch.backups_directory = Some(path),
            Self::Mapping => patch.workbench_mapping = Some(path),
            Self::Exports => patch.workbench_exports = Some(path),
            Self::Background => patch.bg_service_exe = Some(path),
        }
    }

    pub(crate) fn patch(self, path: String) -> AppConfigPatch {
        let mut patch = AppConfigPatch::default();
        self.set(&mut patch, path);
        patch
    }
}

pub(crate) enum SettingsEvent {
    SelectSection(SettingsSection),
    Update(Box<AppConfigPatch>),
    IniSaved(Box<AppConfigData>),
    Browse(PathField),
    ClearCache,
}

impl EventEmitter<SettingsEvent> for SettingsPage {}

const INI_AUTOSAVE_DELAY: Duration = Duration::from_millis(500);

#[derive(Clone, Copy)]
enum IniTarget {
    Global,
    Game,
}

impl IniTarget {
    fn title(self) -> &'static str {
        match self {
            Self::Global => "全局配置",
            Self::Game => "当前游戏配置",
        }
    }

    fn path(self, config: &AppConfigData) -> Option<&Path> {
        match self {
            Self::Global => Some(&config.config_path),
            Self::Game => config.game.config_path(),
        }
    }
}

struct IniEditor {
    target: IniTarget,
    document: CodeDocument,
    original: Option<String>,
    error: Option<String>,
    conflict: bool,
    save_task: Option<Task<()>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsSection {
    General,
    Workbench,
    Community,
    Preferences,
    Translation,
    Advanced,
}

impl SettingsSection {
    fn title(self) -> &'static str {
        match self {
            Self::General => "通用",
            Self::Workbench => "工作台",
            Self::Community => "社区",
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
    pub(crate) group_picker: PresenceTransition<DropdownMenuState>,
    group_anchor: Rc<Cell<Bounds<Pixels>>>,
    path_inputs: [(PathField, Entity<InputState>); 8],
    aes_key_input: Entity<InputState>,
    gamebanana_username_input: Entity<InputState>,
    youdao_id_input: Entity<InputState>,
    youdao_secret_input: Entity<InputState>,
    youdao_status: YoudaoCredentialsStatus,
    ini_editors: [IniEditor; 2],
    pub(crate) cache_sizes: CacheSizesState,
    cache_query: Option<Task<()>>,
    visible: bool,
    groups: Option<Vec<String>>,
    frame_now: Instant,
    _subscriptions: Vec<Subscription>,
    sidebar_motion: SidebarMotionState,
    sidebar_enter: OneShotTransition,
    heading_enter: OneShotTransition,
    items_enter: OneShotTransition,
}

impl SettingsPage {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let config = Session::config(cx).clone();
        let path_inputs = [
            PathField::Game,
            PathField::Launcher,
            PathField::Mods,
            PathField::Paks,
            PathField::Backups,
            PathField::Mapping,
            PathField::Exports,
            PathField::Background,
        ]
        .map(|field| {
            let input = cx.new(|cx| {
                let placeholder = match field {
                    PathField::Mapping => "留空则使用默认映射文件",
                    PathField::Exports => "留空使用系统默认目录",
                    PathField::Background => "选择程序，留空则不启用",
                    _ => "请输入绝对路径",
                };
                let mut state = InputState::new(window, cx).placeholder(placeholder);
                state.set_value(field.value(&config).to_owned(), window, cx);
                state
            });
            (field, input)
        });
        let aes_key_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder("0x 开头的 64 位十六进制密钥");
            s.set_value(config.workbench_aes_key.clone(), window, cx);
            s
        });
        let gamebanana_username_input = cx.new(|cx| {
            let mut input = InputState::new(window, cx).placeholder("留空则不读取点赞记录");
            input.set_value(config.gamebanana_username, window, cx);
            input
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

        let now = cx.background_executor().now();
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
        let mut subscriptions: Vec<_> = path_inputs
            .iter()
            .map(|(field, input)| on_commit(input, field.section()))
            .collect();
        subscriptions.extend([
            on_commit(&aes_key_input, SettingsSection::Workbench),
            on_commit(&gamebanana_username_input, SettingsSection::Community),
            on_commit(&youdao_id_input, SettingsSection::Translation),
            on_commit(&youdao_secret_input, SettingsSection::Translation),
        ]);
        let ini_editors = [IniTarget::Global, IniTarget::Game].map(|target| IniEditor {
            target,
            document: CodeDocument::new(window, cx),
            original: None,
            error: None,
            conflict: false,
            save_task: None,
        });
        for (index, ini) in ini_editors.iter().enumerate() {
            subscriptions.push(cx.subscribe(
                ini.document.input(),
                move |this, editor, event, cx| {
                    if !matches!(event, InputEvent::Change) {
                        return;
                    }
                    let ini = &mut this.ini_editors[index];
                    ini.document
                        .set_highlights(ini_highlights(&editor.read(cx).value()));
                    if !ini.conflict {
                        ini.error = None;
                        ini.save_task = ini.dirty(cx).then(|| {
                            cx.spawn(async move |view, cx| {
                                cx.background_executor().timer(INI_AUTOSAVE_DELAY).await;
                                let _ =
                                    view.update(cx, |this, cx| this.ini_editors[index].commit(cx));
                            })
                        });
                    }
                    cx.notify();
                },
            ));
        }

        let motion = ThemeManager::current(cx).motion;
        Self {
            section: SettingsSection::General,
            group_picker: PresenceTransition::new(motion.popover),
            group_anchor: Rc::default(),
            path_inputs,
            aes_key_input,
            gamebanana_username_input,
            youdao_id_input,
            youdao_secret_input,
            youdao_status,
            ini_editors,
            cache_sizes: CacheSizesState::Loading,
            cache_query: None,
            visible: false,
            groups: None,
            frame_now: now,
            _subscriptions: subscriptions,
            sidebar_motion: SidebarMotionState::new(),
            sidebar_enter: OneShotTransition::settled(),
            heading_enter: OneShotTransition::settled(),
            items_enter: OneShotTransition::settled(),
        }
    }

    fn trigger_entry_motion(&mut self, cx: &gpui::App) {
        let motion = &ThemeManager::current(cx).motion;
        let now = cx.background_executor().now();
        self.heading_enter = OneShotTransition::start(now, motion.enter);
        self.items_enter = OneShotTransition::staggered(
            now,
            modstudio_ui_kit::motion::Stagger {
                limit: usize::MAX,
                ..motion.stagger
            },
        );
    }

    fn has_pending_motion(&self, now: Instant) -> bool {
        self.sidebar_motion.is_active(now) || self.group_picker.is_animating(now)
    }

    fn advance_motion(&mut self, now: Instant) -> bool {
        let mut active = false;
        active |= self.sidebar_motion.advance(now);
        active |= self.sidebar_enter.advance(now);
        active |= self.heading_enter.advance(now);
        active |= self.items_enter.advance(now);
        active |= self.group_picker.advance(now);
        if let Some(items) = self.group_picker.value_mut() {
            active |= items.advance(now);
        }
        active
    }

    pub(crate) fn show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.visible = true;
        self.trigger_entry_motion(cx);
        self.sidebar_enter = self.heading_enter;
        self.refresh_section(window, cx);
    }

    pub(crate) fn hide(&mut self) {
        self.visible = false;
        self.cache_query = None;
    }

    pub(crate) fn select_section(&mut self, section: SettingsSection, window: &mut Window, cx: &mut Context<Self>) {
        if self.section != section {
            if self.visible {
                self.commit_section(window, cx);
            }
            self.cache_query = None;
            self.section = section;
            self.trigger_entry_motion(cx);
        }
        if self.visible {
            self.refresh_section(window, cx);
        }
        cx.notify();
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
        // 只回填已变动或保存失败的字段，保留其余尚未提交的内容。
        for (field, input) in &self.path_inputs {
            let reset = failed.is_some_and(|p| match field {
                PathField::Game => p.game_directory.is_some(),
                PathField::Launcher => p.game_launcher.is_some(),
                PathField::Mods => p.mods_directory.is_some(),
                PathField::Paks => p.paks_directory.is_some(),
                PathField::Backups => p.backups_directory.is_some(),
                PathField::Mapping => p.workbench_mapping.is_some(),
                PathField::Exports => p.workbench_exports.is_some(),
                PathField::Background => p.bg_service_exe.is_some(),
            });
            if reset || field.value(next) != field.value(Session::config(cx)) {
                set_input_if_changed(input, field.value(next), window, cx);
            }
        }
        if next.workbench_aes_key != Session::config(cx).workbench_aes_key
            || failed.is_some_and(|p| p.workbench_aes_key.is_some())
        {
            set_input_if_changed(&self.aes_key_input, &next.workbench_aes_key, window, cx);
        }
        if next.gamebanana_username != Session::config(cx).gamebanana_username
            || failed.is_some_and(|p| p.gamebanana_username.is_some())
        {
            set_input_if_changed(&self.gamebanana_username_input, &next.gamebanana_username, window, cx);
        }
        if self.visible && self.section == SettingsSection::Advanced {
            self.refresh_ini_text(window, cx);
        }
    }

    pub(crate) fn ini_dirty(&self, cx: &gpui::App) -> bool {
        self.ini_editors.iter().any(|ini| ini.dirty(cx))
    }

    fn refresh_ini_text(&mut self, window: &mut Window, cx: &mut Context<SettingsPage>) {
        for ini in &mut self.ini_editors {
            if !ini.dirty(cx) {
                ini.reload(window, cx);
            }
        }
    }

    fn commit_ini_files(&mut self, cx: &mut Context<Self>) {
        for ini in &mut self.ini_editors {
            ini.commit(cx);
        }
    }

    pub(crate) fn refresh_cache_sizes(&mut self, cx: &mut Context<Self>) {
        if !self.visible || self.section != SettingsSection::General {
            return;
        }
        self.cache_sizes = CacheSizesState::Loading;
        let data_root = Session::config(cx).game.data_dir();
        let query = cx
            .background_executor()
            .spawn(async move { measure_cache_sizes(&data_root) });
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
    fn section_paths(&self) -> impl Iterator<Item = &(PathField, Entity<InputState>)> {
        self.path_inputs
            .iter()
            .filter(|(field, _)| field.section() == self.section)
    }

    fn commit_section(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(patch) = self.flush(window, cx) {
            cx.emit(SettingsEvent::Update(Box::new(patch)));
        }
    }

    pub(crate) fn flush(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AppConfigPatch> {
        let mut patch = AppConfigPatch::default();
        let mut changed = false;
        for &(field, ref input) in self.section_paths() {
            let value = normalize_path_input(&input.read(cx).value());
            let current = field.value(Session::config(cx));
            if value == current {
                set_input_if_changed(input, &value, window, cx);
            } else if value.is_empty()
                && !matches!(
                    field,
                    PathField::Mapping | PathField::Exports | PathField::Background
                )
            {
                AppLogger::global().warning(format!("{}不能为空，已恢复为原配置。", field.label()));
                set_input_if_changed(input, &current.to_owned(), window, cx);
            } else if field == PathField::Background
                && !value.is_empty()
                && !Path::new(&value).is_file()
            {
                AppLogger::global().warning(format!("指定的背景服务程序不存在，未保存：{value}"));
            } else {
                field.set(&mut patch, value);
                changed = true;
            }
        }
        match self.section {
            SettingsSection::General | SettingsSection::Preferences => {}
            SettingsSection::Workbench => {
                let aes = self.aes_key_input.read(cx).value().trim().to_string();
                if aes == Session::config(cx).workbench_aes_key {
                    set_input_if_changed(&self.aes_key_input, &aes, window, cx);
                } else {
                    patch.workbench_aes_key = Some(aes);
                    changed = true;
                }
            }
            SettingsSection::Community => {
                let username = self.gamebanana_username_input.read(cx).value().trim().to_owned();
                if username == Session::config(cx).gamebanana_username {
                    set_input_if_changed(&self.gamebanana_username_input, &username, window, cx);
                } else {
                    patch.gamebanana_username = Some(username);
                    changed = true;
                }
            }
            SettingsSection::Advanced => self.commit_ini_files(cx),
            SettingsSection::Translation => self.commit_youdao_credentials(window, cx),
        }
        changed.then_some(patch)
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
}

impl IniEditor {
    fn dirty(&self, cx: &gpui::App) -> bool {
        self.original.as_deref().is_some_and(|original| {
            self.document.input().read(cx).value().as_ref() != normalize_ini_text(original)
        })
    }

    fn reload(&mut self, window: &mut Window, cx: &mut Context<SettingsPage>) {
        let config = Session::config(cx);
        let Some(path) = self.target.path(config) else {
            return;
        };
        let result = match self.target {
            IniTarget::Global => config.read_config_file(),
            IniTarget::Game => std::fs::read_to_string(path).map_err(Into::into),
        };
        match result {
            Ok(raw) => {
                let text = normalize_ini_text(&raw);
                self.original = Some(raw);
                self.error = None;
                self.conflict = false;
                self.save_task = None;
                if self.document.input().read(cx).value().as_ref() != text {
                    self.document.set_highlights(ini_highlights(&text));
                    self.document
                        .input()
                        .update(cx, |editor, cx| editor.set_value(text, window, cx));
                }
            }
            Err(error) => {
                let message = format!("读取{}失败：{error:#}", self.target.title());
                AppLogger::global().error(&message);
                self.error = Some(message);
            }
        }
    }

    fn commit(&mut self, cx: &mut Context<SettingsPage>) {
        self.save_task = None;
        if self.conflict || self.document.input().read(cx).is_composing() || !self.dirty(cx) {
            return;
        }
        let Some(original) = self.original.as_deref() else {
            return;
        };
        let content = self.document.input().read(cx).value().to_string();
        let config = Session::config(cx);
        let result = match self.target {
            IniTarget::Global => save_config_file(config, original, &content),
            IniTarget::Game => save_game_config_file(config, original, &content, |theme| {
                ThemeManager::registry(cx).ids().any(|id| id.0 == theme)
            }),
        };
        match result {
            Ok(next) => {
                self.original = Some(content.replace('\n', "\r\n"));
                self.error = None;
                cx.emit(SettingsEvent::IniSaved(Box::new(next)));
                AppLogger::global().info(format!("已保存{}。", self.target.title()));
            }
            Err(error) => {
                let message = format!("保存{}失败：{error:#}", self.target.title());
                self.conflict = error.is::<ConfigFileConflict>();
                self.error = Some(message.clone());
                AppLogger::global().error(message);
            }
        }
        cx.notify();
    }
}

fn normalize_ini_text(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}
