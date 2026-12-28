//! 辅助进程只启动一次 GPUI。Go 使用同步入口运行事件循环，其他线程仅投递完整快照。
mod config;
mod controller;
mod ffi;
#[cfg(target_os = "macos")]
#[path = "../../macos.rs"]
mod macos;
mod platform;
mod render;
mod window;

use anyhow::{Result, anyhow};
use async_channel::Receiver;
use config::Config;
use gpui_kit::gpui::{self, Application, QuitMode};
use std::{cell::Cell, rc::Rc};

type Update = Result<Config>;

fn run(
    cfg: Config,
    updates: Receiver<Update>,
    list: bool,
    ready: impl FnOnce() + 'static,
    moved: impl Fn(u64, f32, f32) + 'static,
) -> Result<Option<String>> {
    #[cfg(target_os = "windows")]
    let _dpi = platform::dpi_context()?;
    #[cfg(target_os = "linux")]
    anyhow::ensure!(
        ["WAYLAND_DISPLAY", "DISPLAY"]
            .iter()
            .any(|key| std::env::var_os(key).is_some_and(|v| !v.is_empty())),
        "a Wayland or X11 desktop is required"
    );
    let native = gpui::platform::current_platform(false);
    let fonts = native.text_system();
    // 纯图像浮层没有可聚焦控件，不建立空的辅助功能树及其平台连接。
    let app = Application::new_inaccessible(native).with_quit_mode(QuitMode::Explicit);
    #[cfg(target_os = "macos")]
    let app = app.with_windowing(gpui::WindowingRequest::Headless);
    let outcome = Rc::new(Cell::new(Err(anyhow!("window system closed unexpectedly"))));
    let result = outcome.clone();
    app.run(move |cx| {
        cx.set_app_identity(
            "org.tarocchilive.arcana-world.overlay",
            "Arcana World Overlay",
        );
        cx.spawn(async move |cx| {
            result.set(controller::run(cx, cfg, updates, list, ready, moved, fonts).await);
            #[cfg(target_os = "macos")]
            macos::stop_event_loop();
            #[cfg(not(target_os = "macos"))]
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    outcome.replace(Ok(None))
}
