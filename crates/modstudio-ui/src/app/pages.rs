use super::navigation::HistoryEntry;
use super::sidebar::SidebarResize;
use super::{AppPage, ModStudioApp};
use crate::features::community::{CommunityEvent, CommunityPage};
use crate::features::library::LibraryPage;
use crate::features::logs::{LogHistory, LogsPage};
use crate::features::settings::{CacheSizesState, PathField, SettingsEvent, SettingsPage};
use crate::features::workbench::{WorkbenchEvent, WorkbenchPage, WorkbenchSubTab};
use crate::integrations::webview::GameBananaAction;
use gpui::{App, AppContext as _, Context, Entity, Window};
use modstudio_core::config::{AppConfigData, AppConfigPatch, LayoutChange, normalize_path_input};
use modstudio_core::logger::AppLogger;

impl gpui::EventEmitter<SidebarResize> for LibraryPage {}
impl gpui::EventEmitter<SidebarResize> for WorkbenchPage {}
impl gpui::EventEmitter<SidebarResize> for SettingsPage {}

pub(crate) struct PageCache {
    pub(crate) library: Entity<LibraryPage>,
    pub(crate) community: Option<Entity<CommunityPage>>,
    pub(super) workbench: Option<Entity<WorkbenchPage>>,
    pub(super) initial_tab: WorkbenchSubTab,
    visible: Option<AppPage>,
    pub(super) back_stack: Vec<HistoryEntry>,
    pub(super) forward_stack: Vec<HistoryEntry>,
    subscriptions: Vec<gpui::Subscription>,
    pub(super) logs: Option<Entity<LogsPage>>,
    pub(super) history: Entity<LogHistory>,
    pub(super) settings: Option<Entity<SettingsPage>>,
}

impl PageCache {
    pub(super) fn new(
        config: &AppConfigData,
        history: Entity<LogHistory>,
        window: &mut Window,
        cx: &mut Context<ModStudioApp>,
    ) -> Self {
        let library = cx.new(|cx| LibraryPage::new(config, window, cx));
        let subscriptions = vec![
            cx.subscribe_in(&library, window, ModStudioApp::on_library_event),
            cx.subscribe_in(&library, window, ModStudioApp::on_sidebar_resize),
            cx.observe(&library, |this: &mut ModStudioApp, _, cx| {
                if this.visible_page() == Some(AppPage::Mods) {
                    cx.notify();
                }
            }),
        ];
        Self {
            library,
            subscriptions,
            visible: None,
            back_stack: Vec::new(),
            forward_stack: Vec::new(),
            workbench: None,
            initial_tab: WorkbenchSubTab::Assets,
            community: None,
            logs: None,
            settings: None,
            history,
        }
    }
}

impl ModStudioApp {
    pub(super) fn sync_pages(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let page = self
            .visible_page()
            .filter(|page| page.available(super::Session::config(cx)));
        if self.pages.visible == page {
            return;
        }
        self.hide_page(cx);
        self.pages.visible = page;
        self.show_page(page, window, cx);
    }

    pub(super) fn hide_page(&mut self, cx: &mut Context<Self>) {
        match self.pages.visible.take() {
            Some(AppPage::GameBanana | AppPage::AyakaMods) => {
                if let Some(page) = &self.pages.community {
                    page.update(cx, |page, _| page.hide());
                }
            }
            Some(AppPage::Mods) => self.pages.library.update(cx, |page, cx| page.hide(cx)),
            Some(AppPage::Logs) => {
                if let Some(logs) = &self.pages.logs {
                    logs.update(cx, |page, _| page.hide());
                }
            }
            Some(AppPage::Settings) => {
                if let Some(settings) = &self.pages.settings {
                    settings.update(cx, |page, _| page.hide());
                }
            }
            Some(AppPage::Workbench) => {
                if let Some(page) = &self.pages.workbench {
                    page.update(cx, |page, _| page.hide());
                }
            }
            None => {}
        }
    }

    fn show_page(&mut self, page: Option<AppPage>, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(page, Some(AppPage::GameBanana | AppPage::Settings)) {
            self.restore_gamebanana(window, cx);
        }
        match page {
            Some(route @ (AppPage::GameBanana | AppPage::AyakaMods)) => {
                self.community_page(window, cx)
                    .update(cx, |page, cx| page.show(route, cx));
            }
            Some(AppPage::Mods) => self.pages.library.update(cx, |page, cx| page.show(cx)),
            Some(AppPage::Logs) => {
                let logs = self.pages.logs.get_or_insert_with(|| {
                    cx.new(|cx| LogsPage::new(self.pages.history.clone(), window, cx))
                });
                logs.update(cx, |page, cx| page.show(cx));
            }
            Some(AppPage::Settings) => {
                let settings = self.settings_page(window, cx);
                self.sync_settings_groups(cx);
                settings.update(cx, |page, cx| page.show(window, cx));
            }
            Some(AppPage::Workbench) => {
                self.workbench_page(window, cx)
                    .update(cx, |page, cx| page.show(cx));
            }
            None => {}
        }
    }

