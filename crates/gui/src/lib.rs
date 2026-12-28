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
mod commands;
mod dialogs;
mod events;
mod outputs;
mod preferences;
mod studio;
mod ui;

use arcana_bridge::{Action, Client, Identity, Obs, Room};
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

struct Shell {
    client: Client,
    pending: Option<(u64, Action)>,
    busy_delay: Option<Task<()>>,
    canceling: bool,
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

    fn can_quit(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.controlled_live && self.pending.is_none() {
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
