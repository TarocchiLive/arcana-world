#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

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
mod desktop;
mod dialogs;
mod events;
mod icons;
#[cfg(target_os = "macos")]
#[path = "../../macos.rs"]
mod macos;
mod outputs;
#[cfg(target_os = "linux")]
#[path = "../../portable.rs"]
mod portable;
mod preferences;
mod studio;
mod ui;

use arcana_bridge::{Client, Identity, Job, Obs, Room};
use commands::Action;
use desktop::Desktop;
use gpui_kit::{
    component::{self, WindowExt},
    *,
};
use std::{cell::RefCell, io::IsTerminal, process::ExitCode, rc::Rc};
use ui::*;

gpui_kit::actions!(arcana, [Quit]);

fn open_link(cx: &App, url: &str) {
    #[cfg(target_os = "linux")]
    {
        // 让浏览器脱离窗口进程组并隔离标准流，避免干扰管道或随轻量模式被回收。
        let url = url.to_owned();
        cx.background_executor()
            .spawn(async move {
                if let Err(err) = open::that_detached(url) {
                    eprintln!("Arcana World: cannot open link: {err}");
                }
            })
            .detach();
    }
    #[cfg(not(target_os = "linux"))]
    cx.open_url(url);
}

// 仅补充组件默认图标集之外的显示器图标。
assets::icon_assets!(ExtraIcons, [Monitor, MonitorDown]);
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

fn main() -> ExitCode {
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--help" || arg == "-h")
    {
        eprintln!(
            "arcana-world-gui: Arcana World desktop window. Launch via arcana-world; stdin and stdout are reserved for IPC."
        );
        return ExitCode::SUCCESS;
    }
    if let Err(error) = run() {
        eprintln!("Arcana World: {error}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn run() -> Result<(), String> {
    if std::io::stdin().is_terminal() || std::io::stdout().is_terminal() {
        return Err("Launch the desktop window via arcana-world".into());
    }
    #[cfg(target_os = "linux")]
    // 此时只有进程初始线程，尚未启动管道读写和 GPUI 工作线程，可安全设置环境变量。
    unsafe { portable::configure() }.map_err(|err| err.to_string())?;
    let (client, bootstrap, writer) = arcana_bridge::connect().map_err(|err| err.to_string())?;
    let english = bootstrap.english;
    ENGLISH.store(english, std::sync::atomic::Ordering::Relaxed);
    #[cfg(feature = "driver")]
    if std::env::var("GPUI_KIT_DRIVER").is_ok_and(|mode| mode.trim() == "stdin") {
        client.close();
        writer.finish(false).map_err(|err| err.to_string())?;
        return Err(tr(
            "标准输入已用于窗口通信，请改用套接字驱动。",
            "Standard input is reserved for window IPC. Use the socket driver instead.",
        )
        .into());
    }
    #[cfg(target_os = "linux")]
    if !["DISPLAY", "WAYLAND_DISPLAY"]
        .iter()
        .any(|key| std::env::var_os(key).is_some_and(|v| !v.is_empty()))
    {
        client.close();
        writer.finish(false).map_err(|err| err.to_string())?;
        return Err(tr(
            "需要可用的 X11 或 Wayland 桌面。",
            "An X11 or Wayland desktop is required.",
        )
        .into());
    }
    let exit = Rc::new(RefCell::new(desktop::Exit::default()));
    let outcome = exit.clone();
    application()
        .with_assets(DesktopAssets)
        .with_quit_mode(QuitMode::Explicit)
        .run(move |cx| {
            gpui_kit::init(cx);
            component::set_locale(if english { "en" } else { "zh-CN" });
            cx.set_app_identity(icons::APP_ID, "Arcana World");
            #[cfg(target_os = "macos")]
            icons::set_dock_icon();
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
            Desktop::start(client, bootstrap, outcome, cx);
        });
    let exit = exit.take();
    let result = writer.finish(exit.quit).map_err(|err| err.to_string());
    exit.error.map_or(result, Err)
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
    pending: Option<(u64, Action)>,
    busy_delay: Option<Task<()>>,
    canceling: bool,
    // 宿主的后台任务，不占用单飞锁。
    voice_job: Option<Job>,
    update_job: Option<u64>,
    generation: u64,
    identity: Identity,
    room: Option<Room>,
    obs: Obs,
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
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.on_release(|shell, cx| shell.studio.release_view(cx))
            .detach();
        cx.observe_window_appearance(window, |shell, window, cx| {
            shell.chrome.apply_theme(window, cx);
        })
        .detach();
        let id = window.window_handle().window_id();
        window.on_window_should_close(cx, move |_, cx| {
            cx.defer(move |cx| {
                if Desktop::owns(id, cx) {
                    Desktop::request_quit(cx);
                }
            });
            false
        });
        Self {
            pending: None,
            busy_delay: None,
            canceling: false,
            voice_job: None,
            update_job: None,
            generation: cx.global::<Desktop>().generation,
            identity: Identity::default(),
            room: None,
            obs: Obs::default(),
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
        }
    }

    fn can_quit(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !cx.global::<Desktop>().controlled_live
            && self.pending.is_none()
            && self.voice_job.is_none()
        {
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
                        Desktop::quit(cx);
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