    pub(super) fn workbench_page(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<WorkbenchPage> {
        self.pages
            .workbench
            .get_or_insert_with(|| {
                let page = cx.new(|cx| WorkbenchPage::new(self.pages.initial_tab, window, cx));
                self.pages.subscriptions.push(cx.subscribe_in(
                    &page,
                    window,
                    Self::on_sidebar_resize,
                ));
                self.pages.subscriptions.push(cx.subscribe_in(
                    &page,
                    window,
                    |this, page, event, window, cx| match event {
                        WorkbenchEvent::SelectTab(tab) => {
                            if page.read(cx).tab != *tab {
                                this.record_navigation(cx);
                                page.update(cx, |page, cx| page.select_tab(*tab, cx));
                            }
                        }
                        WorkbenchEvent::Layout(change) => {
                            this.save_split_layout(*change, window, cx)
                        }
                        WorkbenchEvent::AssetsExported(directory) => {
                            let path = normalize_path_input(&directory.to_string_lossy());
                            if path != super::Session::config(cx).last_asset_export_directory {
                                this.apply_config_patch(
                                    AppConfigPatch {
                                        last_asset_export_directory: Some(path),
                                        ..Default::default()
                                    },
                                    window,
                                    cx,
                                );
                            }
                        }
                        WorkbenchEvent::ModelChanged => {
                            if this.visible_page() == Some(AppPage::Workbench) {
                                this.sync_webview_airspace(cx);
                                cx.notify();
                            }
                        }
                    },
                ));
                page
            })
            .clone()
    }

    fn on_sidebar_resize<T: 'static>(
        &mut self,
        _: &Entity<T>,
        resize: &SidebarResize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.save_split_layout(LayoutChange::Sidebar(resize.0), window, cx);
    }

    fn save_split_layout(
        &mut self,
        change: LayoutChange,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        AppLogger::global().info("正在保存分栏布局。");
        self.apply_config_patch(
            AppConfigPatch {
                split_layout: Some(change),
                ..Default::default()
            },
            window,
            cx,
        );
    }

