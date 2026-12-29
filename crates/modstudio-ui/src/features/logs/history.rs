use std::collections::VecDeque;
use std::rc::Rc;

use modstudio_core::logger::{AppLogger, LogEntry};
use nyui::gpui::{Context, Task};
use tokio::sync::broadcast::error::RecvError;

const MAX_ENTRIES: usize = 4000;

pub(crate) struct LogHistory {
    pub(super) entries: VecDeque<Rc<LogEntry>>,
    _receiver: Task<()>,
}

impl LogHistory {
    pub(crate) fn new(cx: &mut Context<Self>) -> Self {
        // 多个测试窗口的调度器属于不同线程，不能由进程级日志广播跨线程唤醒。
        #[cfg(test)]
        if cx.is_test() {
            return Self {
                entries: VecDeque::new(),
                _receiver: Task::ready(()),
            };
        }
        let logger = AppLogger::global();
        let mut rx = logger.subscribe();
        let receiver = cx.spawn(async move |history, cx| {
            loop {
                let entry = match rx.recv().await {
                    Ok(entry) => Some(entry),
                    Err(RecvError::Lagged(_)) => {
                        rx = logger.subscribe();
                        None
                    },
                    Err(RecvError::Closed) => break,
                };
                if history
                    .update(cx, |state, cx| {
                        if let Some(entry) = entry {
                            state.push(entry, cx);
                        } else {
                            state.reload(cx);
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
        Self {
            entries: logger.snapshot().into_iter().map(Rc::new).collect(),
            _receiver: receiver,
        }
    }

    pub(crate) fn push(&mut self, entry: LogEntry, cx: &mut Context<Self>) {
        if self.entries.len() >= MAX_ENTRIES {
            self.entries.pop_front();
        }
        self.entries.push_back(Rc::new(entry));
        cx.notify();
    }

    pub(super) fn reload(&mut self, cx: &mut Context<Self>) {
        self.entries = AppLogger::global()
            .snapshot()
            .into_iter()
            .map(Rc::new)
            .collect();
        cx.notify();
    }
}
