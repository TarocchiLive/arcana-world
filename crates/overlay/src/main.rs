//! 精美浮层独占本进程的 GPUI 事件循环；主线程渲染，输入线程只投递最新完整快照。
mod cli;
mod config;
mod controller;
#[cfg(target_os = "macos")]
#[path = "../../macos.rs"]
mod macos;
mod managed;
mod platform;
#[cfg(target_os = "linux")]
#[path = "../../portable.rs"]
mod portable;
mod render;
mod window;

use anyhow::{Result, anyhow};
use async_channel::{Receiver, Sender};
use config::Config;
use gpui_kit::gpui::{self, Application, QuitMode};
use std::{cell::Cell, process::ExitCode, rc::Rc};

type Update = Result<Config>;

enum Mode {
    Managed(managed::Events),
    List,
    Standalone,
}

impl Mode {
    fn ready(&self) -> Result<()> {
        match self {
            Self::Managed(events) => events.ready()?,
            Self::Standalone => eprintln!("Arcana World Overlay: ready; Ctrl+C to close"),
            Self::List => unreachable!(),
        }
        Ok(())
    }

    fn moved(&self, id: u64, x: f32, y: f32) -> Result<()> {
        if let Self::Managed(events) = self {
            events.moved(id, x, y)?;
        }
        Ok(())
    }
}

fn main() -> ExitCode {
    let mut context = String::new();
    match cli::run(&mut context) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let message = format!("{error:#}").replace(['\n', '\r'], " ");
            eprintln!("arcana-world-overlay: fatal: backend=gpui{context} err={message}");
            ExitCode::FAILURE
        }
    }
}

fn initialize() -> Result<(Sender<Update>, Receiver<Update>)> {
    #[cfg(target_os = "linux")]
    // 此时尚未启动信号、管道或 GPUI 线程，可以安全地修改进程环境。
    unsafe {
        portable::configure()?;
        std::env::remove_var("XDG_ACTIVATION_TOKEN");
        std::env::remove_var("DESKTOP_STARTUP_ID");
    }
    let (tx, rx) = async_channel::bounded(1);
    let stop = tx.clone();
    ctrlc::set_handler(move || {
        stop.close();
    })?;
    Ok((tx, rx))
}

fn run(cfg: Config, updates: Receiver<Update>, mode: Mode) -> Result<Option<String>> {
    if updates.is_closed() {
        return Ok(None);
    }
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
            result.set(controller::run(cx, cfg, updates, mode, fonts).await);
            #[cfg(target_os = "macos")]
            macos::stop_event_loop();
            #[cfg(not(target_os = "macos"))]
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    outcome.replace(Ok(None))
}
