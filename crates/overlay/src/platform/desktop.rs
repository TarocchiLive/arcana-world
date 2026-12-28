use super::Screen;
use crate::platform::policy::WindowPolicy;
use anyhow::{Result, anyhow};
use gpui_kit::gpui::{App, AsyncApp, DisplayId, Task, Window};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{cell::Cell, collections::HashMap, rc::Rc};

// SetWindowPos 和 setFrame: 都会同步触发 GPUI 的移动、缩放回调。
// 等当前 App 借用释放后再调用原生 API，否则窗口尺寸变化无法交给渲染器。
pub(super) struct Placements {
    cx: AsyncApp,
    tasks: HashMap<DisplayId, Placement>,
    failure: Rc<Cell<Option<anyhow::Error>>>,
}

struct Placement {
    task: Task<()>,
    previous: Option<WindowPolicy>,
    target: WindowPolicy,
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
        policy: WindowPolicy,
        place: impl FnOnce(RawWindowHandle, Option<WindowPolicy>) -> Result<()> + 'static,
    ) -> Result<()> {
        self.check()?;
        // 丢弃未执行的任务，只以上次实际完成的策略为基准，避免跳过首次初始化。
        let display_id = screen.display_id;
        let previous = self.tasks.remove(&display_id).and_then(|old| {
            if old.task.is_ready() {
                Some(old.target)
            } else {
                old.previous
            }
        });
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
                .and_then(|raw| place(raw, previous));
            if let Err(error) = result {
                failure.set(failure.take().or_else(|| {
                    Some(error.context(format!("place overlay window on {display_id:?}")))
                }));
            }
        });
        self.tasks.insert(
            display_id,
            Placement {
                task,
                previous,
                target: policy,
            },
        );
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
        Ok(self
            .tasks
            .values()
            .all(|placement| placement.task.is_ready()))
    }
}
