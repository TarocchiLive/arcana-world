//! 辅助进程只启动一次 GPUI。Go 使用同步入口运行事件循环，其他线程仅投递完整快照。
mod avatar;
mod capture;
mod config;
mod controller;
mod drawing;
mod layout;
mod panel;
mod platform;

use anyhow::{Result, anyhow};
use async_channel::{Receiver, Sender};
use config::Config;
use gpui_kit::gpui::{self, Application, QuitMode};
use std::{
    cell::Cell,
    ffi::{CString, c_char},
    panic::catch_unwind,
    ptr,
    rc::Rc,
    slice,
};

type Update = Result<Config>;

pub struct Overlay {
    tx: Sender<Update>,
    rx: Receiver<Update>,
}

unsafe extern "C" {
    fn arcana_overlay_ready(handle: usize);
}

#[unsafe(no_mangle)]
pub extern "C" fn arcana_overlay_create() -> Box<Overlay> {
    let (tx, rx) = async_channel::bounded(1);
    Box::new(Overlay { tx, rx })
}

#[unsafe(no_mangle)]
pub extern "C" fn arcana_overlay_destroy(_: Box<Overlay>) {}

#[unsafe(no_mangle)]
pub extern "C" fn arcana_overlay_stop(host: &Overlay) {
    host.tx.close();
}

/// # Safety
/// data 在调用期间包含 len 个可读字节；解码只借用本次调用的内存。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn arcana_overlay_update(host: &Overlay, data: *const u8, len: usize) {
    let cfg = serde_json::from_slice(unsafe { slice::from_raw_parts(data, len) });
    // 窗口系统繁忙时只保留最新完整快照，不能阻塞取消协程。
    let _ = host.tx.force_send(cfg.map_err(Into::into));
}

/// # Safety
/// 调用者持有 host 及 len 个有效输入字节，handle 是整个事件循环期间有效的 cgo 句柄。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn arcana_overlay_run(
    host: &Overlay,
    data: *const u8,
    len: usize,
    handle: usize,
    list: bool,
    failed: &mut bool,
) -> *mut c_char {
    let result = catch_unwind(|| {
        let cfg = serde_json::from_slice(unsafe { slice::from_raw_parts(data, len) })?;
        run(cfg, host.rx.clone(), list, move || unsafe {
            arcana_overlay_ready(handle)
        })
    })
    .unwrap_or_else(|_| Err(anyhow!("GPUI initialization failed")));
    *failed = result.is_err();
    let value = match result {
        Ok(None) => return ptr::null_mut(),
        Ok(Some(data)) => data,
        Err(err) => format!("Elegant overlay: {err:#}").replace('\0', " "),
    };
    CString::new(value).unwrap().into_raw()
}

/// # Safety
/// value 是本模块返回的字符串，调用者仅释放一次。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn arcana_overlay_free(value: *mut c_char) {
    if !value.is_null() {
        drop(unsafe { CString::from_raw(value) });
    }
}

fn run(
    cfg: Config,
    updates: Receiver<Update>,
    list: bool,
    ready: impl FnOnce() + 'static,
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
            result.set(controller::run(cx, cfg, updates, list, ready, fonts).await);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    outcome.replace(Ok(None))
}
