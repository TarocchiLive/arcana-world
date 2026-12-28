use gpui_kit::gpui::{Bounds, DisplayId, Pixels};

#[cfg(any(target_os = "windows", target_os = "macos"))]
mod desktop;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
pub(crate) mod policy;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "linux")]
pub(crate) use linux::Platform;
#[cfg(target_os = "macos")]
pub(crate) use macos::{Platform, stop_event_loop};
#[cfg(target_os = "windows")]
pub(crate) use windows::{Platform, dpi_context};

pub(crate) fn requires_reopen(geometry: bool, lock_changed: bool) -> bool {
    cfg!(target_os = "linux") && (geometry || lock_changed)
}

// 稳定 ID 用于配置；GPUI 的显示器编号仅在当前连接中有效。
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Screen {
    pub id: String,
    pub name: String,
    pub display_id: DisplayId,
    pub bounds: Bounds<Pixels>,
    pub primary: bool,
    pub native_id: u32,
    pub scale: f32,
}
