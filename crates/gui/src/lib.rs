// 与 Go 端使用同一次启动选择；窗口、菜单和输入框均在首个回执前创建。
static ENGLISH: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn english() -> bool {
    ENGLISH.load(std::sync::atomic::Ordering::Relaxed)
}

fn tr(zh: &'static str, en: &'static str) -> &'static str {
    if english() { en } else { zh }
}

macro_rules! tr_format {
    ($zh:literal, $en:literal $(, $arg:expr)* $(,)?) => {
        if crate::english() { format!($en $(, $arg)*) } else { format!($zh $(, $arg)*) }
    };
}

mod accounts;
mod activity;
mod chat;
mod chrome;
mod dialogs;
mod outputs;
mod preferences;
mod studio;
mod ui;

use arcana_engine::{Action, Client, Identity, Obs, Reply, Request, Room, SubmitError};
use gpui_kit::{
    component::{self, WindowExt},
    *,
};
use std::{cell::RefCell, rc::Rc};
use ui::*;

gpui_kit::actions!(arcana, [Quit]);

// 仅补充组件默认图标集之外的显示器图标。
assets::icon_assets!(ExtraIcons, [Monitor]);
struct DesktopAssets;

impl AssetSource for DesktopAssets {
    fn load(&self, path: &str) -> gpui_kit::Result<Option<std::borrow::Cow<'static, [u8]>>> {
        if let Some(bytes) = ExtraIcons.load(path)? {
            return Ok(Some(bytes));
        }
        assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> gpui_kit::Result<Vec<SharedString>> {
        let mut paths = assets::Assets.list(path)?;
        paths.extend(ExtraIcons.list(path)?);
        Ok(paths)
    }
}

pub fn run(client: Client, english: bool) -> Result<(), String> {
    ENGLISH.store(english, std::sync::atomic::Ordering::Relaxed);
    #[cfg(target_os = "linux")]
    if !["DISPLAY", "WAYLAND_DISPLAY"]
        .iter()
        .any(|key| std::env::var_os(key).is_some_and(|v| !v.is_empty()))
    {
        return Err(tr(
            "需要可用的 X11 或 Wayland 桌面。",
            "An X11 or Wayland desktop is required.",
        )
        .into());
    }
    let error = Rc::new(RefCell::new(None));
    let launch_error = error.clone();
    application()
        .with_assets(DesktopAssets)
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx| {
            gpui_kit::init(cx);
            component::set_locale(if english { "en" } else { "zh-CN" });
            cx.set_app_identity("org.tarocchilive.arcana-world", "Arcana World");
            palette(cx);
            #[cfg(target_os = "macos")]
            let shortcuts = ["cmd-q", "cmd-w"];
            #[cfg(not(target_os = "macos"))]
            let shortcuts = ["ctrl-q", "ctrl-w"];
            cx.bind_keys(shortcuts.map(|key| KeyBinding::new(key, Quit, None)));
            cx.set_menus([Menu::new("Arcana World").items([MenuItem::action(
                tr("退出 Arcana World", "Quit Arcana World"),
                Quit,
            )])]);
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
            let window = gpui_kit::open_window(options, cx, move |window, cx| {
                cx.new(|cx| Shell::new(client, window, cx))
            });
            cx.spawn(async move |cx| match window.await {
                Ok(_) => cx.update(|cx| cx.activate(true)),
                Err(err) => {
                    let message =
                        tr_format!("无法打开窗口：{err:#}", "Cannot open window: {err:#}");
                    eprintln!("{message}");
                    *launch_error.borrow_mut() = Some(message);
                    cx.update(|cx| cx.quit());
                }
            })
            .detach();
        });
    error.take().map_or(Ok(()), Err)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Studio,
    Chat,
    Overlay,
    Voice,
    Accounts,
    Settings,
    Activity,
    Guide,
}

