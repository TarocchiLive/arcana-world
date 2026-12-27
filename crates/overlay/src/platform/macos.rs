use super::{Screen, desktop::Placements};
use anyhow::{Context, Result, bail, ensure};
use gpui_kit::gpui::{
    App, Bounds, Pixels, Window, WindowBounds, WindowKind, WindowOptions, point, px, size,
};
use objc2::{
    MainThreadMarker, msg_send,
    runtime::{AnyClass, AnyObject, Bool, ClassBuilder, Sel},
    sel,
};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSColor, NSFloatingWindowLevel, NSPanel,
    NSScreen, NSView, NSWindowAnimationBehavior, NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, ns_string};
use raw_window_handle::RawWindowHandle;
use std::ffi::CStr;

pub(crate) struct Platform {
    main: MainThreadMarker,
    primary_height: f64,
    placements: Placements,
}

impl Platform {
    pub fn new(cx: &mut App, list_only: bool) -> Result<Self> {
        let main = MainThreadMarker::new().context("AppKit requires the main thread")?;
        let mut platform = Self {
            main,
            primary_height: 0.,
            placements: Placements::new(cx),
        };
        platform.taskbar(false)?;
        if !list_only {
            let delegate = NSApplication::sharedApplication(main)
                .delegate()
                .context("missing GPUI application delegate")?;
            customize(
                (*delegate).as_ref(),
                c"ArcanaOverlayDelegate",
                delegate_methods,
            )?;
        }
        Ok(platform)
    }

    pub fn screens(&mut self, cx: &App) -> Result<Vec<Screen>> {
        let screens = NSScreen::screens(self.main);
        let Some(primary) = screens.firstObject() else {
            return Ok(Vec::new());
        };
        // AppKit 原点在主屏左下角，配置原点在主屏左上角；两者均使用逻辑点。
        self.primary_height = primary.frame().size.height;
        let displays = cx.displays();
        let mut result = Vec::with_capacity(displays.len());
        for (index, screen) in screens.iter().enumerate() {
            let number = screen
                .deviceDescription()
                .objectForKey(ns_string!("NSScreenNumber"))
                .context("NSScreen has no display number")?;
            // NSScreenNumber 的值是包含 CGDirectDisplayID 的 NSNumber。
            let native_id: u32 = unsafe { msg_send![&*number, unsignedIntValue] };
            let Some(display) = displays
                .iter()
                .find(|d| u64::from(d.id()) == u64::from(native_id))
            else {
                // 热插拔时 AppKit 与 CoreGraphics 可能还未同时更新，只使用两端均可见的屏幕。
                continue;
            };
            let rect = screen.frame();
            let top = self.primary_height - rect.origin.y - rect.size.height;
            result.push(Screen {
                // GPUI 取自 CGDisplayCreateUUIDFromDisplayID；沿用 CFUUIDCreateString 的大写格式。
                id: format!("{:X}", display.uuid()?.hyphenated()),
                name: screen.localizedName().to_string(),
                display_id: display.id(),
                bounds: Bounds::new(
                    point(px(rect.origin.x as f32), px(top as f32)),
                    size(px(rect.size.width as f32), px(rect.size.height as f32)),
                ),
                primary: index == 0,
                native_id,
                scale: screen.backingScaleFactor() as f32,
            });
        }
        Ok(result)
    }

    pub fn options(
        &mut self,
        screen: &Screen,
        frame: Bounds<Pixels>,
        mut options: WindowOptions,
    ) -> Result<WindowOptions> {
        // PopUp 在构造 NSPanel 时就带 NonactivatingPanel；事后切换样式不能替代它。
        options.kind = WindowKind::PopUp;
        options.show = false;
        options.app_owns_titlebar_drag = true;
        options.window_bounds = Some(WindowBounds::Windowed(frame - screen.bounds.origin));
        Ok(options)
    }

