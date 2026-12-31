use crate::{Action, Client, Quit, Shell, tr};
use arcana_bridge::{
    HostFrame, Launch, Outputs, OverlayMoved, Request, State, SubmitError, Unit, WindowState,
    host_frame, push, request::Command,
};
use gpui_kit::{component::WindowExt, *};
use std::{cell::RefCell, mem, rc::Rc};

#[derive(Default)]
pub(super) struct Exit {
    pub(super) quit: bool,
    pub(super) error: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Starting,
    Normal,
    Releasing,
    Restoring,
    Closing,
}

pub(crate) struct Desktop {
    client: Client,
    main: Option<(AnyWindowHandle, WeakEntity<Shell>)>,
    pub(crate) generation: u64,
    pub(crate) controlled_live: bool,
    mode: Mode,
    quit_after_restore: bool,
    exit: Rc<RefCell<Exit>>,
    pub(super) available: bool,
    unlock: Option<(u64, Outputs)>,
    offset: Option<OverlayMoved>,
}

impl Global for Desktop {}

impl Desktop {
    pub(super) fn start(client: Client, bootstrap: Launch, exit: Rc<RefCell<Exit>>, cx: &mut App) {
        let events = client.events();
        let state = bootstrap
            .window
            .expect("window bootstrap checked by connect");
        let initial = bootstrap.generation == 0;
        cx.set_global(Self {
            client,
            main: None,
            generation: bootstrap.generation,
            controlled_live: bootstrap.exit_controls_live,
            mode: if initial {
                Mode::Starting
            } else {
                Mode::Restoring
            },
            quit_after_restore: bootstrap.request_quit,
            exit,
            available: bootstrap.tray_available,
            unlock: state.outputs.map(|draft| (state.unlock_id, draft)),
            offset: None,
        });
        cx.on_action(|_: &Quit, cx| cx.defer(Self::request_quit));
        cx.on_app_quit(|cx| {
            let desktop = cx.global_mut::<Self>();
            desktop.mode = Mode::Closing;
            desktop.client.close();
            std::future::ready(())
        })
        .detach();
        cx.on_window_closed(|cx, id| {
            if Self::owns(id, cx) {
                Self::shutdown(cx, false);
            }
        })
        .detach();
        let bounds = Bounds::centered(None, size(px(1280.), px(864.)), cx);
        let options = WindowOptions {
            #[cfg(target_os = "linux")]
            app_id: Some(crate::icons::APP_ID.into()),
            #[cfg(target_os = "linux")]
            icon: crate::icons::window_icon(cx),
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
            let (handle, view) = match window.await {
                Ok(pair) => pair,
                Err(err) => {
                    cx.update(|cx| {
                        let message =
                            tr_format!("无法打开窗口：{err:#}", "Cannot open window: {err:#}");
                        cx.global::<Self>().exit.borrow_mut().error = Some(message);
                        Self::shutdown(cx, false);
                    });
                    return;
                }
            };
            if events.is_closed() {
                cx.update(|cx| Self::shutdown(cx, false));
                return;
            }
            cx.update(|cx| {
                cx.global_mut::<Self>().main = Some((handle, view.downgrade()));
                view.update(cx, |shell, cx| {
                    shell.activity.restore(state.records);
                    shell
                        .preferences
                        .update
                        .restore(state.update_url, state.update_result);
                    if initial {
                        shell.request(Command::Initialize, cx);
                    } else {
                        shell.restore_snapshot(cx);
                    }
                });
                cx.activate(true);
                if initial && mem::take(&mut cx.global_mut::<Self>().quit_after_restore) {
                    cx.defer(Self::request_quit);
                }
            });
            drop(view);
            // 先登记窗口并提交首个命令，再按原顺序消费开窗期间积压的控制消息。
            while let Ok(frame) = events.recv().await {
                let releasing = cx.update(|cx| {
                    Self::receive(frame, cx);
                    cx.global::<Self>().releasing()
                });
                if !releasing {
                    continue;
                }
                // 交接回执后先处理已排队的托盘失效、退出、拖动等通知。只取当时
                // 已排队的一批，持续到来的业务事件不能让交接一直等不到空队列。
                let queued = events.len();
                for _ in 0..queued {
                    let Ok(next) = events.try_recv() else { break };
                    cx.update(|cx| Self::receive(next, cx));
                }
                if !events.is_closed() {
                    cx.update(Self::finish_release);
                }
            }
            cx.update(|cx| Self::shutdown(cx, false));
        })
        .detach();
    }

    pub(crate) fn unavailable() -> &'static str {
        tr("系统托盘不可用", "System tray unavailable")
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
        self.mode == Mode::Restoring
    }

    pub(super) fn can_enter_lite(&self) -> bool {
        self.mode == Mode::Normal && !self.quit_after_restore
    }

    pub(crate) fn enter_lite(cx: &mut App) {
        if !cx.global::<Self>().can_enter_lite() {
            return;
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
            // 宿主接收交接快照后才取消弹幕页订阅。切换被拒绝时保留页面和输入草稿。
            shell.request(Command::ReleaseWindow, cx);
            if shell.pending.is_some() {
                cx.global_mut::<Self>().mode = Mode::Releasing;
                cx.notify();
            }
        });
    }

    pub(crate) fn cancel_release(shell: &mut Shell, cx: &mut Context<Shell>) {
        if !cx.global::<Self>().releasing() {
            return;
        }
        // 不占用单飞锁，原请求仍有回执。必须先撤回交接，再允许用户发下一条命令。
        let request = Request {
            command: Some(Command::CancelRelease(Unit {})),
            generation: shell.generation,
            ..Default::default()
        };
        if let Err(error) = Self::submit(request, cx) {
            // 宿主仍可能在等待快照；断开本窗口交由宿主回收，不冒充用户退出。
            cx.global::<Self>().exit.borrow_mut().error =
                Some(crate::commands::submit_message(error).into());
            Self::shutdown(cx, false);
            return;
        }
        cx.global_mut::<Self>().mode = Mode::Normal;
        cx.notify();
    }

    fn finish_release(cx: &mut App) {
        if !cx.global::<Self>().releasing() {
            return;
        }
        Self::with_main(cx, |shell, window, cx| {
            let d = cx.global::<Self>();
            if shell.pending.is_some() {
                return;
            }
            if !d.available || window.has_active_dialog(cx) || !shell.outputs.ready_for_lite() {
                Self::cancel_release(shell, cx);
                return;
            }
            // 交接入队失败时窗口仍可操作，不提前清空表单、记录或解锁状态。
            let mut state = WindowState {
                records: shell.activity.snapshot(),
                ..Default::default()
            };
            shell.preferences.update.snapshot(&mut state);
            shell.outputs.snapshot_unlock(&mut state);
            let request = Request {
                command: Some(Command::Handoff(state)),
                generation: shell.generation,
                ..Default::default()
            };
            match Self::submit(request, cx) {
                Ok(_) => Self::shutdown(cx, false),
                Err(error) => {
                    Self::cancel_release(shell, cx);
                    shell.submit_error(error, cx);
                }
            }
        });
    }

    pub(crate) fn quit(cx: &mut App) {
        Self::shutdown(cx, true);
    }

    fn shutdown(cx: &mut App, quit: bool) {
        let d = cx.global_mut::<Self>();
        if d.mode != Mode::Closing {
            d.mode = Mode::Closing;
            d.exit.borrow_mut().quit = quit;
            // 关窗期间仍可能产生失焦回调，不能让它们在交接帧后追加请求。
            d.client.close();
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
        if d.mode == Mode::Closing {
            return;
        }
        if d.main.is_none() {
            d.quit_after_restore = true;
        } else {
            Self::with_main(cx, |shell, window, cx| {
                Self::cancel_release(shell, cx);
                if cx.global::<Self>().mode == Mode::Closing {
                    return;
                }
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

    fn receive(frame: HostFrame, cx: &mut App) {
        if cx.global::<Self>().mode == Mode::Closing {
            return;
        }
        let push = match frame.body {
            Some(host_frame::Body::Reply(reply)) => {
                return Self::with_main(cx, |shell, window, cx| shell.receive(*reply, window, cx));
            }
            Some(host_frame::Body::Push(push)) => push,
            _ => return,
        };
        let d = cx.global_mut::<Self>();
        if push.generation != 0 && push.generation != d.generation {
            return;
        }
        match push.body {
            Some(push::Body::TrayAvailable(available)) => {
                d.available = available;
                if !available && d.releasing() {
                    Self::with_main(cx, |shell, _, cx| {
                        Self::cancel_release(shell, cx);
                        shell.notice(Self::unavailable(), cx);
                    });
                }
                cx.refresh_windows();
            }
            Some(push::Body::RequestQuit(_)) => Self::request_quit(cx),
            Some(push::Body::EnterLite(_)) => Self::enter_lite(cx),
            // 恢复期间主窗口尚无解锁状态，拖动结果留到恢复回执后应用。
            Some(push::Body::OverlayMoved(moved)) if d.restoring() => {
                if d.offset.is_none()
                    && d.unlock
                        .as_ref()
                        .is_some_and(|(id, _)| *id == moved.unlock_id)
                {
                    d.offset = Some(moved);
                }
            }
            _ => Self::with_main(cx, |shell, window, cx| shell.receive_push(push, window, cx)),
        }
    }

    // 恢复报错也可能带回新代次。重试使用它，但不从残缺快照推断退出归属。
    pub(crate) fn restore_failed(
        shell: &mut Shell,
        generation: u64,
        room_cleared: bool,
        cx: &mut App,
    ) {
        let d = cx.global_mut::<Self>();
        if generation > d.generation || room_cleared {
            d.generation = d.generation.max(generation);
            shell.generation = d.generation;
            d.unlock = None;
            d.offset = None;
        }
    }

    pub(crate) fn confirm(
        shell: &mut Shell,
        action: Action,
        generation: u64,
        state: &State,
        cx: &mut App,
    ) {
        let d = cx.global_mut::<Self>();
        if d.generation != generation || state.room_cleared {
            d.unlock = None;
            d.offset = None;
            shell.outputs.clear_unlock();
        }
        d.generation = generation;
        d.controlled_live = state.exit_controls_live;
        if action == Action::RestoreWindow
            && let Some((id, draft)) = d.unlock.take()
        {
            let offset = d.offset.take();
            if crate::outputs::same_unlock_geometry(&draft, state.outputs.as_ref().unwrap()) {
                shell.outputs.restore_unlock(id, offset);
            }
        }
        if matches!(action, Action::Initialize | Action::RestoreWindow) {
            d.mode = Mode::Normal;
        }
    }

    pub(crate) fn completed(
        action: Action,
        failed: bool,
        shell: &mut Shell,
        cx: &mut Context<Shell>,
    ) {
        if failed && matches!(action, Action::ReleaseWindow | Action::SaveOutputs) {
            Self::cancel_release(shell, cx);
        }
        if matches!(action, Action::RestoreWindow | Action::SaveOutputs)
            && shell.pending.is_none()
            && mem::take(&mut cx.global_mut::<Self>().quit_after_restore)
        {
            cx.defer(Self::request_quit);
        }
    }
}
