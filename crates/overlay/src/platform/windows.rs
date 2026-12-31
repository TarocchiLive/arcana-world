use super::{Screen, desktop::Placements};
use crate::platform::policy::WindowPolicy;
use anyhow::{Context, Result, bail, ensure};
use gpui_kit::gpui::{App, Bounds, DevicePixels, Window, WindowKind, WindowOptions};
use raw_window_handle::RawWindowHandle;
use std::{io, ptr};
use windows_sys::Win32::{
    Devices::Display::{
        DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
        DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO,
        DISPLAYCONFIG_SOURCE_DEVICE_NAME, DISPLAYCONFIG_TARGET_DEVICE_NAME,
        DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes, QDC_ONLY_ACTIVE_PATHS,
        QueryDisplayConfig,
    },
    Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS, GetLastError, HWND, SetLastError},
    Graphics::Gdi::{DISPLAY_DEVICEW, EnumDisplayDevicesW, GetMonitorInfoW, MONITORINFOEXW},
    UI::{
        HiDpi::{
            DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor,
            MDT_EFFECTIVE_DPI, SetThreadDpiAwarenessContext,
        },
        Input::KeyboardAndMouse::{GetCapture, ReleaseCapture},
        WindowsAndMessaging::{
            EDD_GET_DEVICE_INTERFACE_NAME, GWL_EXSTYLE, GWL_STYLE, GetWindowLongW, HWND_TOPMOST,
            IsWindowVisible, LWA_ALPHA, MONITORINFOF_PRIMARY, SW_HIDE, SWP_FRAMECHANGED,
            SWP_NOACTIVATE, SWP_SHOWWINDOW, SetLayeredWindowAttributes, SetWindowLongW,
            SetWindowPos, ShowWindow, USER_DEFAULT_SCREEN_DPI, WINDOW_LONG_PTR_INDEX, WS_CAPTION,
            WS_EX_APPWINDOW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP,
            WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_EX_WINDOWEDGE, WS_POPUP,
        },
    },
};

// GPUI 在构造时就创建消息窗口。仅设置辅助进程的 UI 线程，避免影响其他线程。
pub(crate) struct DpiContext(DPI_AWARENESS_CONTEXT);

pub(crate) fn dpi_context() -> Result<DpiContext> {
    let previous =
        unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    if previous.is_null() {
        return Err(io::Error::last_os_error()).context("SetThreadDpiAwarenessContext");
    }
    Ok(DpiContext(previous))
}

impl Drop for DpiContext {
    fn drop(&mut self) {
        unsafe { SetThreadDpiAwarenessContext(self.0) };
    }
}

pub(crate) struct Platform {
    placements: Placements,
}

impl Platform {
    pub fn new(cx: &mut App, _list_only: bool) -> Result<Self> {
        Ok(Self {
            placements: Placements::new(cx),
        })
    }

    pub fn screens(&mut self, cx: &App) -> Result<Vec<Screen>> {
        let names = friendly_names();
        // GPUI 的 Windows 后端按 EnumDisplayMonitors 顺序返回，DisplayId 即 HMONITOR。
        let displays = cx.displays();
        let mut screens = Vec::with_capacity(displays.len());
        for (index, display) in displays.iter().enumerate() {
            let display_id = display.id();
            let handle = u64::from(display_id) as _;
            let info = monitor_info(display_id)?;
            let mut device = DISPLAY_DEVICEW {
                cb: size_of::<DISPLAY_DEVICEW>() as u32,
                ..Default::default()
            };
            // 配置持久化的是监视器接口路径，不是可能随重连重排的 GDI 名称或序号。
            let found = unsafe {
                EnumDisplayDevicesW(
                    info.szDevice.as_ptr(),
                    0,
                    &mut device,
                    EDD_GET_DEVICE_INTERFACE_NAME,
                )
            };
            ensure!(
                found != 0 && device.DeviceID[0] != 0,
                "Windows monitor has no device interface ID"
            );
            let (mut x, mut y) = (0, 0);
            let status = unsafe { GetDpiForMonitor(handle, MDT_EFFECTIVE_DPI, &mut x, &mut y) };
            ensure!(status >= 0, "GetDpiForMonitor failed ({status:#x})");
            let name = names
                .iter()
                .find(|(source, _)| *source == info.szDevice)
                .map_or_else(|| wide(&info.szDevice), |(_, name)| name.clone());
            screens.push(Screen {
                id: wide(&device.DeviceID),
                name,
                display_id,
                bounds: display.bounds(),
                primary: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
                native_id: index as u32 + 1,
                scale: x as f32 / USER_DEFAULT_SCREEN_DPI as f32,
            });
        }
        // 同型号屏幕按枚举顺序从 1 编号，保持已有 output 名称的语义。
        for index in (0..screens.len()).rev() {
            let (previous, current) = screens.split_at_mut(index);
            let name = &mut current[0].name;
            let mut matches = previous.iter_mut().filter(|screen| screen.name == *name);
            if let Some(first) = matches.next() {
                let number = 2 + matches.count();
                if number == 2 {
                    first.name.push_str(" (1)");
                }
                name.push_str(&format!(" ({number})"));
            }
        }
        Ok(screens)
    }

