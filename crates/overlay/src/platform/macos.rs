use super::{Screen, desktop::Placements};
use crate::platform::policy::WindowPolicy;
use anyhow::{Context, Result, bail, ensure};
use gpui_kit::gpui::{
    ActivationPolicy, App, Bounds, Pixels, Point, Window, WindowBounds, WindowKind, WindowOptions,
    point, px, size,
};
use objc2::{MainThreadMarker, msg_send};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSEvent, NSEventModifierFlags, NSEventType,
    NSFloatingWindowLevel, NSPanel, NSScreen, NSTitlebarSeparatorStyle, NSView,
    NSWindowAnimationBehavior, NSWindowCollectionBehavior,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, ns_string};
use raw_window_handle::RawWindowHandle;

// GPUI 的 quit 会让 AppKit 直接终止进程，Go 来不及返回显示器列表或托管错误。
// 控制器清理完毕后只停止事件循环，并唤醒正在等下一条事件的 run。
pub(crate) fn stop_event_loop() {
    let main = MainThreadMarker::new().expect("AppKit requires the main thread");
    let app = NSApplication::sharedApplication(main);
    app.stop(None);
    let wake = NSEvent::otherEventWithType_location_modifierFlags_timestamp_windowNumber_context_subtype_data1_data2(
        NSEventType::ApplicationDefined, NSPoint::default(), NSEventModifierFlags::empty(),
        0., 0, None, 0, 0, 0,
    ).expect("cannot create AppKit wake event");
    app.postEvent_atStart(&wake, true);
}

pub(crate) struct Platform {
    main: MainThreadMarker,
    primary_height: f64,
    placements: Placements,
}

impl Platform {
    pub fn new(cx: &mut App, _list_only: bool) -> Result<Self> {
        let main = MainThreadMarker::new().context("AppKit requires the main thread")?;
        let mut platform = Self {
            main,
            primary_height: 0.,
            placements: Placements::new(cx),
        };
        platform.taskbar(cx, false)?;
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

    // GPUI 会重放上一个拖动事件；移动窗口后不能再把旧的窗口内坐标加到新原点上。
    pub fn drag_pointer(&self) -> Point<Pixels> {
        let cursor = NSEvent::mouseLocation();
        point(
            px(cursor.x as f32),
            px((self.primary_height - cursor.y) as f32),
        )
    }

    pub fn options(&mut self, screen: &Screen, policy: WindowPolicy) -> Result<WindowOptions> {
        let mut options = policy.options(screen);
        // PopUp 在构造 NSPanel 时就带 NonactivatingPanel；事后切换样式不能替代它。
        options.kind = WindowKind::PopUp;
        options.show = false;
        options.app_owns_titlebar_drag = true;
        options.window_bounds = Some(WindowBounds::Windowed(policy.frame - screen.bounds.origin));
        Ok(options)
    }

    pub fn apply(
        &mut self,
        window: &mut Window,
        screen: &Screen,
        policy: WindowPolicy,
    ) -> Result<()> {
        let frame = policy.frame;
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
        self.placements
            .schedule(window, screen, policy, move |handle, previous| {
                let RawWindowHandle::AppKit(raw) = handle else {
                    bail!("expected an AppKit overlay window");
                };
                // GPUI 的 AppKit 句柄指向当前窗口的 NSView，所有访问都在主线程。
                let view = unsafe { raw.ns_view.cast::<NSView>().as_ref() };
                let panel = view
                    .window()
                    .and_then(|window| window.downcast::<NSPanel>().ok())
                    .context("cannot access the Cocoa overlay panel")?;
                if previous.is_none() {
                    panel.unregisterDraggedTypes();
                    panel.setBecomesKeyOnlyIfNeeded(true);
                    panel.setFloatingPanel(true);
                    panel.setHidesOnDeactivate(false);
                    panel.setAnimationBehavior(NSWindowAnimationBehavior::None);
                    panel.setHasShadow(false);
                    panel.setTitlebarSeparatorStyle(NSTitlebarSeparatorStyle::None);
                    panel.setExcludedFromWindowsMenu(true);
                    panel.setLevel(NSFloatingWindowLevel);
                    let mut behavior = panel.collectionBehavior();
                    behavior.remove(
                        NSWindowCollectionBehavior::Managed
                            | NSWindowCollectionBehavior::Transient
                            | NSWindowCollectionBehavior::ParticipatesInCycle,
                    );
                    behavior.insert(
                        NSWindowCollectionBehavior::Stationary
                            | NSWindowCollectionBehavior::IgnoresCycle,
                    );
                    panel.setCollectionBehavior(behavior);
                }
                if previous.is_none_or(|old| old.interaction != policy.interaction) {
                    panel.setIgnoresMouseEvents(policy.locked());
                }
                if panel.frame() != rect {
                    panel.setFrame_display(rect, true);
                }
                if !panel.isVisible() {
                    panel.orderFrontRegardless();
                }
                Ok(())
            })
    }

    pub fn taskbar(&mut self, cx: &mut App, visible: bool) -> Result<()> {
        let app = NSApplication::sharedApplication(self.main);
        let (policy, native) = if visible {
            (
                ActivationPolicy::Regular,
                NSApplicationActivationPolicy::Regular,
            )
        } else {
            (
                ActivationPolicy::Accessory,
                NSApplicationActivationPolicy::Accessory,
            )
        };
        if app.activationPolicy() == native {
            return Ok(());
        }
        cx.set_activation_policy(policy);
        ensure!(
            app.activationPolicy() == native,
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