impl Page {
    fn all() -> [(Self, &'static str); 8] {
        [
            (Self::Studio, tr("直播台", "Studio")),
            (Self::Chat, tr("弹幕", "Chat")),
            (Self::Overlay, tr("浮层", "Overlay")),
            (Self::Voice, tr("语音播报", "Speech")),
            (Self::Accounts, tr("账号", "Accounts")),
            (Self::Settings, tr("设置", "Settings")),
            (Self::Activity, tr("操作记录", "Activity")),
            (Self::Guide, tr("帮助", "Help")),
        ]
    }
}

fn action_label(action: Action) -> &'static str {
    match action {
        Action::Invalid => tr("未知操作", "Unknown action"),
        Action::Initialize => tr("读取配置", "Load settings"),
        Action::Login => tr("扫码登录", "Sign in with QR"),
        Action::PollLogin => tr("等待扫码", "Wait for QR scan"),
        Action::CancelLogin | Action::CancelCover | Action::Cancel => tr("取消", "Cancel"),
        Action::ConfirmLogin => tr("确认登录", "Confirm sign-in"),
        Action::SwitchAccount => tr("切换账号", "Switch account"),
        Action::DeleteAccount => tr("删除账号", "Remove account"),
        Action::RefreshRoom | Action::QueryRoom => tr("刷新房间", "Refresh room"),
        Action::SaveRoom => tr("保存房间信息", "Save room"),
        Action::Cover => tr("选择封面", "Choose cover"),
        Action::ReframeCover => tr("调整取景", "Crop cover"),
        Action::ViewCover => tr("查看封面", "View cover"),
        Action::UploadCover => tr("上传封面", "Upload cover"),
        Action::Category => tr("选择分区", "Choose category"),
        Action::SetArea => tr("更新分区", "Update category"),
        Action::StreamInfo => tr("推流信息", "Stream key"),
        Action::StartLive => tr("开始直播", "Go live"),
        Action::StopLive => tr("停止直播", "End broadcast"),
        Action::ConnectObs => tr("连接 OBS", "Connect OBS"),
        Action::DisconnectObs => tr("断开 OBS", "Disconnect OBS"),
        Action::SetChatVisible => tr("切换弹幕页", "Switch chat view"),
        Action::SaveBlocklist => tr("保存屏蔽词", "Save block words"),
        Action::ChooseDisplays => tr("选择显示器", "Choose displays"),
        Action::PreviewVoice => tr("试听语音", "Preview voice"),
        Action::StopVoice => tr("停止试听", "Stop preview"),
        Action::InstallVoiceModel => tr("安装语音模型", "Install voice model"),
        Action::VerifyVoiceModel => tr("校验语音模型", "Verify voice model"),
        Action::SaveVoiceKey => tr("保存语音密钥", "Save voice key"),
        Action::SaveObsPassword => tr("保存 OBS 密码", "Save OBS password"),
        Action::SaveBroadcastToken => tr("保存广播令牌", "Save broadcast token"),
        Action::SaveSettings => tr("保存设置", "Save settings"),
        Action::SaveOutputs => tr("保存输出设置", "Save outputs"),
        Action::CheckUpdate => tr("检查更新", "Check for updates"),
        Action::ResetSettings => tr("恢复默认设置", "Restore default settings"),
        Action::ClearData => tr("清除应用数据", "Clear application data"),
        Action::SendChat => tr("发送弹幕", "Send chat message"),
        Action::ListViewers => tr("加载名单", "Load list"),
        Action::SearchViewers => tr("查找用户", "Find user"),
        Action::Moderate => tr("更新名单", "Update list"),
        Action::PreviewOverlay => tr("更新示例预览", "Update preview"),
        Action::SaveTheme => tr("保存外观", "Save appearance"),
        Action::LoginLink => tr("复制验证链接", "Copy verification link"),
    }
}

