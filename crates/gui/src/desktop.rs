use crate::{
    Action, Client, Page, Quit, Shell,
    activity::Activity,
    preferences::UpdateInfo,
    tr,
    tray::{self, MenuState, Tray, TrayEvent},
};
use arcana_bridge::{Outputs, OverlayOffset, Reply, Request, SubmitError};
use gpui_kit::{component::WindowExt, *};
use std::{cell::RefCell, mem, rc::Rc, time::Duration};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Starting,
    Normal,
    Releasing,
    Removing(WindowId),
    Lite,
    Restoring,
}

pub(crate) struct Desktop {
    client: Client,
    main: Option<(AnyWindowHandle, WeakEntity<Shell>)>,
    pub(crate) generation: u64,
    live: Option<bool>,
    pub(crate) controlled_live: bool,
    mode: Mode,
    opening: bool,
    quitting: bool,
    quit_after_restore: bool,
    launch_error: Rc<RefCell<Option<String>>>,
    tray: Option<Tray>,
    available: bool,
    menu: MenuState,
    retry: Option<Task<()>>,
    #[cfg(not(target_os = "linux"))]
    monitor: Option<Task<()>>,
    activity: Activity,
    update: UpdateInfo,
    unlock: Option<(u64, Outputs)>,
    offset: Option<OverlayOffset>,
    saving: Option<u64>,
    restore_after_save: bool,
}

impl Global for Desktop {}

impl Desktop {
    pub(crate) fn start(client: Client, launch_error: Rc<RefCell<Option<String>>>, cx: &mut App) {
        let events = client.events();
        cx.set_global(Self {
            client,
            main: None,
            generation: 0,
            live: None,
            controlled_live: false,
            mode: Mode::Starting,
            opening: false,
            quitting: false,
            quit_after_restore: false,
            launch_error,
            tray: None,
            available: false,
            menu: MenuState {
                live: None,
                lite: false,
                enabled: false,
            },
            retry: None,
            #[cfg(not(target_os = "linux"))]
            monitor: None,
            activity: Activity::default(),
            update: UpdateInfo::default(),
            unlock: None,
            offset: None,
            saving: None,
            restore_after_save: false,
        });
        cx.on_action(|_: &Quit, cx| cx.defer(Self::request_quit));
        cx.on_app_quit(|cx| {
            let desktop = cx.global_mut::<Self>();
            desktop.quitting = true;
            desktop.retry = None;
            #[cfg(not(target_os = "linux"))]
            {
                desktop.monitor = None;
            }
            desktop.tray = None;
            desktop.client.close();
            std::future::ready(())
        })
        .detach();
        cx.on_window_closed(Self::closed).detach();
        // 回执队列有界，主窗口销毁后也必须继续接收。
        cx.spawn(async move |cx| {
            while let Ok(reply) = events.recv().await {
                cx.update(|cx| Self::receive(*reply, cx));
            }
            cx.update(Self::quit);
        })
        .detach();
        Self::open(cx);
    }