    pub fn options(&mut self, screen: &Screen, policy: WindowPolicy) -> Result<WindowOptions> {
        let mut options = policy.options(screen);
        // 在显示前先配置窗口，避免短暂出现标题栏、任务栏按钮或截获鼠标。
        options.kind = WindowKind::PopUp;
        options.show = false;
        Ok(options)
    }

    pub fn apply(
        &mut self,
        window: &mut Window,
        screen: &Screen,
        policy: WindowPolicy,
    ) -> Result<()> {
        // 与 GPUI 的 WindowsDisplay 一致，包含负原点的全局坐标也按目标屏 DPI 换算。
        let mut rect = policy.frame.to_device_pixels(screen.scale);
        let monitor = screen.bounds.to_device_pixels(screen.scale);
        rect.origin.x = rect.origin.x.min(monitor.right() - rect.size.width);
        rect.origin.y = rect.origin.y.min(monitor.bottom() - rect.size.height);
        self.placements
            .schedule(window, screen, policy, move |handle, previous| {
                let RawWindowHandle::Win32(raw) = handle else {
                    bail!("expected a Win32 overlay window");
                };
                configure(raw.hwnd.get() as HWND, rect, policy, previous)
            })
    }

    pub fn remove(&mut self, screen: &Screen) -> Result<()> {
        self.placements.remove(screen)
    }

    pub fn taskbar(&mut self, _cx: &mut App, _visible: bool) -> Result<()> {
        // Windows 的任务栏样式属于各个 HWND，没有进程级开关。
        self.placements.check()
    }

    pub fn ready(&mut self) -> Result<bool> {
        self.placements.ready()
    }
}

impl Screen {
    pub(crate) fn matches_output(&self, output: &str) -> bool {
        self.name == output
            || monitor_info(self.display_id)
                .is_ok_and(|info| wide(&info.szDevice).eq_ignore_ascii_case(output))
    }
}

fn wide(text: &[u16]) -> String {
    String::from_utf16_lossy(text.split(|&c| c == 0).next().unwrap_or_default())
}

fn monitor_info(display_id: gpui_kit::gpui::DisplayId) -> Result<MONITORINFOEXW> {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    // 首字段为 MONITORINFO，cbSize 告知系统同时填充后面的设备名。
    if unsafe { GetMonitorInfoW(u64::from(display_id) as _, (&raw mut info).cast()) } == 0 {
        return Err(io::Error::last_os_error()).context("GetMonitorInfoW");
    }
    Ok(info)
}

// 镜像模式中一个 GDI 源可能映射到多台显示器。远程桌面等不提供 CCD 信息时，
// 显示名称回退到 GDI 名称，设备标识仍由 EnumDisplayDevicesW 决定。
fn friendly_names() -> Vec<([u16; 32], String)> {
    let mut names: Vec<([u16; 32], String)> = Vec::new();
    let (mut paths, mut modes) = (Vec::new(), Vec::new());
    loop {
        let (mut count, mut mode_count) = (0, 0);
        let status = unsafe {
            GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut count, &mut mode_count)
        };
        if status != ERROR_SUCCESS || count == 0 {
            return names;
        }
        paths.resize(count as usize, DISPLAYCONFIG_PATH_INFO::default());
        modes.resize(mode_count as usize, DISPLAYCONFIG_MODE_INFO::default());
        let status = unsafe {
            QueryDisplayConfig(
                QDC_ONLY_ACTIVE_PATHS,
                &mut count,
                paths.as_mut_ptr(),
                &mut mode_count,
                modes.as_mut_ptr(),
                ptr::null_mut(),
            )
        };
        match status {
            // 两次查询之间发生热插拔，需要按新拓扑重新取长度。
            ERROR_INSUFFICIENT_BUFFER => continue,
            ERROR_SUCCESS => paths.truncate(count as usize),
            _ => return names,
        }
        break;
    }
    for path in paths {
        let mut source = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
            header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                size: size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
                adapterId: path.sourceInfo.adapterId,
                id: path.sourceInfo.id,
            },
            ..Default::default()
        };
        let mut target = DISPLAYCONFIG_TARGET_DEVICE_NAME {
            header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
                size: size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
                adapterId: path.targetInfo.adapterId,
                id: path.targetInfo.id,
            },
            ..Default::default()
        };
        if unsafe { DisplayConfigGetDeviceInfo((&raw mut source).cast()) } != 0
            || unsafe { DisplayConfigGetDeviceInfo((&raw mut target).cast()) } != 0
            || target.monitorFriendlyDeviceName[0] == 0
        {
            continue;
        }
        let name = wide(&target.monitorFriendlyDeviceName);
        if let Some((_, group)) = names
            .iter_mut()
            .find(|(key, _)| *key == source.viewGdiDeviceName)
        {
            group.push('|');
            group.push_str(&name);
        } else {
            names.push((source.viewGdiDeviceName, name));
        }
    }
    names
}