struct Shell {
    client: Client,
    pending: Option<(u64, Action)>,
    busy_delay: Option<Task<()>>,
    canceling: bool,
    erase_error: Option<SharedString>,
    generation: u64,
    identity: Identity,
    room: Option<Room>,
    obs: Obs,
    controlled_live: bool,
    startup_obs: bool,
    activity: activity::Activity,
    status: SharedString,
    version: SharedString,
    page: Page,
    scroll: ScrollHandle,
    section_focus: FocusHandle,
    chrome: chrome::Chrome,
    chat: chat::Chat,
    studio: studio::Studio,
    outputs: outputs::Outputs,
    preferences: preferences::Preferences,
}

impl Shell {
    fn new(client: Client, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let events = client.events();
        cx.observe_window_appearance(window, |shell, window, cx| {
            shell.chrome.apply_theme(window, cx);
        })
        .detach();
        cx.on_app_quit(|shell, _| {
            shell.client.close();
            std::future::ready(())
        })
        .detach();
        let view = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            view.update(cx, |shell, cx| shell.can_quit(window, cx))
                .unwrap_or(true)
        });
        let view = cx.weak_entity();
        let handle = window.window_handle();
        App::on_action(cx, move |_: &Quit, cx| {
            let view = view.clone();
            cx.defer(move |cx| {
                let _ = handle.update(cx, |_, window, cx| {
                    let _ = view.update(cx, |shell, cx| {
                        if shell.can_quit(window, cx) {
                            cx.quit()
                        }
                    });
                });
            });
        });
        // 仅在收到回执时唤醒前台，不轮询表单或业务快照。
        cx.spawn_in(window, async move |view, cx| {
            while let Ok(reply) = events.recv().await {
                if view
                    .update_in(cx, |shell, window, cx| shell.receive(*reply, window, cx))
                    .is_err()
                {
                    return;
                }
            }
            let _ = cx.update(|_, cx| cx.quit());
        })
        .detach();
        let mut shell = Self {
            client,
            pending: None,
            busy_delay: None,
            canceling: false,
            erase_error: None,
            generation: 0,
            identity: Identity::default(),
            room: None,
            obs: Obs::default(),
            controlled_live: false,
            startup_obs: false,
            activity: activity::Activity::default(),
            status: tr("正在读取配置…", "Loading settings…").into(),
            version: SharedString::default(),
            page: Page::Studio,
            scroll: ScrollHandle::new(),
            section_focus: cx.focus_handle(),
            chrome: chrome::Chrome::default(),
            chat: chat::Chat::new(window, cx),
            studio: studio::Studio::new(window, cx),
            outputs: outputs::Outputs::default(),
            preferences: preferences::Preferences::default(),
        };
        shell.request(Action::Initialize, cx);
        shell
    }

    fn erasing(&self) -> bool {
        matches!(self.pending, Some((_, Action::ClearData)))
    }

    fn can_quit(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.erasing() {
            return false;
        }
        if self.erase_error.is_some() || (!self.controlled_live && self.pending.is_none()) {
            return true;
        }
        if !window.has_active_dialog(cx) {
            window.open_alert_dialog(cx, |dialog, _, _| {
                dialog
                    .entrance(component::dialog::DialogEntrance::Fade)
                    .centered()
                    .confirm()
                    .title(tr("退出 Arcana World？", "Quit Arcana World?"))
                    .description(
                        tr("退出会取消进行中的任务，并按退出设置处理本次启动的直播和 OBS 推流。", "Quitting cancels pending operations and applies exit settings to the broadcast and OBS stream started here."),
                    )
                    .cancel_text(tr("返回", "Back"))
                    .ok_text(tr("退出", "Quit"))
                    .on_ok(|_, _, cx| {
                        cx.quit();
                        true
                    })
            });
        }
        false
    }

    fn request(&mut self, action: Action, cx: &mut Context<Self>) {
        self.submit(
            Request {
                action: action as i32,
                ..Default::default()
            },
            cx,
        );
    }

    // 提交锁立即生效。短操作不绘制整页禁用态，收到回执即丢弃计时任务。
    fn show_busy(&self) -> bool {
        self.busy_delay.is_none()
            && self
                .pending
                .is_some_and(|(_, action)| action != Action::PollLogin)
    }

    fn submit(&mut self, mut req: Request, cx: &mut Context<Self>) -> bool {
        if self.erasing() || self.erase_error.is_some() {
            return false;
        }
        let mut action = req.action();
        if let Some((id, active)) = self.pending {
            if action == Action::Cancel && active == Action::Login {
                action = Action::CancelLogin;
                req.action = action as i32;
                req.operation_id = id;
            }
            let dismiss = matches!(
                (action, active),
                (
                    Action::CancelLogin,
                    Action::Login | Action::PollLogin | Action::LoginLink
                )
            );
            if dismiss
                || action == Action::Cancel
                || (action == Action::StopVoice && active == Action::PreviewVoice)
            {
                if !self.canceling {
                    let cancel = Request {
                        action: Action::Cancel as i32,
                        operation_id: id,
                        ..Default::default()
                    };
                    if self.client.submit(cancel).is_err() {
                        return false;
                    }
                    self.canceling = true;
                    self.busy_delay = None;
                    self.status = tr("正在取消…", "Canceling…").into();
                    cx.notify();
                }
                if !dismiss {
                    return true;
                }
            } else {
                if action != Action::PollLogin {
                    self.notice(
                        tr(
                            "请等待当前操作完成，或先取消操作",
                            "Wait for the current action to finish or cancel it first",
                        ),
                        cx,
                    );
                }
                return false;
            }
        } else if action == Action::Cancel {
            return false;
        }
        req.generation = self.generation;
        if req.room_id == 0 {
            req.room_id = self.room.as_ref().map_or(0, |room| room.id);
        }
        match self.client.submit(req) {
            Ok(id) => {
                self.pending = Some((id, action));
                self.canceling = false;
                if action == Action::ClearData {
                    cx.notify();
                    return true;
                }
                self.busy_delay = (action != Action::PollLogin).then(|| {
                    cx.spawn(async move |view, cx| {
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(150))
                            .await;
                        let _ = view.update(cx, |shell, cx| {
                            shell.busy_delay = None;
                            shell.status = format!("{}…", action_label(action)).into();
                            cx.notify();
                        });
                    })
                });
                return true;
            }
            Err(error) => self.submit_error(error, cx),
        }
        false
    }

    fn submit_error(&mut self, error: SubmitError, cx: &mut Context<Self>) {
        match error {
            SubmitError::Full => self.notice(
                tr(
                    "操作较多，请稍后重试",
                    "Too many operations. Try again shortly.",
                ),
                cx,
            ),
            SubmitError::Closed => self.notice(tr("窗口正在关闭", "Window is closing"), cx),
            SubmitError::TooLarge => self.notice(tr("提交的内容过大", "Request is too large"), cx),
        }
    }

    fn receive(&mut self, mut reply: Reply, window: &mut Window, cx: &mut Context<Self>) {
        if self.erase_error.is_some() || (reply.id == 0 && self.erasing()) {
            return;
        }
        if reply.id == 0 {
            if reply.generation != 0 && self.generation != reply.generation {
                return;
            }
            if !reply.progress.is_empty()
                && !self.canceling
                && self.pending.is_some_and(|(id, _)| id == reply.operation_id)
            {
                if self.busy_delay.take().is_some() || self.status.as_str() != reply.progress {
                    self.status = reply.progress.into();
                    cx.notify();
                }
                return;
            }
            if reply.chat.is_some() {
                self.apply_chat(Action::Invalid, &mut reply, false, window, cx);
            }
            if !reply.thumbnail.is_empty() {
                self.apply_thumbnail(&mut reply, cx);
            }
            if let Some(obs) = reply.obs
                && self.obs != obs
            {
                self.obs = obs;
                cx.notify();
            }
            if !reply.update_url.is_empty() {
                self.apply_update(&mut reply, cx);
                return;
            }
            if reply.overlay_preview.is_some() {
                self.apply_outputs(Action::Invalid, &mut reply, window, cx);
                cx.notify();
            }
            if !reply.notice.is_empty() {
                self.notice(reply.notice, cx);
            }
            return;
        }
        let Some((id, action)) = self.pending else {
            return;
        };
        if id != reply.id {
            return;
        }
        self.pending = None;
        self.busy_delay = None;
        self.canceling = false;
        if reply.quit {
            if reply.error.is_empty() {
                cx.quit();
            } else {
                self.erase_error = Some(reply.error.into());
                cx.notify();
            }
            return;
        }
        let changed = self.generation != 0 && self.generation != reply.generation;
        self.generation = reply.generation;
        self.controlled_live = reply.exit_controls_live;
        if changed || reply.room_cleared {
            self.room = None;
        }
        if let Some(room) = reply.room.take() {
            self.room = Some(room);
        }
        if let Some(identity) = reply.identity.take() {
            self.identity = identity;
        }
        if let Some(obs) = reply.obs {
            self.obs = obs;
        }
        if action == Action::Initialize {
            self.version = std::mem::take(&mut reply.version).into();
            self.startup_obs = reply.settings.as_ref().is_some_and(|s| s.auto_connect);
        }
        self.chrome.accept_theme(action, &reply, window, cx);
        if action == Action::CheckUpdate {
            self.apply_update(&mut reply, cx);
        } else if !reply.error.is_empty() {
            let error = if reply.notice.is_empty() {
                reply.error.clone()
            } else {
                format!("{} · {}", reply.notice, reply.error)
            };
            self.notice(error, cx);
        } else if !reply.notice.is_empty() {
            if action == Action::Initialize {
                self.status = std::mem::take(&mut reply.notice).into();
                self.activity.push(self.status.clone(), false);
            } else {
                self.feedback(reply.notice.clone().into(), false, None, cx);
            }
        } else if action != Action::PollLogin {
            self.status = SharedString::default();
        }
        self.apply_chat(action, &mut reply, changed, window, cx);
        self.apply_room(action, &mut reply, changed, window, cx);
        self.apply_preferences(action, &mut reply, window, cx);
        self.apply_outputs(action, &mut reply, window, cx);
        if self.pending.is_none() {
            if (action == Action::Initialize
                || (changed && matches!(action, Action::SaveSettings | Action::ResetSettings)))
                && !self.identity.active_uid.is_empty()
            {
                self.request(Action::QueryRoom, cx);
            } else if self.startup_obs && matches!(action, Action::Initialize | Action::QueryRoom) {
                self.startup_obs = false;
                self.request(Action::ConnectObs, cx);
            }
        }
        cx.notify();
    }

    fn notice(&mut self, message: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.feedback(message.into(), true, None, cx);
    }

    fn feedback(
        &mut self,
        message: SharedString,
        warning: bool,
        source: Option<Action>,
        cx: &mut Context<Self>,
    ) {
        if self.pending.is_none() {
            self.status = if warning {
                SharedString::default()
            } else {
                message.clone()
            };
        }
        // 暂停或向上翻阅时新记录不在视口内，仍需及时提示操作结果。
        if self.page != Page::Activity || !self.activity.following() {
            self.chrome.notify(message.clone(), warning, source, cx);
        }
        self.activity.push(message, warning);
        cx.notify();
    }

    fn navigate(&mut self, page: Page, cx: &mut Context<Self>) {
        if page != self.page {
            if (page == Page::Chat || self.page == Page::Chat)
                && !self.set_chat_visible(page == Page::Chat, cx)
            {
                return;
            }
            if matches!(self.page, Page::Overlay | Page::Voice) {
                self.leave_outputs(cx);
            }
            if page == Page::Activity && self.activity.following() {
                self.chrome.clear_notices();
            }
        }
        self.page = page;
        self.scroll.set_offset(Point::default());
        cx.notify();
    }
}
