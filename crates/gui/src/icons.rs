#[cfg(target_os = "linux")]
use image::{ImageFormat, RgbaImage};

pub(super) const APP_ID: &str = "org.tarocchilive.arcana-world";

#[cfg(target_os = "linux")]
pub(super) fn window_icon(cx: &gpui_kit::App) -> Option<std::sync::Arc<RgbaImage>> {
    // Wayland 由桌面按 app_id 查找已安装的图标，只有 X11 读取窗口像素。
    if cx.compositor_name() != "X11" {
        return None;
    }
    image::load_from_memory_with_format(
        include_bytes!("../../icons/arcana-world.png"),
        ImageFormat::Png,
    )
    .map(|image| image.into_rgba8())
    .inspect_err(|err| eprintln!("Arcana World: {err}"))
    .ok()
    .map(std::sync::Arc::new)
}

#[cfg(target_os = "macos")]
pub(super) fn set_dock_icon() {
    use objc2::{AllocAnyThread, MainThreadMarker};
    use objc2_app_kit::{NSApplication, NSImage};
    use objc2_foundation::NSData;

    let main = MainThreadMarker::new().expect("AppKit requires the main thread");
    let bytes = include_bytes!("../../icons/W-Dark.icns");
    // 内嵌资源在进程退出前始终有效，NSData 只读且不负责释放。
    let data = unsafe {
        NSData::dataWithBytesNoCopy_length_freeWhenDone(
            std::ptr::NonNull::from(bytes).cast(),
            bytes.len(),
            false,
        )
    };
    if let Some(icon) = NSImage::initWithData(NSImage::alloc(), &data) {
        let app = NSApplication::sharedApplication(main);
        unsafe { app.setApplicationIconImage(Some(&icon)) };
    } else {
        eprintln!("Arcana World: invalid Dock icon");
    }
}
