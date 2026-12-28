use super::Panel;
use gpui_kit::gpui::{
    Context, CursorStyle, Div, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Window,
    canvas, point, prelude::*,
};
use std::time::Instant;

impl Panel {
    fn start_drag(&mut self, event: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if !self.cfg.unlocked && !self.resources.unlock.get().can_start(Instant::now()) {
            return;
        }
        self.drag = Some(event.position - self.origin());
        cx.notify();
    }

    fn drag(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(anchor) = self.drag else { return };
        if !event.dragging() {
            self.stop_drag(cx);
            return;
        }
        #[cfg(not(target_os = "macos"))]
        let pointer = self.frame.origin + event.position - self.origin();
        #[cfg(target_os = "macos")]
        let pointer = self.resources.platform.borrow().drag_pointer();
        #[cfg(target_os = "linux")]
        let pointer = match self
            .resources
            .platform
            .borrow()
            .drag_pointer(&self.screen, pointer)
        {
            Ok(position) => position,
            Err(error) => {
                self.resources.error.set(Some(error));
                return;
            }
        };
        let desired = pointer - anchor;
        let bounds = self.screen.bounds;
        let right = bounds.right() - self.frame.size.width;
        let bottom = bounds.bottom() - self.frame.size.height;
        let origin = point(
            desired.x.round().clamp(bounds.left(), right),
            desired.y.round().clamp(bounds.top(), bottom),
        );
        if origin != self.frame.origin {
            if !self.cfg.unlocked {
                let unlock = &self.resources.unlock;
                let Some(dragging) = unlock.get().drag(Instant::now()) else {
                    return;
                };
                unlock.set(dragging);
            }
            self.frame.origin = origin;
            self.prepare(window);
            cx.notify();
        }
    }

    fn stop_drag(&mut self, cx: &mut Context<Self>) {
        if self.drag.take().is_none() {
            return;
        }
        let unlock = &self.resources.unlock;
        if let Some(released) = unlock
            .get()
            .release(|| self.cfg.offsets(self.screen.bounds, self.frame))
        {
            unlock.set(released);
            let _ = self.resources.released.try_send(());
        }
        cx.notify();
    }

    pub(super) fn draggable(&self, panel: Div, cx: &mut Context<Self>) -> Div {
        // 非激活面板不依赖悬停状态。只在面板内起拖，移动和松手在窗外也生效。
        let start = cx.listener(Self::start_drag);
        let move_panel = cx.listener(Self::drag);
        let stop = cx.listener(|panel, _: &MouseUpEvent, _, cx| panel.stop_drag(cx));
        let pointer = canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                    if phase.capture()
                        && event.button == MouseButton::Left
                        && bounds.contains(&event.position)
                    {
                        start(event, window, cx);
                    }
                });
                window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                    if phase.capture() && event.button == MouseButton::Left {
                        stop(event, window, cx);
                    }
                });
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase.capture() {
                        move_panel(event, window, cx);
                    }
                });
            },
        )
        .absolute()
        .size_full();
        panel.child(pointer).cursor(if self.drag.is_some() {
            CursorStyle::ClosedHand
        } else {
            CursorStyle::OpenHand
        })
    }
}
