//! Go 独占句柄的所有权。run 在初始线程执行，stop 唤醒两端；
//! 等 run 返回、所有调用方退出后，destroy 才收回 Box 和平台资源。

use super::Service;

#[unsafe(no_mangle)]
pub extern "C" fn arcana_tray_create() -> Box<Service> {
    Box::default()
}

#[unsafe(no_mangle)]
pub extern "C" fn arcana_tray_run(service: &Service, english: bool) {
    service.run(english);
}

#[unsafe(no_mangle)]
pub extern "C" fn arcana_tray_set(service: &Service, live: i32, lite: bool, enabled: bool) {
    service.set(live, lite, enabled);
}

#[unsafe(no_mangle)]
pub extern "C" fn arcana_tray_probe(service: &Service) {
    service.probe();
}

#[unsafe(no_mangle)]
pub extern "C" fn arcana_tray_next(service: &Service) -> i32 {
    service.next_event()
}

#[unsafe(no_mangle)]
pub extern "C" fn arcana_tray_stop(service: &Service) {
    service.stop();
}

#[unsafe(no_mangle)]
pub extern "C" fn arcana_tray_destroy(_: Box<Service>) {}
