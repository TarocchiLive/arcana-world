use super::{Language, Service, native::Tray};
use std::{
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr::{null, null_mut},
    sync::{Mutex, OnceLock},
};
use windows_sys::Win32::{
    Foundation::WAIT_FAILED,
    System::Threading::{CreateEventW, INFINITE, SetEvent},
    UI::WindowsAndMessaging::{
        DispatchMessageW, MSG, MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, PM_REMOVE,
        PeekMessageW, PostMessageW, QS_ALLINPUT, TranslateMessage, WM_CANCELMODE, WM_QUIT,
    },
};

// 用自动重置事件唤醒消息泵；弹出菜单的嵌套循环可能吞掉线程消息。
#[derive(Default)]
pub(super) struct Wake {
    event: OnceLock<OwnedHandle>,
    window: Mutex<usize>,
}

impl Wake {
    pub(super) fn notify(&self) {
        if let Some(event) = self.event.get() {
            // 句柄由 Service 持有，通知线程退出前不会关闭。
            unsafe { SetEvent(event.as_raw_handle()) };
        }
    }

    pub(super) fn stop(&self) {
        // TrackPopupMenu 内不等待事件，退出时同时打断可能打开的菜单。
        let window = self.window.lock().unwrap();
        if *window != 0 {
            unsafe { PostMessageW(*window as _, WM_CANCELMODE, 0, 0) };
        }
        self.notify();
    }
}

pub(super) fn run(service: &Service, language: Language) -> Result<(), String> {
    let event = unsafe { CreateEventW(null(), 0, 0, null()) };
    if event.is_null() {
        return Err(io::Error::last_os_error().to_string());
    }
    let owner = unsafe { OwnedHandle::from_raw_handle(event) };
    service
        .wake
        .event
        .set(owner)
        .map_err(|_| "Tray already running")?;
    let mut tray = Tray::new(service, language)?;
    *service.wake.window.lock().unwrap() = tray.icon.window_handle() as usize;
    let result = pump(&mut tray, event);
    *service.wake.window.lock().unwrap() = 0;
    result
}

fn pump(tray: &mut Tray, event: std::os::windows::io::RawHandle) -> Result<(), String> {
    while tray.process() {
        // 同时等待 Go 命令和托盘窗口消息，不设轮询定时器。
        unsafe {
            match MsgWaitForMultipleObjectsEx(1, &event, INFINITE, QS_ALLINPUT, MWMO_INPUTAVAILABLE)
            {
                WAIT_FAILED => return Err(io::Error::last_os_error().to_string()),
                // 自动重置事件优先，停止时不再派发可能打开新菜单的鼠标消息。
                0 => continue,
                _ => {}
            }
            let mut msg = MSG::default();
            // 每次只取一条消息，避免持续的鼠标事件饿死停止、探测或菜单更新。
            if PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_QUIT {
                    return Ok(());
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
    Ok(())
}
