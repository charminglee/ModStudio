use modstudio_core::config::AppConfigPatch;
use modstudio_core::logger::AppLogger;
use nyui::gpui::{Context, Window};

use super::{AppPage, ModStudioApp, Session};
use crate::features::community::GameBananaAccount;
use crate::integrations::webview::{GameBananaAction, GameBananaBrowser, GameBananaReply};

impl ModStudioApp {
    pub(super) fn restore_gamebanana(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let session = cx.global::<Session>();
        if !session.gamebanana_account.checked
            && !session.config.gamebanana_username.is_empty()
            && !cfg!(test)
            && GameBananaBrowser::has_profile()
        {
            self.start_gamebanana(GameBananaAction::Restore, window, cx);
        }
    }

    pub(super) fn start_gamebanana(&mut self, action: GameBananaAction, window: &mut Window, cx: &mut Context<Self>) {
        let account = &mut cx.global_mut::<Session>().gamebanana_account;
        if account.pending.is_some() || std::env::var_os("MODSTUDIO_SMOKE_OFFLINE").is_some() {
            return;
        }
        account.pending = Some(action);
        self.notify_gamebanana(cx);
        if cfg!(test) {
            return;
        }
        let app = cx.weak_entity();
        let mut browser = self.gamebanana_browser.take();
        window
            .spawn(cx, async move |cx| {
                let result = async {
                    let session = match &mut browser {
                        Some(session) => session,
                        None => browser.insert(GameBananaBrowser::open(cx).await?),
                    };
                    session.run(action, cx).await
                }
                .await;
                let _ = cx.update(|window, cx| {
                    let _ = app.update(cx, |app, cx| {
                        app.finish_gamebanana(action, result, window, cx);
                        if cx.global::<Session>().gamebanana_account.member_id.is_some() {
                            app.gamebanana_browser = browser;
                        }
                    });
                });
            })
            .detach();
    }

    pub(super) fn finish_gamebanana(
        &mut self,
        action: GameBananaAction,
        result: anyhow::Result<GameBananaReply>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let account = &mut cx.global_mut::<Session>().gamebanana_account;
        if account.pending != Some(action) {
            return;
        }
        account.pending = None;
        let mut identity_changed = false;
        match result {
            Ok(GameBananaReply::Member { id, name }) => {
                account.sign_in(id, name);
                identity_changed = true;
                if action == GameBananaAction::Login {
                    let message = if self.visible_page() == Some(AppPage::GameBanana) {
                        "已登录 GameBanana。请在右键菜单或详情页再次操作。"
                    } else {
                        "已登录 GameBanana。"
                    };
                    self.show_toast(true, message, cx);
                }
            },
            Ok(GameBananaReply::Guest | GameBananaReply::Changed) => {
                *account = GameBananaAccount::default();
                account.checked = true;
                identity_changed = true;
                if matches!(action, GameBananaAction::Like { .. }) {
                    self.show_toast(false, "GameBanana 登录已失效或账号已切换，请重新登录。", cx);
                }
            },
            Ok(GameBananaReply::Liked { liked, count }) => {
                if let GameBananaAction::Like { mod_id, member, .. } = action
                    && account.member_id == Some(member)
                {
                    account.set_liked(mod_id, liked);
                    for page in self.pages.community.iter().chain(self.communities.values()) {
                        page.update(cx, |page, _| page.update_like_count(mod_id, count));
                    }
                }
            },
            Ok(GameBananaReply::Cancelled) => {},
            Err(error) => {
                let message = format!("GameBanana 操作失败：{error:#}");
                AppLogger::global().warning(&message);
                self.show_toast(false, message, cx);
            },
        }
        if identity_changed {
            let username = cx.global::<Session>().gamebanana_account.username.clone();
            if username != Session::config(cx).gamebanana_username {
                self.apply_config_patch(
                    AppConfigPatch {
                        gamebanana_username: Some(username),
                        ..Default::default()
                    },
                    window,
                    cx,
                );
            }
            if self.visible_page() == Some(AppPage::GameBanana)
                && let Some(page) = &self.pages.community
            {
                page.update(cx, |page, cx| page.sync_account(true, cx));
            }
        }
        self.notify_gamebanana(cx);
    }

    fn notify_gamebanana(&self, cx: &mut Context<Self>) {
        if let Some(page) = &self.pages.settings {
            page.update(cx, |_, cx| cx.notify());
        }
        if let Some(page) = &self.pages.community {
            page.update(cx, |_, cx| cx.notify());
        }
        cx.notify();
    }
}