    pub fn apply(
        &mut self,
        window: &mut Window,
        screen: &Screen,
        frame: Bounds<Pixels>,
        locked: bool,
        _taskbar: bool,
    ) -> Result<()> {
        let rect = NSRect::new(
            NSPoint::new(
                f64::from(frame.origin.x.as_f32()),
                self.primary_height - f64::from(frame.bottom().as_f32()),
            ),
            NSSize::new(
                f64::from(frame.size.width.as_f32()),
                f64::from(frame.size.height.as_f32()),
            ),
        );
        self.placements.schedule(window, screen, move |handle| {
            let RawWindowHandle::AppKit(raw) = handle else {
                bail!("expected an AppKit overlay window");
            };
            // GPUI 的 AppKit 句柄指向当前窗口的 NSView，所有访问都在主线程。
            let view = unsafe { raw.ns_view.cast::<NSView>().as_ref() };
            let panel = view
                .window()
                .and_then(|window| window.downcast::<NSPanel>().ok())
                .context("cannot access the Cocoa overlay panel")?;
            if !panel.isVisible() {
                customize(&panel, c"ArcanaOverlayPanel", panel_methods)?;
                panel.setStyleMask(NSWindowStyleMask::NonactivatingPanel);
                panel.setBecomesKeyOnlyIfNeeded(true);
                panel.setFloatingPanel(true);
                panel.setHidesOnDeactivate(false);
                panel.setAnimationBehavior(NSWindowAnimationBehavior::None);
                panel.setOpaque(false);
                panel.setBackgroundColor(Some(&NSColor::clearColor()));
                panel.setHasShadow(false);
                panel.setLevel(NSFloatingWindowLevel);
                panel.setCollectionBehavior(
                    NSWindowCollectionBehavior::CanJoinAllSpaces
                        | NSWindowCollectionBehavior::FullScreenAuxiliary
                        | NSWindowCollectionBehavior::Stationary
                        | NSWindowCollectionBehavior::IgnoresCycle,
                );
            }
            panel.setIgnoresMouseEvents(locked);
            if panel.frame() != rect {
                panel.setFrame_display(rect, true);
            }
            if !panel.isVisible() {
                panel.orderFrontRegardless();
            }
            Ok(())
        })
    }

    pub fn taskbar(&mut self, visible: bool) -> Result<()> {
        let app = NSApplication::sharedApplication(self.main);
        let policy = if visible {
            NSApplicationActivationPolicy::Regular
        } else {
            NSApplicationActivationPolicy::Accessory
        };
        ensure!(
            app.activationPolicy() == policy || app.setActivationPolicy(policy),
            "macOS refused the requested Dock activation policy"
        );
        Ok(())
    }

    pub fn remove(&mut self, screen: &Screen) -> Result<()> {
        self.placements.remove(screen)
    }

    pub fn ready(&mut self) -> Result<bool> {
        self.placements.ready()
    }
}

// 只派生浮层自身的对象，不替换 GPUI 的代理、事件转发、显示器通知及析构逻辑。
fn customize(object: &AnyObject, name: &CStr, methods: fn(&mut ClassBuilder)) -> Result<()> {
    let base = object.class();
    let class = match AnyClass::get(name) {
        Some(class) if class == base => return Ok(()),
        Some(class) => class,
        None => {
            let mut class =
                ClassBuilder::new(name, base).context("cannot create Cocoa overlay class")?;
            methods(&mut class);
            class.register()
        }
    };
    ensure!(
        class.superclass() == Some(base) && class.instance_size() == base.instance_size(),
        "incompatible Cocoa overlay class"
    );
    // 主线程独占，派生类不增加实例字段，方法签名与原选择器完全一致。
    unsafe { AnyObject::set_class(object, class) };
    Ok(())
}

fn panel_methods(class: &mut ClassBuilder) {
    // GPUI 的面板默认允许成为主窗口和键盘焦点窗口，辅助浮层两者都不需要。
    extern "C" fn no(_: &AnyObject, _: Sel) -> Bool {
        Bool::NO
    }
    unsafe {
        class.add_method(
            sel!(canBecomeKeyWindow),
            no as extern "C" fn(_, Sel) -> Bool,
        );
        class.add_method(
            sel!(canBecomeMainWindow),
            no as extern "C" fn(_, Sel) -> Bool,
        );
    }
}

fn delegate_methods(class: &mut ClassBuilder) {
    extern "C-unwind" fn no(_: &AnyObject, _: Sel, _: *mut AnyObject) -> Bool {
        Bool::NO
    }
    extern "C-unwind" fn no_reopen(_: &AnyObject, _: Sel, _: *mut AnyObject, _: Bool) -> Bool {
        Bool::NO
    }
    // 点击 Dock 项不应走 AppKit 的空文档或重开激活流程。
    unsafe {
        let no = no as extern "C-unwind" fn(_, Sel, *mut AnyObject) -> Bool;
        class.add_method(sel!(applicationShouldOpenUntitledFile:), no);
        class.add_method(sel!(applicationOpenUntitledFile:), no);
        class.add_method(
            sel!(applicationShouldHandleReopen:hasVisibleWindows:),
            no_reopen as extern "C-unwind" fn(_, Sel, *mut AnyObject, Bool) -> Bool,
        );
    }
}
