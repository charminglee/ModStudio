use super::{AppPage, ModStudioApp};
use crate::features::logs::{LogHistory, LogsPage};
use gpui::{AppContext as _, Context, Entity, Window};

pub(super) struct PageCache {
    visible: Option<AppPage>,
    pub(super) logs: Option<Entity<LogsPage>>,
    pub(super) history: Entity<LogHistory>,
}

impl PageCache {
    pub(super) fn new(cx: &mut Context<ModStudioApp>) -> Self {
        Self {
            visible: None,
            logs: None,
            history: cx.new(LogHistory::new),
        }
    }

    pub(super) fn sync(
        &mut self,
        page: Option<AppPage>,
        window: &mut Window,
        cx: &mut Context<ModStudioApp>,
    ) {
        if self.visible == page {
            return;
        }
        if page == Some(AppPage::Logs) {
            let logs = self.logs.get_or_insert_with(|| {
                cx.new(|cx| LogsPage::new(self.history.clone(), window, cx))
            });
            logs.update(cx, |page, cx| page.show(cx));
        } else if self.visible == Some(AppPage::Logs)
            && let Some(logs) = &self.logs
        {
            logs.update(cx, |page, _| page.hide());
        }
        self.visible = page;
    }
}
