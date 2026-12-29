//! 托盘属于常驻宿主。平台菜单只在事件循环内访问，Go 不需要等待菜单刷新。

mod ffi;
#[cfg(target_os = "macos")]
#[path = "../../macos.rs"]
mod macos;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod native;
#[cfg(target_os = "linux")]
#[path = "linux.rs"]
mod platform;
#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod platform;
#[cfg(target_os = "windows")]
#[path = "windows.rs"]
mod platform;

use std::sync::{Arc, Condvar, Mutex};

fn tray_icon() -> Result<(Vec<u8>, u32, u32), String> {
    #[cfg(target_os = "macos")]
    let bytes = include_bytes!("../../icons/WTemplate@2x.png");
    #[cfg(not(target_os = "macos"))]
    let bytes = include_bytes!("../../icons/tray.png");
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .map_err(|err| err.to_string())?;
    let mut data = vec![
        0;
        reader
            .output_buffer_size()
            .ok_or("invalid tray icon size")?
    ];
    let info = reader
        .next_frame(&mut data)
        .map_err(|err| err.to_string())?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return Err("expected an RGBA8 tray icon".into());
    }
    Ok((data, info.width, info.height))
}

#[derive(Clone, Copy)]
struct Language(bool);

impl Language {
    fn tr(self, zh: &'static str, en: &'static str) -> &'static str {
        if self.0 { en } else { zh }
    }

    fn status(self, live: Option<bool>) -> &'static str {
        match live {
            Some(true) => self.tr("直播中", "LIVE"),
            Some(false) => self.tr("未开播", "Off air"),
            None => self.tr("直播状态未知", "Live status unknown"),
        }
    }

    fn action(self, lite: bool) -> &'static str {
        if lite {
            self.tr("恢复主窗口", "Restore Main Window")
        } else {
            self.tr("进入轻量模式", "Enter Lite Mode")
        }
    }

    fn quit(self) -> &'static str {
        self.tr("退出 Arcana World", "Quit Arcana World")
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct MenuState {
    live: Option<bool>,
    lite: bool,
    enabled: bool,
}

#[derive(Default)]
struct Commands {
    menu: Option<MenuState>,
    probe: bool,
}

impl Commands {
    fn empty(&self) -> bool {
        self.menu.is_none() && !self.probe
    }
}

#[derive(Clone, Copy)]
enum TrayEvent {
    Enter,
    Restore,
    Quit,
    Availability(bool),
}

// 菜单切换是目标状态，探测结果只保留最新值。退出优先且不与这两者争抢容量。
#[derive(Default)]
struct Events {
    switch: Option<TrayEvent>,
    availability: Option<bool>,
    quit: bool,
}

// 两端都只有一个消费者。None 表示永久关闭，不能被迟到的回调重新打开。
struct Mailbox<T> {
    pending: Mutex<Option<T>>,
    ready: Condvar,
}

impl<T: Default> Default for Mailbox<T> {
    fn default() -> Self {
        Self {
            pending: Mutex::new(Some(T::default())),
            ready: Condvar::new(),
        }
    }
}

impl<T> Mailbox<T> {
    fn close(&self) -> bool {
        let closed = self.pending.lock().unwrap().take().is_some();
        if closed {
            self.ready.notify_one();
        }
        closed
    }
}

impl Mailbox<Events> {
    fn send(&self, event: TrayEvent) {
        let mut guard = self.pending.lock().unwrap();
        let Some(events) = guard.as_mut() else { return };
        match event {
            TrayEvent::Availability(value) => events.availability = Some(value),
            TrayEvent::Quit => {
                events.quit = true;
                events.switch = None;
            }
            TrayEvent::Enter | TrayEvent::Restore => {
                if !events.quit {
                    events.switch = Some(event);
                }
            }
        }
        self.ready.notify_one();
    }

    fn next(&self) -> Option<TrayEvent> {
        let mut guard = self.pending.lock().unwrap();
        loop {
            let events = guard.as_mut()?;
            if std::mem::take(&mut events.quit) {
                return Some(TrayEvent::Quit);
            }
            if let Some(value) = events.availability.take() {
                return Some(TrayEvent::Availability(value));
            }
            if let Some(event) = events.switch.take() {
                return Some(event);
            }
            guard = self.ready.wait(guard).unwrap();
        }
    }
}

impl Mailbox<Commands> {
    fn take(&self) -> Option<Commands> {
        self.pending.lock().unwrap().as_mut().map(std::mem::take)
    }

    fn wait(&self) -> Option<Commands> {
        self.ready
            .wait_while(self.pending.lock().unwrap(), |pending| {
                pending.as_ref().is_some_and(Commands::empty)
            })
            .unwrap()
            .as_mut()
            .map(std::mem::take)
    }
}

#[derive(Default)]
pub struct Service {
    commands: Arc<Mailbox<Commands>>,
    events: Arc<Mailbox<Events>>,
    wake: platform::Wake,
}

impl Service {
    fn run(&self, english: bool) {
        if self.commands.pending.lock().unwrap().is_none() {
            return;
        }
        if let Err(err) = platform::run(self, Language(english)) {
            eprintln!("Arcana World: {err}");
        }
        // 平台服务失效不能结束后台会话；释放平台资源后仍应答轻量模式探测。
        self.events.send(TrayEvent::Availability(false));
        while let Some(commands) = self.commands.wait() {
            if commands.probe {
                self.events.send(TrayEvent::Availability(false));
            }
        }
    }

    fn update(&self, edit: impl FnOnce(&mut Commands)) {
        let mut guard = self.commands.pending.lock().unwrap();
        let Some(commands) = guard.as_mut() else {
            return;
        };
        let wake = commands.empty();
        edit(commands);
        drop(guard);
        // 只在空转非空时通知，避免系统主队列反过来变成无界缓冲区。
        if wake {
            self.commands.ready.notify_one();
            self.wake.notify();
        }
    }

    fn set(&self, live: i32, lite: bool, enabled: bool) {
        self.update(|commands| {
            commands.menu = Some(MenuState {
                live: match live {
                    0 => Some(false),
                    1 => Some(true),
                    _ => None,
                },
                lite,
                enabled,
            });
        });
    }

    fn probe(&self) {
        self.update(|commands| commands.probe = true);
    }

    fn next_event(&self) -> i32 {
        match self.events.next() {
            None => 0,
            Some(TrayEvent::Enter) => 1,
            Some(TrayEvent::Restore) => 2,
            Some(TrayEvent::Quit) => 3,
            Some(TrayEvent::Availability(true)) => 4,
            Some(TrayEvent::Availability(false)) => 5,
        }
    }

    fn stop(&self) {
        self.events.close();
        if self.commands.close() {
            self.wake.stop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quit_supersedes_switch_without_losing_host_failure() {
        let service = Service::default();
        service.events.send(TrayEvent::Availability(true));
        service.events.send(TrayEvent::Enter);
        service.events.send(TrayEvent::Quit);
        service.events.send(TrayEvent::Availability(false));
        service.events.send(TrayEvent::Restore);
        assert_eq!(service.next_event(), 3);
        assert_eq!(service.next_event(), 5);
        service.stop();
        service.events.send(TrayEvent::Quit);
        assert_eq!(service.next_event(), 0);
    }
}
