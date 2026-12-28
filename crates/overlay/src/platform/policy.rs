use super::Screen;
use crate::config::Config;
use gpui_kit::gpui::{Bounds, Pixels, WindowBackgroundAppearance, WindowBounds, WindowOptions};
use std::time::Duration;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Interaction {
    Passthrough,
    Draggable,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct WindowPolicy {
    pub frame: Bounds<Pixels>,
    pub interaction: Interaction,
    pub show_in_taskbar: bool,
}

impl WindowPolicy {
    pub(crate) fn new(frame: Bounds<Pixels>, cfg: &Config, unlocked: bool) -> Self {
        Self {
            frame,
            interaction: if unlocked {
                Interaction::Draggable
            } else {
                Interaction::Passthrough
            },
            show_in_taskbar: cfg.style.elegant.show_in_taskbar,
        }
    }

    pub(crate) fn locked(self) -> bool {
        self.interaction == Interaction::Passthrough
    }

    pub(crate) fn options(self, screen: &Screen) -> WindowOptions {
        WindowOptions {
            titlebar: None,
            display_id: Some(screen.display_id),
            window_bounds: Some(WindowBounds::Windowed(self.frame)),
            window_background: WindowBackgroundAppearance::Transparent,
            focus: false,
            // 浮层始终不抢焦点，默认的后台 30 帧限制会让入场动画跳帧。
            // 只放宽非活动窗口的限制，静止时不请求帧，仍服从省电与温控策略。
            inactive_frame_interval: Some(Duration::from_micros(16_667)),
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            app_id: Some("org.tarocchilive.arcana-world.overlay".into()),
            ..Default::default()
        }
    }
}
