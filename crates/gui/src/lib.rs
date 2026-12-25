mod dialogs;
mod outputs;
mod preferences;
mod studio;
mod ui;

use arcana_engine::{Action, CAPACITY, Client, Event, Outcome, SubmitError};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::{
    assets::IconName as I,
    component::{
        self, ActiveTheme, Theme, ThemeMode,
        button::{Button, ButtonVariants},
    },
    prelude::*,
    *,
};
use std::{cell::RefCell, collections::VecDeque, rc::Rc, sync::Arc};
use ui::*;

gpui_kit::actions!(arcana, [Quit]);

pub fn run(client: Client) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    if !["DISPLAY", "WAYLAND_DISPLAY"]
        .iter()
        .any(|key| std::env::var_os(key).is_some_and(|v| !v.is_empty()))
    {
        return Err("需要可用的 X11 或 Wayland 桌面。".into());
    }
    let error = Rc::new(RefCell::new(None));
    let launch_error = error.clone();
    application()
        .with_assets(assets::AllAssets)
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx| {
            gpui_kit::init(cx);
            component::set_locale("zh-CN");
            cx.set_app_identity("org.tarocchilive.arcana-world", "Arcana World");
            palette(cx);
            #[cfg(target_os = "macos")]
            let shortcuts = ["cmd-q", "cmd-w"];
            #[cfg(not(target_os = "macos"))]
            let shortcuts = ["ctrl-q", "ctrl-w"];
            cx.bind_keys(shortcuts.map(|key| KeyBinding::new(key, Quit, None)));
            cx.on_action(|_: &Quit, cx| cx.quit());
            cx.set_menus([
                Menu::new("Arcana World").items([MenuItem::action("退出 Arcana World", Quit)])
            ]);
            let bounds = Bounds::centered(None, size(px(1220.), px(810.)), cx);
            let options = WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some("Arcana World".into()),
                    ..Default::default()
                }),
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(910.), px(580.)).min(&bounds.size)),
                ..Default::default()
            };
            let window = gpui_kit::open_window(options, cx, move |window, cx| {
                cx.new(|cx| Shell::new(client, window, cx))
            });
            cx.spawn(async move |cx| match window.await {
                Ok(_) => cx.update(|cx| cx.activate(true)),
                Err(err) => {
                    let message = format!("无法打开窗口：{err:#}");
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
    Outputs,
    Accounts,
    Settings,
    Guide,
}

impl Page {
    const ALL: [Self; 6] = [
        Self::Studio,
        Self::Chat,
        Self::Outputs,
        Self::Accounts,
        Self::Settings,
        Self::Guide,
    ];

    fn info(self) -> (&'static str, I) {
        match self {
            Self::Studio => ("直播台", I::LayoutDashboard),
            Self::Chat => ("弹幕互动", I::MessagesSquare),
            Self::Outputs => ("浮层与语音", I::AudioLines),
            Self::Accounts => ("账号管理", I::Users),
            Self::Settings => ("设置", I::Settings),
            Self::Guide => ("使用指南", I::BookOpen),
        }
    }
}

struct Shell {
    client: Client,
    pending: VecDeque<arcana_engine::Command>,
    activity: VecDeque<SharedString>,
    status: SharedString,
    version: SharedString,
    page: Page,
    scroll: ScrollHandle,
    avatar: Arc<Image>,
    artwork: Arc<Image>,
    studio: studio::Studio,
    outputs: outputs::Outputs,
    preferences: preferences::Preferences,
}

impl Shell {
    fn new(client: Client, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let events = client.events();
        cx.on_app_quit(|shell, _| {
            shell.client.close();
            std::future::ready(())
        })
        .detach();
        // 仅在收到回执时唤醒前台；弱引用避免窗口关闭后任务继续持有视图。
        cx.spawn(async move |view, cx| {
            while let Ok(event) = events.recv().await {
                if view
                    .update(cx, |shell, cx| shell.receive(event, cx))
                    .is_err()
                {
                    return;
                }
            }
            if view.upgrade().is_some() {
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
        let mut shell = Self {
            client,
            pending: VecDeque::new(),
            activity: VecDeque::new(),
            status: "预览模式 · 更改仅在本次窗口有效".into(),
            version: SharedString::default(),
            page: Page::Studio,
            scroll: ScrollHandle::new(),
            avatar: artwork(include_bytes!("../../../assets/arcana-world-icon.webp")),
            artwork: artwork(include_bytes!("../../../assets/arcana-world.webp")),
            studio: studio::Studio::new(window, cx),
            outputs: outputs::Outputs::new(window, cx),
            preferences: preferences::Preferences::new(window, cx),
        };
        shell.request(Action::AppVersion, cx);
        shell
    }

    fn request(&mut self, action: Action, cx: &mut Context<Self>) {
        if self.pending.len() >= CAPACITY {
            return self.notice("操作较多，请稍后重试", cx);
        }
        match self.client.submit(action) {
            Ok(command) => self.pending.push_back(command),
            Err(SubmitError::Full) => self.notice("操作较多，请稍后重试", cx),
            Err(SubmitError::Closed) => self.notice("窗口正在关闭", cx),
        }
    }

    fn receive(&mut self, event: Event, cx: &mut Context<Self>) {
        let Some(pos) = self.pending.iter().position(|cmd| cmd.id == event.id) else {
            return;
        };
        let Some(command) = self.pending.remove(pos) else {
            return;
        };
        match (command.action, event.result) {
            (Action::AppVersion, Outcome::Version(version)) => {
                self.version = version.into();
                cx.notify();
            }
            (action, Outcome::Unavailable) => {
                self.notice(format!("{} · 预览模式暂不可用", action.label()), cx)
            }
            _ => self.notice("收到不匹配的操作结果", cx),
        }
    }

    fn notice(&mut self, message: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.status = message.into();
        self.activity.push_front(self.status.clone());
        self.activity.truncate(100);
        cx.notify();
    }

    fn navigate(&mut self, page: Page, cx: &mut Context<Self>) {
        self.page = page;
        self.status = "预览模式 · 更改仅在本次窗口有效".into();
        self.scroll.set_offset(Point::default());
        cx.notify();
    }

    fn sidebar(&self, compact: bool, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let active = theme.primary;
        let mut nav = column()
            .flex_none()
            .h_full()
            .w(px(if compact { 76. } else { 202. }))
            .bg(theme.background)
            .border_r_1()
            .border_color(theme.border)
            .px_3()
            .py_5()
            .gap_2()
            .child(
                row()
                    .px_2()
                    .mb_5()
                    .child(img(self.avatar.clone()).size(px(36.)))
                    .when(!compact, |row| row.child(heading("Arcana World"))),
            );
        for (index, page) in Page::ALL.into_iter().enumerate() {
            let (title, glyph) = page.info();
            if index == 3 {
                nav = nav.child(div().mx_2().my_3().h_px().bg(theme.border));
            }
            let selected = page == self.page;
            nav = nav.child(
                Button::new(("page", index))
                    .ghost()
                    .w_full()
                    .h(px(42.))
                    .icon(icon(glyph))
                    .accessibility_label(title)
                    .when_else(
                        compact,
                        |el| el.tooltip(title),
                        |el| el.label(title).justify_start().px_3(),
                    )
                    .when(selected, |el| {
                        el.bg(active.opacity(0.13))
                            .text_color(active)
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        window.blur(cx);
                        this.navigate(page, cx);
                    })),
            );
        }
        nav.child(div().flex_1()).child(
            Button::new("theme")
                .ghost()
                .icon(if theme.is_dark() { I::Sun } else { I::Moon })
                .when(!compact, |b| {
                    b.label(if theme.is_dark() {
                        "浅色外观"
                    } else {
                        "深色外观"
                    })
                })
                .tooltip("切换外观")
                .on_click(|_, window, cx| {
                    let mode = if cx.theme().is_dark() {
                        ThemeMode::Light
                    } else {
                        ThemeMode::Dark
                    };
                    Theme::change(mode, Some(window), cx);
                    palette(cx);
                }),
        )
    }

    fn header(&self, cx: &Context<Self>) -> Div {
        row()
            .h(px(74.))
            .flex_none()
            .px_6()
            .gap_4()
            .child(heading(self.page.info().0).text_size(px(23.)))
            .child(badge("界面预览"))
            .child(div().flex_1())
            .child(muted("未开播"))
            .child(
                button("account", "未登录")
                    .ghost()
                    .icon(I::User)
                    .on_click(cx.listener(|this, _, _, cx| this.navigate(Page::Accounts, cx))),
            )
            .child(
                button("start", "开始直播")
                    .primary()
                    .icon(I::Radio)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_action(Action::StartLive, window, cx)
                    })),
            )
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = match self.page {
            Page::Studio => self.studio(cx),
            Page::Chat => self.chat(cx),
            Page::Outputs => self.outputs(window, cx),
            Page::Accounts => self.accounts(window, cx),
            Page::Settings => self.settings(window, cx),
            Page::Guide => self.guide(window, cx),
        };
        let compact = window.viewport_size().width < px(1020.);
        let theme = cx.theme();
        row()
            .size_full()
            .gap_0()
            .bg(theme.muted)
            .text_color(theme.foreground)
            .text_size(px(14.))
            .child(self.sidebar(compact, cx))
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .gap_0()
                    .child(self.header(cx))
                    .child(
                        div()
                            .id("page-scroll")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            .child(div().px_6().pb_6().child(page))
                            .vertical_scrollbar(&self.scroll),
                    )
                    .child(
                        row()
                            .flex_none()
                            .h(px(38.))
                            .px_6()
                            .bg(cx.theme().background)
                            .border_t_1()
                            .border_color(cx.theme().border)
                            .child(icon(I::Info).text_color(cx.theme().primary))
                            .child(muted(self.status.clone()).flex_1().truncate())
                            .child(muted(self.version.clone())),
                    ),
            )
    }
}
