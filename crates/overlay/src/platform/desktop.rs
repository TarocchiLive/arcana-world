use super::Screen;
use anyhow::{Result, anyhow};
use gpui_kit::gpui::{App, AsyncApp, DisplayId, Task, Window};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{cell::Cell, collections::HashMap, rc::Rc};

// SetWindowPos 和 setFrame: 都会同步触发 GPUI 的移动、缩放回调。
// 等当前 App 借用释放后再调用原生 API，否则窗口尺寸变化无法交给渲染器。
pub(super) struct Placements {
    cx: AsyncApp,
    tasks: HashMap<DisplayId, Task<()>>,
    failure: Rc<Cell<Option<anyhow::Error>>>,
}

impl Placements {
    pub fn new(cx: &App) -> Self {
        Self {
            cx: cx.to_async(),
            tasks: HashMap::new(),
            failure: Rc::default(),
        }
    }

    pub fn schedule(
        &mut self,
        window: &Window,
        screen: &Screen,
        place: impl FnOnce(RawWindowHandle) -> Result<()> + 'static,
    ) -> Result<()> {
        self.check()?;
        let handle = window.window_handle();
        let mut cx = self.cx.clone();
        let failure = self.failure.clone();
        let task = self.cx.foreground_executor().spawn(async move {
            // 队列只保存带代次的 GPUI 句柄。在主线程临用前重新取得原生句柄，
            // 释放 App 借用后立即应用，中间不让出执行权。
            let result = handle
                .update(&mut cx, |_, window, _| {
                    HasWindowHandle::window_handle(window).map(|handle| handle.as_raw())
                })
                .and_then(|raw| {
                    raw.map_err(|error| anyhow!("cannot access the native overlay window: {error}"))
                })
                .and_then(place);
            if let Err(error) = result {
                failure.set(Some(error));
            }
        });
        // 丢弃 Task 会取消尚未执行的放置；拖动只需最新帧，移除窗口时同理。
        self.tasks.insert(screen.display_id, task);
        Ok(())
    }

    pub fn remove(&mut self, screen: &Screen) -> Result<()> {
        self.tasks.remove(&screen.display_id);
        self.check()
    }

    pub fn check(&self) -> Result<()> {
        match self.failure.take() {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }

    pub fn ready(&self) -> Result<bool> {
        self.check()?;
        Ok(self.tasks.values().all(Task::is_ready))
    }
}
