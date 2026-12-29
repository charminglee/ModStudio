use std::time::Duration;

use anyhow::{Context as _, Result, bail, ensure};
use gpui_webview::WebView;
use modstudio_core::paths::config_root;
use nyui::gpui::{
    self,
    AppContext as _,
    AsyncWindowContext,
    Bounds,
    Entity,
    IntoElement,
    ParentElement as _,
    Render,
    Styled as _,
    WindowBounds,
    WindowOptions,
    div,
    px,
    size,
};
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};
use webview2_com::ClearBrowsingDataCompletedHandler;
use webview2_com::Microsoft::Web::WebView2::Win32::{ICoreWebView2_13, ICoreWebView2Profile2};
use windows::core::Interface as _;
use wry::{PageLoadEvent, WebViewBuilder, WebViewExtWindows as _};

use super::ParentHwnd;

const LOGIN_URL: &str = "https://gamebanana.com/members/account/login";
const SESSION_URL: &str = "https://gamebanana.com/apiv13/Member/UiConfig?_sUrl=%2F";
const SCRIPT: &str = include_str!("gamebanana.js");

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum GameBananaAction {
    Restore,
    Login,
    Logout,
    Like { mod_id: u64, member: u64, liked: bool },
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum GameBananaReply {
    Member { id: u64, name: String },
    Guest,
    Changed,
    Cancelled,
    Liked { liked: bool, count: u64 },
}

pub(crate) struct GameBananaBrowser {
    client:  wry::WebView,
    profile: wry::WebContext,
    replies: mpsc::Receiver<Value>,
}

struct LoginWindow(Option<Entity<WebView>>);

impl Render for LoginWindow {
    fn render(&mut self, _: &mut gpui::Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        div().size_full().children(self.0.clone())
    }
}

fn gamebanana_url(raw: &str) -> bool {
    url::Url::parse(raw).is_ok_and(|url| {
        url.scheme() == "https"
            && url.host_str() == Some("gamebanana.com")
            && url.port().is_none()
            && url.username().is_empty()
            && url.password().is_none()
    })
}

fn parse_reply(value: &Value, action: GameBananaAction) -> Result<GameBananaReply> {
    match value["status"].as_str() {
        Some("guest") => Ok(GameBananaReply::Guest),
        Some("changed") => Ok(GameBananaReply::Changed),
        Some("member") if matches!(action, GameBananaAction::Login | GameBananaAction::Restore) => {
            let id = value["id"]
                .as_u64()
                .filter(|&id| id > 0)
                .context("GameBanana 账号编号无效。")?;
            let name = value["name"].as_str().unwrap_or_default().trim();
            ensure!(
                !name.is_empty() && !name.contains(char::is_control),
                "GameBanana 用户名无效。"
            );
            Ok(GameBananaReply::Member {
                id,
                name: name.to_owned(),
            })
        },
        Some("liked") => {
            let GameBananaAction::Like { liked, .. } = action else {
                bail!("GameBanana 返回了意外的点赞结果。");
            };
            ensure!(value["liked"] == liked, "GameBanana 未确认点赞状态。");
            let count = value["count"].as_u64().context("GameBanana 点赞数无效。")?;
            Ok(GameBananaReply::Liked { liked, count })
        },
        Some("denied") => bail!("GameBanana 不允许当前账号执行此操作。"),
        Some("rate_limited") => bail!("GameBanana 请求过于频繁，请稍后重试。"),
        Some("unchanged") => bail!("GameBanana 上的点赞状态未改变，请稍后重试。"),
        _ => bail!("GameBanana 未确认操作结果，请刷新后重试。"),
    }
}

impl GameBananaBrowser {
    pub(crate) fn has_profile() -> bool {
        config_root().join("gamebanana-webview").is_dir()
    }

    pub(crate) async fn open(cx: &mut AsyncWindowContext) -> Result<Self> {
        let parent = cx.update(|window, _| ParentHwnd::from_window(window))??;
        let mut profile = wry::WebContext::new(Some(config_root().join("gamebanana-webview")));
        let (tx, replies) = mpsc::channel(4);
        let (loaded, mut ready) = mpsc::channel(1);
        let client = WebViewBuilder::new_with_web_context(&mut profile)
            .with_visible(false)
            .with_focused(false)
            .with_url(SESSION_URL)
            .with_navigation_handler(|url| url == SESSION_URL)
            .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
            .with_on_page_load_handler(move |event, url| {
                if matches!(event, PageLoadEvent::Finished) && url == SESSION_URL {
                    let _ = loaded.try_send(());
                }
            })
            .with_ipc_handler(move |request| {
                if request.uri() == SESSION_URL
                    && request.body().len() < 2048
                    && let Ok(value) = serde_json::from_str(request.body())
                {
                    let _ = tx.try_send(value);
                }
            })
            .build_as_child(&parent)
            .context("初始化 GameBanana 会话失败。")?;
        tokio::select! {
            result = ready.recv() => result.context("GameBanana 会话已关闭。")?,
            _ = cx.background_executor().timer(Duration::from_secs(20)) => bail!("连接 GameBanana 超时。"),
        }
        Ok(Self {
            client,
            profile,
            replies,
        })
    }

    async fn request(&mut self, action: GameBananaAction, cx: &AsyncWindowContext) -> Result<GameBananaReply> {
        let request = uuid::Uuid::new_v4().to_string();
        let args = match action {
            GameBananaAction::Like { mod_id, member, liked } => {
                json!({"request": request, "member": member, "mod": mod_id, "liked": liked})
            },
            _ => json!({"request": request}),
        };
        self.client.evaluate_script(&format!("({SCRIPT})({args})"))?;
        let timeout = cx.background_executor().timer(Duration::from_secs(25));
        tokio::pin!(timeout);
        loop {
            tokio::select! {
                message = self.replies.recv() => {
                    let value = message.context("GameBanana 会话已关闭。")?;
                    if value["request"] == request {
                        return parse_reply(&value, action);
                    }
                }
                _ = &mut timeout => bail!("GameBanana 响应超时，请刷新后确认操作结果。"),
            }
        }
    }

    pub(crate) async fn run(
        &mut self,
        action: GameBananaAction,
        cx: &mut AsyncWindowContext,
    ) -> Result<GameBananaReply> {
        if action == GameBananaAction::Logout {
            let (tx, rx) = oneshot::channel();
            let profile: ICoreWebView2Profile2 =
                unsafe { self.client.webview().cast::<ICoreWebView2_13>()?.Profile()?.cast()? };
            unsafe {
                profile.ClearBrowsingDataAll(&ClearBrowsingDataCompletedHandler::create(Box::new(move |result| {
                    let _ = tx.send(result);
                    Ok(())
                })))?;
            }
            tokio::select! {
                result = rx => result??,
                _ = cx.background_executor().timer(Duration::from_secs(15)) => bail!("清理 GameBanana 登录状态超时。"),
            }
            return Ok(GameBananaReply::Guest);
        }
        let status = self.request(action, cx).await?;
        if action != GameBananaAction::Login || status != GameBananaReply::Guest {
            return Ok(status);
        }

        let (close, mut closed) = mpsc::channel(1);
        let (handle, page) = cx
            .update(|_, cx| {
                let options = WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                        None,
                        size(px(880.), px(720.)),
                        cx,
                    ))),
                    ..Default::default()
                };
                gpui::open_window(options, cx, move |window, cx| {
                    window.set_window_title("登录 GameBanana");
                    window.on_window_should_close(cx, move |_, _| {
                        let _ = close.try_send(());
                        true
                    });
                    cx.new(|_| LoginWindow(None))
                })
            })?
            .await?;
        let login = async {
            let parent = handle.update(cx, |_, window, _| ParentHwnd::from_window(window))??;
            let (loaded, mut navigations) = mpsc::channel(1);
            let raw = WebViewBuilder::new_with_web_context(&mut self.profile)
                .with_url(LOGIN_URL)
                .with_navigation_handler(|url| gamebanana_url(&url))
                .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
                .with_download_started_handler(|_, _| false)
                .with_on_page_load_handler(move |event, url| {
                    if matches!(event, PageLoadEvent::Finished) && gamebanana_url(&url) {
                        let _ = loaded.try_send(());
                    }
                })
                .build_as_child(&parent)?;
            handle.update(cx, |_, window, cx| {
                let view = WebView::new(raw, window, cx);
                page.update(cx, |page, cx| {
                    page.0 = Some(cx.new(|_| view));
                    cx.notify();
                });
            })?;
            loop {
                tokio::select! {
                    _ = closed.recv() => return Ok(GameBananaReply::Cancelled),
                    navigation = navigations.recv() => {
                        if navigation.is_none() { return Ok(GameBananaReply::Cancelled); }
                    },
                    _ = cx.background_executor().timer(Duration::from_secs(5)) => {},
                }
                if cx.update(|_, _| ()).is_err() {
                    return Ok(GameBananaReply::Cancelled);
                }
                let result = tokio::select! {
                    _ = closed.recv() => return Ok(GameBananaReply::Cancelled),
                    reply = self.request(action, cx) => reply?,
                };
                if result != GameBananaReply::Guest {
                    return Ok(result);
                }
            }
        }
        .await;
        let _ = handle.update(cx, |_, window, _| window.remove_window());
        login
    }
}

#[cfg(test)]
#[path = "../../tests/integrations/webview/gamebanana.rs"]
mod tests;