    pub(super) fn community_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<CommunityPage> {
        self.pages
            .community
            .get_or_insert_with(|| {
                let page = cx.new(|cx| CommunityPage::new(self.brand_images.clone(), window, cx));
                self._subscriptions
                    .push(cx.observe(&page, |this, entity, cx| {
                        if this.pages.community.as_ref() != Some(&entity) {
                            return;
                        }
                        if matches!(
                            this.visible_page(),
                            Some(AppPage::GameBanana | AppPage::AyakaMods | AppPage::Mods)
                        ) {
                            cx.notify();
                        }
                    }));
                self._subscriptions.push(cx.subscribe_in(
                    &page,
                    window,
                    |this, entity, event, window, cx| {
                        if this.pages.community.as_ref() != Some(entity) {
                            return;
                        }
                        match event {
                            CommunityEvent::Like(id) => {
                                let account = &cx.global::<super::Session>().gamebanana_account;
                                let action = match account.member_id {
                                    Some(member) => GameBananaAction::Like {
                                        mod_id: *id,
                                        member,
                                        liked: !account.has_liked(*id),
                                    },
                                    None => GameBananaAction::Login,
                                };
                                this.start_gamebanana(action, window, cx);
                            },
                            CommunityEvent::CopyToClipboard(text, message) => {
                                cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.clone()));
                                this.show_toast(true, *message, cx);
                            },
                            CommunityEvent::Updates(action) => this.handle_update_action(action, window, cx),
                            CommunityEvent::ProfileLoaded(profile) => this.accept_update_profile(profile.clone(), cx),
                            CommunityEvent::PendingDownload => cx.notify(),
                            CommunityEvent::ConfirmDownload(file, name) => {
                                let auto_install =
                                    super::Session::config(cx).gamebanana_install_after_download;
                                this.open_modal_with_text(
                                    super::modals::ActiveModal::CommunityDownload {
                                        file: file.clone(),
                                        auto_install,
                                    },
                                    name,
                                    window,
                                    cx,
                                )
                            }
                            CommunityEvent::Imported => this.refresh_mod_library(None, cx),
                        }
                    },
                ));
                page
            })
            .clone()
    }

    pub(super) fn settings_page(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<SettingsPage> {
        self.pages
            .settings
            .get_or_insert_with(|| {
                let page = cx.new(|cx| SettingsPage::new(window, cx));
                self.pages.subscriptions.push(cx.subscribe_in(
                    &page,
                    window,
                    Self::on_sidebar_resize,
                ));
                self.pages
                    .subscriptions
                    .push(cx.observe(&page, |this, _, cx| {
                        if this.visible_page() == Some(AppPage::Settings) {
                            cx.notify();
                        }
                    }));
                self.pages.subscriptions.push(cx.subscribe_in(
                    &page,
                    window,
                    |this, page, event, window, cx| match event {
                        SettingsEvent::GameBananaAccount => {
                            let signed_in = cx.global::<super::Session>().gamebanana_account.member_id.is_some();
                            let action = if signed_in { GameBananaAction::Logout } else { GameBananaAction::Login };
                            this.start_gamebanana(action, window, cx);
                        },
                        SettingsEvent::SelectSection(section) => {
                            if page.read(cx).section != *section {
                                this.record_navigation(cx);
                            }
                            page.update(cx, |page, cx| page.select_section(*section, window, cx));
                        }
                        SettingsEvent::Update(patch) => {
                            this.apply_config_patch((**patch).clone(), window, cx);
                        }
                        SettingsEvent::IniSaved(config) => {
                            this.apply_saved_config((**config).clone(), window, cx)
                        }
                        SettingsEvent::Browse(field) => this.browse_setting(*field, window, cx),
                        SettingsEvent::ClearCache => this.open_clear_cache_modal(cx),
                    },
                ));
                page
            })
            .clone()
    }

    pub(crate) fn sync_settings_groups(&mut self, cx: &mut Context<Self>) {
        if self.visible_page() == Some(AppPage::Settings)
            && let Some(page) = &self.pages.settings
        {
            let groups = self.pages.library.read(cx).available_exempt_groups(cx);
            page.update(cx, |page, cx| page.set_groups(groups, cx));
        }
    }

    pub(super) fn flush_current_settings_section(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // 窗口关闭时不会再分派窗口事件，先同步写回本次编辑。
        if let Some(settings) = &self.pages.settings
            && let Some(patch) = settings.update(cx, |page, cx| page.flush(window, cx))
        {
            return self.apply_config_patch(patch, window, cx);
        }
        true
    }

    pub(crate) fn cache_sizes(&self, cx: &App) -> CacheSizesState {
        self.pages
            .settings
            .as_ref()
            .map_or(CacheSizesState::Loading, |page| page.read(cx).cache_sizes)
    }

    pub(super) fn refresh_cache_sizes(&self, cx: &mut Context<Self>) {
        if !self.modal.is_closing_locked()
            && let Some(page) = &self.pages.settings
        {
            page.update(cx, |page, cx| page.refresh_cache_sizes(cx));
        }
    }

    fn browse_setting(&mut self, field: PathField, window: &mut Window, cx: &mut Context<Self>) {
        let dialog = rfd::AsyncFileDialog::new().set_parent(window);
        let dialog = match field {
            PathField::Game => dialog.set_title("选择游戏安装目录"),
            PathField::Launcher => dialog
                .set_title("选择游戏启动器（.exe）")
                .add_filter("可执行文件", &["exe"]),
            PathField::Mods => dialog.set_title("选择模组安装目录"),
            PathField::Paks => dialog.set_title("选择游戏资源目录（Paks）"),
            PathField::Backups => dialog.set_title("选择模组备份目录"),
            PathField::Exports => dialog.set_title("选择导出目录"),
            PathField::Background => dialog
                .set_title("选择 SmartBackground 背景服务程序（.exe）")
                .add_filter("可执行文件", &["exe"]),
            PathField::Mapping => dialog
                .set_title("选择属性映射文件（.usmap）")
                .add_filter("Unreal 映射文件", &["usmap"]),
        };
        super::Session::run_file_dialog(
            window,
            cx,
            || async move {
                match field {
                    PathField::Game
                    | PathField::Mods
                    | PathField::Paks
                    | PathField::Backups
                    | PathField::Exports => dialog.pick_folder().await,
                    _ => dialog.pick_file().await,
                }
            },
            move |this, handle, window, cx| {
                let path = normalize_path_input(&handle.path().to_string_lossy());
                this.apply_config_patch(field.patch(path), window, cx);
            },
        );
    }
}
