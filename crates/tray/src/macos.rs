use super::{Language, Service, native::Tray};
use dispatch2::{DispatchQueue, MainThreadBound};
use objc2::{MainThreadMarker, rc::autoreleasepool};
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
use std::{
    cell::RefCell,
    sync::{Arc, OnceLock, Weak},
};

// 队列中尚未执行的唤醒不能持有托盘，退出 run 时在主线程销毁它。
#[derive(Default)]
pub(super) struct Wake(OnceLock<Weak<MainThreadBound<RefCell<Tray>>>>);

impl Wake {
    pub(super) fn stop(&self) {
        self.notify();
    }

    pub(super) fn notify(&self) {
        // 平台服务已释放时不再向停止的主队列追加任务。
        let Some(tray) = self.0.get().filter(|tray| tray.strong_count() != 0) else {
            return;
        };
        let tray = tray.clone();
        DispatchQueue::main().exec_async(move || {
            let Some(tray) = tray.upgrade() else { return };
            let main = MainThreadMarker::new().expect("AppKit requires the main thread");
            let mut tray = tray.get(main).borrow_mut();
            if !tray.process() {
                if let Some(menu) = tray.icon.ns_status_item().and_then(|item| item.menu(main)) {
                    menu.cancelTracking();
                }
                crate::macos::stop_event_loop();
            }
        });
    }
}

pub(super) fn run(service: &Service, language: Language) -> Result<(), String> {
    let main = MainThreadMarker::new().ok_or("AppKit requires the main thread")?;
    autoreleasepool(|_| {
        let app = NSApplication::sharedApplication(main);
        app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
        let tray = Tray::new(service, language)?;
        let tray = Arc::new(MainThreadBound::new(RefCell::new(tray), main));
        let _ = service.wake.0.set(Arc::downgrade(&tray));
        // 注册唤醒之前可能已经收到更新或退出请求。
        service.wake.notify();
        app.run();
        Ok(())
    })
}