// 样式字段始终为 32 位。返回零也可能是有效样式，必须结合线程错误码判断。
fn read_style(hwnd: HWND, index: WINDOW_LONG_PTR_INDEX) -> Result<u32> {
    unsafe { SetLastError(ERROR_SUCCESS) };
    let style = unsafe { GetWindowLongW(hwnd, index) };
    if style == 0 && unsafe { GetLastError() } != ERROR_SUCCESS {
        return Err(io::Error::last_os_error()).context("GetWindowLongW");
    }
    Ok(style as u32)
}

fn set_style(hwnd: HWND, index: WINDOW_LONG_PTR_INDEX, value: u32) -> Result<()> {
    unsafe { SetLastError(ERROR_SUCCESS) };
    if unsafe { SetWindowLongW(hwnd, index, value as i32) } == 0
        && unsafe { GetLastError() } != ERROR_SUCCESS
    {
        return Err(io::Error::last_os_error()).context("SetWindowLongW");
    }
    Ok(())
}

fn configure(
    hwnd: HWND,
    rect: Bounds<DevicePixels>,
    policy: WindowPolicy,
    previous_policy: Option<WindowPolicy>,
) -> Result<()> {
    let mut flags = SWP_NOACTIVATE | SWP_SHOWWINDOW;
    if previous_policy.is_none_or(|old| {
        old.interaction != policy.interaction || old.show_in_taskbar != policy.show_in_taskbar
    }) {
        let locked = policy.locked();
        let style = read_style(hwnd, GWL_STYLE)?;
        let popup = (style | WS_POPUP) & !WS_CAPTION;
        let previous = read_style(hwnd, GWL_EXSTYLE)?;
        ensure!(
            previous & WS_EX_NOREDIRECTIONBITMAP != 0,
            "transparent overlay requires GPUI DirectComposition"
        );
        let mut extended = (previous | WS_EX_NOACTIVATE) & !WS_EX_WINDOWEDGE;
        if policy.show_in_taskbar {
            extended = (extended | WS_EX_APPWINDOW) & !WS_EX_TOOLWINDOW;
        } else {
            extended = (extended | WS_EX_TOOLWINDOW) & !WS_EX_APPWINDOW;
        }
        if locked {
            // 分层窗口的透明命中测试可穿透到其他进程；普通 HTTRANSPARENT 只遍历同线程窗口。
            extended |= WS_EX_LAYERED | WS_EX_TRANSPARENT;
            if unsafe { GetCapture() } == hwnd && unsafe { ReleaseCapture() } == 0 {
                return Err(io::Error::last_os_error()).context("ReleaseCapture");
            }
        } else {
            extended &= !(WS_EX_LAYERED | WS_EX_TRANSPARENT);
        }
        // Shell 只在窗口重新显示时重新判断任务栏归属。隐藏不销毁 GPUI 的合成表面。
        let shell_changed = (previous ^ extended) & (WS_EX_APPWINDOW | WS_EX_TOOLWINDOW) != 0;
        if shell_changed && unsafe { IsWindowVisible(hwnd) } != 0 {
            unsafe { ShowWindow(hwnd, SW_HIDE) };
        }
        if style != popup {
            set_style(hwnd, GWL_STYLE, popup)?;
        }
        if previous != extended {
            set_style(hwnd, GWL_EXSTYLE, extended)?;
            // 初始化分层窗口的整体透明度；每像素预乘 alpha 仍由 GPUI 的交换链提供。
            if locked && unsafe { SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA) } == 0 {
                return Err(io::Error::last_os_error()).context("SetLayeredWindowAttributes");
            }
        }
        if style != popup || previous != extended {
            flags |= SWP_FRAMECHANGED;
        }
    }
    let placed = unsafe {
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            rect.origin.x.0,
            rect.origin.y.0,
            rect.size.width.0,
            rect.size.height.0,
            flags,
        )
    };
    if placed == 0 {
        return Err(io::Error::last_os_error()).context("SetWindowPos(HWND_TOPMOST)");
    }
    Ok(())
}
