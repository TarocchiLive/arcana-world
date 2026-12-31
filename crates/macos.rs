use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSEvent, NSEventModifierFlags, NSEventType};

// AppKit 的 terminate 会直接结束进程，Go 无法清理直播或返回辅助进程结果。
// 只停止事件循环，并唤醒正在等下一条事件的 run。
pub(crate) fn stop_event_loop() {
    let main = MainThreadMarker::new().expect("AppKit requires the main thread");
    let app = NSApplication::sharedApplication(main);
    app.stop(None);
    let wake = NSEvent::otherEventWithType_location_modifierFlags_timestamp_windowNumber_context_subtype_data1_data2(
        NSEventType::ApplicationDefined, Default::default(), NSEventModifierFlags::empty(),
        0., 0, None, 0, 0, 0,
    ).expect("cannot create AppKit wake event");
    app.postEvent_atStart(&wake, true);
}