    fn open(cx: &mut App) {
        let desktop = cx.global_mut::<Self>();
        if desktop.opening || desktop.quitting || desktop.main.is_some() {
            return;
        }
        desktop.opening = true;
        desktop.retry = None;
        Self::refresh_menu(cx);
        let bounds = Bounds::centered(None, size(px(1280.), px(864.)), cx);
        let options = WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some("Arcana World".into()),
                ..Default::default()
            }),
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(800.), px(560.)).min(&bounds.size)),
            ..Default::default()
        };
        let window = gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| Shell::new(window, cx))
        });
        cx.spawn(async move |cx| {
            let result = window.await;
            cx.update(|cx| {
                let desktop = cx.global_mut::<Self>();
                desktop.opening = false;
                if desktop.quitting {
                    return;
                }
                let initial = desktop.mode == Mode::Starting;
                match result {
                    Ok((handle, view)) => {
                        desktop.main = Some((handle, view.downgrade()));
                        #[cfg(not(target_os = "linux"))]
                        {
                            desktop.monitor = None;
                        }
                        if initial {
                            Self::start_tray(cx);
                            view.update(cx, |shell, cx| shell.request(Action::Initialize, cx));
                            if mem::take(&mut cx.global_mut::<Self>().quit_after_restore) {
                                cx.defer(Self::request_quit);
                            }
                        } else {
                            desktop.mode = Mode::Restoring;
                            let activity = mem::take(&mut desktop.activity);
                            let update = mem::take(&mut desktop.update);
                            view.update(cx, |shell, cx| {
                                shell.activity = activity;
                                shell.preferences.update = update;
                                shell.restore_snapshot(cx);
                            });
                        }
                        Self::refresh_menu(cx);
                        cx.activate(true);
                    }
                    Err(err) => {
                        let message =
                            tr_format!("无法打开窗口：{err:#}", "Cannot open window: {err:#}");
                        eprintln!("{message}");
                        if initial {
                            *desktop.launch_error.borrow_mut() = Some(message);
                            Self::quit(cx);
                        } else {
                            desktop.save_offset();
                            if desktop.quit_after_restore
                                && !desktop.controlled_live
                                && desktop.saving.is_none()
                            {
                                Self::quit(cx);
                                return;
                            }
                            Self::refresh_menu(cx);
                            Self::retry_if_stranded(cx);
                        }
                    }
                }
            });
        })
        .detach();
    }

    fn start_tray(cx: &mut App) {
        let (tx, rx) = async_channel::unbounded();
        let desktop = cx.global_mut::<Self>();
        match tray::create(tx, desktop.menu) {
            Ok(tray) => desktop.tray = Some(tray),
            Err(err) => {
                eprintln!("Arcana World: {err}");
                return;
            }
        }
        cx.spawn(async move |cx| {
            while let Ok(event) = rx.recv().await {
                cx.update(|cx| match event {
                    TrayEvent::Enter => Self::enter_lite(cx),
                    TrayEvent::Restore => Self::restore(cx),
                    TrayEvent::Quit => Self::request_quit(cx),
                    TrayEvent::Availability(available) => Self::availability(available, cx),
                });
            }
        })
        .detach();
    }

    fn refresh_menu(cx: &mut App) {
        let d = cx.global_mut::<Self>();
        let menu = MenuState {
            live: d.live,
            lite: d.main.is_none(),
            enabled: d.available
                && !d.opening
                && !d.restore_after_save
                && !d.quitting
                && matches!(d.mode, Mode::Normal | Mode::Lite),
        };
        if d.menu == menu {
            return;
        }
        d.menu = menu;
        if let Some(tray) = &mut d.tray
            && !tray.update(menu)
        {
            d.tray = None;
            d.available = false;
            cx.defer(|cx| Self::availability(false, cx));
        }
    }

    pub(crate) fn can_probe(&self) -> bool {
        self.available || (cfg!(not(target_os = "linux")) && self.tray.is_some())
    }

    pub(crate) fn unavailable() -> &'static str {
        tr("系统托盘不可用", "System tray unavailable")
    }

    fn availability(available: bool, cx: &mut App) {
        let d = cx.global_mut::<Self>();
        if d.quitting {
            return;
        }
        d.available = available && d.tray.is_some();
        if d.available {
            d.retry = None;
        } else if d.mode == Mode::Lite {
            Self::restore(cx);
        } else if d.mode == Mode::Releasing {
            Self::with_main(cx, |shell, _, cx| {
                Self::cancel_release(shell, cx);
                shell.notice(Self::unavailable(), cx);
            });
        }
        Self::refresh_menu(cx);
        cx.refresh_windows();
    }

    fn retry_if_stranded(cx: &mut App) {
        let d = cx.global::<Self>();
        if d.mode != Mode::Lite || d.available || d.quitting || d.retry.is_some() {
            return;
        }
        let retry = cx.spawn(async |cx| {
            cx.background_executor().timer(Duration::from_secs(5)).await;
            cx.update(|cx| {
                cx.global_mut::<Self>().retry = None;
                Self::restore(cx);
            });
        });
        cx.global_mut::<Self>().retry = Some(retry);
    }

    #[cfg(not(target_os = "linux"))]
    fn monitor(cx: &mut App) {
        let task = cx.spawn(async |cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(5)).await;
                if !cx.update(|cx| {
                    let d = cx.global::<Self>();
                    if d.mode != Mode::Lite || d.quitting {
                        return false;
                    }
                    if !d.tray.as_ref().is_some_and(Tray::registered) {
                        Self::availability(false, cx);
                        return false;
                    }
                    true
                }) {
                    break;
                }
            }
        });
        cx.global_mut::<Self>().monitor = Some(task);
    }

    pub(crate) fn owns(id: WindowId, cx: &App) -> bool {
        cx.global::<Self>()
            .main
            .as_ref()
            .is_some_and(|(handle, _)| handle.window_id() == id)
    }

    fn with_main(cx: &mut App, f: impl FnOnce(&mut Shell, &mut Window, &mut Context<Shell>)) {
        if let Some((handle, view)) = cx.global::<Self>().main.clone() {
            let _ = handle.update(cx, |_, window, cx| {
                let _ = view.update(cx, |shell, cx| f(shell, window, cx));
            });
        }
    }

    pub(crate) fn releasing(&self) -> bool {
        self.mode == Mode::Releasing
    }
    pub(crate) fn restoring(&self) -> bool {
        self.mode == Mode::Restoring || (self.mode == Mode::Lite && self.opening)
    }

    pub(crate) fn enter_lite(cx: &mut App) {
        let d = cx.global::<Self>();
        if d.quitting || d.mode != Mode::Normal || d.quit_after_restore {
            return;
        }
        #[cfg(not(target_os = "linux"))]
        {
            let registered = d.tray.as_ref().is_some_and(Tray::registered);
            if registered != d.available {
                Self::availability(registered, cx);
            }
        }
        Self::with_main(cx, |shell, window, cx| {
            if !cx.global::<Self>().available {
                shell.notice(Self::unavailable(), cx);
                return;
            }
            shell.flush_outputs(cx);
            if shell.pending.is_some()
                || !shell.outputs.ready_for_lite()
                || window.has_active_dialog(cx)
            {
                window.activate_window();
                shell.notice(
                    tr(
                        "请等待当前操作完成，或先取消操作",
                        "Wait for the current action to finish or cancel it first",
                    ),
                    cx,
                );
                return;
            }
            if shell.page == Page::Chat && !shell.set_chat_visible(false, cx) {
                return;
            }
            cx.global_mut::<Self>().mode = Mode::Releasing;
            shell.request(Action::ReleaseWindow, cx);
            if shell.pending.is_none() {
                Self::cancel_release(shell, cx);
                return;
            }
            shell.outputs.release_view();
            Self::refresh_menu(cx);
            cx.notify();
        });
    }

    pub(crate) fn cancel_release(shell: &mut Shell, cx: &mut Context<Shell>) {
        if !cx.global::<Self>().releasing() {
            return;
        }
        cx.global_mut::<Self>().mode = Mode::Normal;
        if shell.page == Page::Chat {
            shell.set_chat_visible(true, cx);
        }
        Self::refresh_menu(cx);
        cx.notify();
    }

    fn finish_release(cx: &mut App) {
        if !cx.global::<Self>().releasing() {
            return;
        }
        #[cfg(not(target_os = "linux"))]
        if !cx
            .global::<Self>()
            .tray
            .as_ref()
            .is_some_and(Tray::registered)
        {
            Self::availability(false, cx);
            return;
        }
        Self::with_main(cx, |shell, window, cx| {
            let d = cx.global::<Self>();
            if d.quitting || !d.available || window.has_active_dialog(cx) {
                Self::cancel_release(shell, cx);
                return;
            }
            if shell.pending.is_some() || !shell.outputs.ready_for_lite() {
                return;
            }
            shell.activity.detach_view();
            let d = cx.global_mut::<Self>();
            d.activity = mem::take(&mut shell.activity);
            d.update = mem::take(&mut shell.preferences.update);
            d.unlock = shell.outputs.take_unlock();
            d.mode = Mode::Removing(window.window_handle().window_id());
            window.remove_window();
        });
    }

    fn closed(cx: &mut App, id: WindowId) {
        if !Self::owns(id, cx) {
            return;
        }
        let d = cx.global_mut::<Self>();
        d.main = None;
        if d.mode != Mode::Removing(id) {
            Self::quit(cx);
            return;
        }
        d.mode = Mode::Lite;
        Self::refresh_menu(cx);
        #[cfg(not(target_os = "linux"))]
        Self::monitor(cx);
    }

    fn restore(cx: &mut App) {
        let d = cx.global_mut::<Self>();
        if d.mode != Mode::Lite || d.opening || d.quitting {
            return;
        }
        if d.saving.is_some() {
            d.restore_after_save = true;
            Self::refresh_menu(cx);
        } else {
            Self::open(cx);
        }
    }

    pub(crate) fn quit(cx: &mut App) {
        let d = cx.global_mut::<Self>();
        if !d.quitting {
            d.quitting = true;
            #[cfg(target_os = "macos")]
            cx.spawn(async |cx| {
                // 等窗口或实体回调归还借用，再运行关停订阅、释放窗口。
                cx.update(App::shutdown);
                crate::macos::stop_event_loop();
            })
            .detach();
            #[cfg(not(target_os = "macos"))]
            cx.quit();
        }
    }

    pub(crate) fn request_quit(cx: &mut App) {
        let d = cx.global_mut::<Self>();
        if d.quitting {
            return;
        }
        if d.opening {
            d.quit_after_restore = true;
        } else if d.main.is_none() {
            if d.controlled_live || d.saving.is_some() {
                d.quit_after_restore = true;
                Self::restore(cx);
            } else {
                Self::quit(cx);
            }
        } else {
            Self::with_main(cx, |shell, window, cx| {
                Self::cancel_release(shell, cx);
                if matches!(shell.pending, Some((_, Action::RestoreWindow))) {
                    cx.global_mut::<Self>().quit_after_restore = true;
                    return;
                }
                window.activate_window();
                if shell.can_quit(window, cx) {
                    Self::quit(cx);
                }
            });
        }
    }

    pub(crate) fn submit(req: Request, cx: &mut App) -> Result<u64, SubmitError> {
        cx.global_mut::<Self>().client.submit(req)
    }

    fn receive(mut reply: Reply, cx: &mut App) {
        let d = cx.global::<Self>();
        if d.quitting {
            return;
        }
        if d.main.is_some() {
            if d.restoring()
                && reply.id == 0
                && (reply.generation == 0 || reply.generation == d.generation)
                && let Some(offset) = reply.overlay_offset.take()
            {
                cx.global_mut::<Self>()
                    .defer_offset(reply.operation_id, offset);
            }
            Self::with_main(cx, |shell, window, cx| shell.receive(reply, window, cx));
            return;
        }
        let d = cx.global_mut::<Self>();
        if d.saving == Some(reply.id) {
            d.saving = None;
            if reply.quit {
                Self::quit(cx);
                return;
            }
            if reply.generation != d.generation || reply.room_cleared {
                d.live = None;
                d.generation = reply.generation;
            }
            d.controlled_live = reply.exit_controls_live;
            if !reply.error.is_empty() {
                d.activity.push(reply.error.into(), true);
            }
            if !reply.notice.is_empty() {
                d.activity.push(reply.notice.into(), false);
            }
            if mem::take(&mut d.restore_after_save) {
                Self::restore(cx);
            }
            Self::refresh_menu(cx);
            return;
        }
        if reply.id != 0 || reply.generation != 0 && reply.generation != d.generation {
            return;
        }
        if !reply.update_url.is_empty() {
            d.update.accept(&mut reply);
        }
        if !reply.notice.is_empty() {
            d.activity.push(reply.notice.into(), true);
        }
        if let Some(offset) = reply.overlay_offset {
            d.defer_offset(reply.operation_id, offset);
            if !d.opening {
                d.save_offset();
            }
        }
    }

    fn defer_offset(&mut self, id: u64, offset: OverlayOffset) {
        if self
            .unlock
            .as_ref()
            .is_some_and(|(unlock, _)| *unlock == id)
            && self.offset.is_none()
        {
            self.offset = Some(offset);
        }
    }

    fn save_offset(&mut self) {
        let Some(offset) = self.offset.take() else {
            return;
        };
        let Some((_, mut outputs)) = self.unlock.take() else {
            return;
        };
        let overlay = outputs.overlay.as_mut().unwrap();
        overlay.x = offset.x;
        overlay.y = offset.y;
        let request = Request {
            action: Action::SaveOutputs as i32,
            generation: self.generation,
            outputs: Some(outputs),
            ..Default::default()
        };
        match self.client.submit(request) {
            Ok(id) => self.saving = Some(id),
            Err(error) => self
                .activity
                .push(crate::commands::submit_message(error).into(), true),
        }
    }

    // 恢复报错也可能带回新代次。重试使用它，但不从残缺快照推断退出归属。
    pub(crate) fn restore_failed(shell: &mut Shell, reply: &Reply, cx: &mut App) {
        let d = cx.global_mut::<Self>();
        if reply.generation > d.generation || reply.room_cleared {
            d.generation = d.generation.max(reply.generation);
            shell.generation = d.generation;
            d.live = None;
            d.unlock = None;
            d.offset = None;
            Self::refresh_menu(cx);
        }
    }

    pub(crate) fn confirm(shell: &mut Shell, action: Action, reply: &Reply, cx: &mut App) {
        let d = cx.global_mut::<Self>();
        if d.generation != reply.generation || reply.room_cleared {
            d.unlock = None;
            d.offset = None;
            shell.outputs.clear_unlock();
        }
        d.generation = reply.generation;
        d.live = shell.room.as_ref().map(|room| room.live);
        d.controlled_live = reply.exit_controls_live;
        if action == Action::RestoreWindow
            && let Some((id, draft)) = d.unlock.take()
        {
            let offset = d.offset.take();
            if crate::outputs::same_unlock_geometry(&draft, reply.outputs.as_ref().unwrap()) {
                shell.outputs.restore_unlock(id, offset);
            }
        }
        if matches!(action, Action::Initialize | Action::RestoreWindow) {
            d.mode = Mode::Normal;
        }
        Self::refresh_menu(cx);
    }

    pub(crate) fn completed(
        action: Action,
        failed: bool,
        shell: &mut Shell,
        cx: &mut Context<Shell>,
    ) {
        if matches!(action, Action::ReleaseWindow | Action::SaveOutputs)
            && cx.global::<Self>().releasing()
        {
            if failed {
                Self::cancel_release(shell, cx);
            } else {
                cx.defer(Self::finish_release);
            }
        }
        if matches!(action, Action::RestoreWindow | Action::SaveOutputs)
            && shell.pending.is_none()
            && mem::take(&mut cx.global_mut::<Self>().quit_after_restore)
        {
            cx.defer(Self::request_quit);
        }
    }
}
