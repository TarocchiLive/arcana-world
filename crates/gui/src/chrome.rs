use crate::{Action, Page, Reply, Request, Shell, ui::*};
use gpui_kit::{
    component::{
        ActiveTheme, Disableable, Selectable, Theme, ThemeMode,
        button::{Button, ButtonVariants},
        scroll::ScrollableElement,
    },
    prelude::*,
    *,
};
use std::{collections::VecDeque, time::Duration};

static THEMES: std::sync::LazyLock<[(&'static str, &'static str); 3]> =
    std::sync::LazyLock::new(|| {
        [
            ("", crate::tr("系统", "System")),
            ("light", crate::tr("浅色", "Light")),
            ("dark", crate::tr("深色", "Dark")),
        ]
    });

#[derive(Default)]
pub(super) struct Chrome {
    theme: usize,
    saving_theme: Option<usize>,
    serial: u64,
    notices: VecDeque<Notice>,
    notice_scroll: ScrollHandle,
}

struct Notice {
    id: u64,
    source: Option<Action>,
    text: SharedString,
    warning: bool,
    summary: Option<SharedString>,
    expanded: bool,
    timeout: Option<Task<()>>,
}

impl Notice {
    fn arm(&mut self, cx: &Context<Shell>) {
        if self.summary.is_some() {
            return;
        }
        let duration = Duration::from_millis(if self.warning { 9000 } else { 2500 });
        let id = self.id;
        self.timeout = Some(cx.spawn(async move |view, cx| {
            cx.background_executor().timer(duration).await;
            let _ = view.update(cx, |shell, cx| shell.chrome.dismiss(id, cx));
        }));
    }
}

impl Chrome {
    pub(super) fn apply_theme(&self, window: &mut Window, cx: &mut App) {
        let mode = match self.theme {
            1 => ThemeMode::Light,
            2 => ThemeMode::Dark,
            _ => window.appearance().into(),
        };
        if cx.theme().mode != mode {
            Theme::change(mode, Some(window), cx);
            palette(cx);
        }
    }

    pub(super) fn accept_theme(
        &mut self,
        action: Action,
        reply: &Reply,
        window: &mut Window,
        cx: &mut App,
    ) {
        let index = match action {
            Action::Initialize | Action::ResetSettings => reply.settings.as_ref().map(|s| {
                THEMES
                    .iter()
                    .position(|(id, _)| *id == s.theme)
                    .unwrap_or(0)
            }),
            Action::SaveTheme => self.saving_theme.take().filter(|_| reply.error.is_empty()),
            _ => None,
        };
        if let Some(index) = index {
            self.theme = index;
            self.apply_theme(window, cx);
        }
    }

    pub(super) fn notify(
        &mut self,
        text: SharedString,
        warning: bool,
        source: Option<Action>,
        cx: &Context<Shell>,
    ) {
        // 带来源的结果只保留该操作的最新提示，不能按“已取消”等通用文案误删其他提示。
        if source.is_some() {
            self.notices
                .retain(|n| n.source != source || n.text == text);
        }
        // 同一结果再次到达时移到最前，保留详情展开和悬停暂停状态。
        if let Some(mut notice) = self
            .notices
            .iter()
            .position(|n| n.source == source && n.text == text)
            .and_then(|index| self.notices.remove(index))
        {
            notice.warning = warning;
            if notice.timeout.is_some() {
                notice.arm(cx);
            }
            self.notices.push_back(notice);
        } else {
            self.serial += 1;
            // 折叠时也显示操作结果，避免长消息只剩“展开详情”。
            let summary = text.chars().nth(160).map(|_| {
                let first = text
                    .split_once([':', '：', ';', '；', '\n'])
                    .map(|(first, _)| first.trim())
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&text);
                match first.char_indices().nth(80) {
                    Some((end, _)) => format!("{}…", first[..end].trim_end()).into(),
                    None => first.to_owned().into(),
                }
            });
            let mut notice = Notice {
                id: self.serial,
                source,
                text,
                warning,
                summary,
                expanded: false,
                timeout: None,
            };
            notice.arm(cx);
            if self.notices.len() == 3 {
                self.notices.pop_front();
            }
            self.notices.push_back(notice);
        }
        self.notice_scroll.set_offset(Point::default());
    }

    pub(super) fn clear_notices(&mut self) {
        self.notices.clear();
    }

    fn dismiss(&mut self, id: u64, cx: &mut Context<Shell>) {
        self.notices.retain(|n| n.id != id);
        cx.notify();
    }

    pub(super) fn with_notices(
        &self,
        content: impl IntoElement,
        short: bool,
        cx: &Context<Shell>,
    ) -> Div {
        column()
            .relative()
            .gap_0()
            .flex_1()
            .min_h_0()
            .w_full()
            .child(content)
            .when(!self.notices.is_empty(), |el| {
                el.child(self.notifications(short, cx))
            })
    }

    fn notifications(&self, short: bool, cx: &Context<Shell>) -> impl IntoElement {
        let theme = cx.theme();
        // 通知与正文分别滚动，最新结果优先；滚动范围不越过直播控制和底部导航。
        column()
            .id("notices")
            .occlude()
            .absolute()
            .top_0()
            .right_0()
            .w_full()
            .max_w(px(400.))
            .max_h(relative(1.))
            .p(px(if short { 4. } else { 10. }))
            .gap(px(8.))
            .overflow_y_scroll()
            .track_scroll(&self.notice_scroll)
            .children(self.notices.iter().rev().map(|n| {
                let id = n.id;
                let long = n.summary.is_some();
                let color = if n.warning {
                    theme.danger
                } else {
                    theme.success
                };
                let content = if n.expanded {
                    &n.text
                } else {
                    n.summary.as_ref().unwrap_or(&n.text)
                };
                row()
                    .id(("notice", id))
                    .flex_none()
                    .items_start()
                    .w_full()
                    .rounded(px(10.))
                    .shadow_lg()
                    .bg(theme.background)
                    .border_1()
                    .border_color(theme.border)
                    .p(px(if short { 6. } else { 12. }))
                    .on_hover(cx.listener(move |shell, hovered: &bool, _, cx| {
                        if let Some(n) = shell.chrome.notices.iter_mut().find(|n| n.id == id) {
                            if *hovered {
                                n.timeout = None;
                            } else {
                                n.arm(cx);
                            }
                        }
                    }))
                    .child(div().w(px(3.)).h(px(24.)).rounded_full().bg(color))
                    .child(
                        column()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .items_start()
                            .text_size(px(13.5))
                            .when(n.warning && !short, |el| {
                                el.child(heading(crate::tr("提示", "Notice")).text_color(color))
                            })
                            .child(
                                div()
                                    .id(("notice-text", id))
                                    .focusable()
                                    .tab_stop(false)
                                    .w_full()
                                    .child(selectable(content.clone()).whitespace_normal().id(
                                        if n.expanded {
                                            "notice-detail"
                                        } else {
                                            "notice-summary"
                                        },
                                    )),
                            )
                            .when(long, |el| {
                                el.child(
                                    Button::new(("notice-details", id))
                                        .ghost()
                                        .label(if n.expanded {
                                            crate::tr("收起", "Collapse")
                                        } else {
                                            crate::tr("展开详情", "Details")
                                        })
                                        .on_click(cx.listener(move |s, _, _, cx| {
                                            if let Some(n) =
                                                s.chrome.notices.iter_mut().find(|n| n.id == id)
                                            {
                                                n.expanded = !n.expanded;
                                                cx.notify();
                                            }
                                        })),
                                )
                            }),
                    )
                    .child(
                        Button::new(("dismiss", id))
                            .ghost()
                            .label(crate::tr("关闭", "Close"))
                            .on_click(cx.listener(move |s, _, _, cx| s.chrome.dismiss(id, cx))),
                    )
            }))
            .vertical_scrollbar(&self.notice_scroll)
    }
}

enum Tone {
    Off,
    Good,
    Wait,
    Live,
}

fn pill(text: &'static str, tone: Tone, cx: &App) -> Div {
    let theme = cx.theme();
    let (bg, ink) = match tone {
        Tone::Off => (surface2(cx), theme.muted_foreground),
        Tone::Good => (
            rgb(if theme.is_dark() { 0x15302a } else { 0xe3f4ec }).into(),
            theme.success,
        ),
        Tone::Wait => (
            rgb(if theme.is_dark() { 0x3a2c12 } else { 0xfdf1dc }).into(),
            theme.warning,
        ),
        Tone::Live => (theme.button_danger, theme.button_danger_foreground),
    };
    row()
        .flex_none()
        .h(px(26.))
        .gap(px(7.))
        .px(px(10.))
        .rounded_full()
        .bg(bg)
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(12.5))
        .text_color(ink)
        .child(div().size(px(7.)).rounded_full().bg(ink.opacity(0.85)))
        .child(text)
}

impl Shell {
    fn navigation(&self, bottom_width: Option<Pixels>, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let menu = if bottom_width.is_some() {
            row()
                .w_full()
                .flex_none()
                .px_2()
                .py_1()
                .border_t_1()
                .border_color(theme.border)
                .bg(theme.sidebar)
        } else {
            column().w_full()
        };
        menu.gap(px(2.))
            .children(
                Page::all()
                    .into_iter()
                    .enumerate()
                    .map(|(index, (page, label))| {
                        let current = page == self.page;
                        let button = Button::new(("page", index))
                            .ghost()
                            .accessibility_label(label)
                            .selected(current)
                            .aria_selected(current)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.sidebar_foreground);
                        let button = match bottom_width {
                            None => button
                                .h(px(38.))
                                .w_full()
                                .px(px(10.))
                                .child(div().w_full().text_size(px(14.5)).child(label)),
                            Some(width) if width < px(580.) => {
                                // 先按文字宽度分配，再平分余量；字号直接作用于按钮内容。
                                let text = if width < px(380.) {
                                    match page {
                                        Page::Studio => crate::tr("直播", "Live"),
                                        Page::Voice => crate::tr("语音", "TTS"),
                                        Page::Settings => crate::tr("设置", "Prefs"),
                                        Page::Activity => crate::tr("记录", "Logs"),
                                        _ => label,
                                    }
                                } else {
                                    label
                                };
                                button
                                    .flex_auto()
                                    .min_w_0()
                                    .h(px(44.))
                                    .px(px(1.))
                                    .when(text != label, |b| b.tooltip(label))
                                    .child(
                                        div().min_w_0().text_size(px(12.)).truncate().child(text),
                                    )
                            }
                            Some(_) => button.flex_1().min_w_0().h(px(44.)).px(px(2.)).label(label),
                        };
                        button
                            .when(current, |b| b.bg(accent_soft(cx)).text_color(theme.primary))
                            .on_click(cx.listener(move |shell, _, window, cx| {
                                window.blur(cx);
                                shell.navigate(page, cx);
                            }))
                    }),
            )
    }

    fn brand(&self, top_width: Option<Pixels>, cx: &Context<Self>) -> Div {
        let update = !self.preferences.update_url().is_empty();
        let narrow = top_width.is_some_and(|width| width < px(480.));
        let brief = top_width.is_some_and(|width| width < px(380.));
        row()
            .gap_1()
            .when(!narrow, |bar| bar.flex_wrap())
            .child(
                row()
                    .id("brand")
                    .gap_1()
                    .px(px(if narrow { 4. } else { 8. }))
                    .py(px(2.))
                    .text_size(px(15.))
                    .role(Role::Button)
                    .aria_label("Arcana World")
                    .tab_index(0)
                    .on_key_down(cx.listener(|s, e: &KeyDownEvent, window, cx| {
                        if matches!(e.keystroke.key.as_str(), "enter" | "space") {
                            cx.stop_propagation();
                            window.blur(cx);
                            s.navigate(Page::Studio, cx);
                        }
                    }))
                    .child("Arcana")
                    .when_else(
                        brief,
                        |el| el.font_weight(FontWeight::BOLD),
                        |el| el.child(div().font_weight(FontWeight::BOLD).child("World")),
                    )
                    .cursor_pointer()
                    .on_click(cx.listener(|s, _, window, cx| {
                        window.blur(cx);
                        s.navigate(Page::Studio, cx);
                    })),
            )
            .when(update, |bar| {
                let label = crate::tr("新版本", "Update");
                bar.child(
                    Button::new("new-release")
                        .ghost()
                        .when_else(
                            narrow,
                            |b| {
                                b.label("↑")
                                    .w(px(28.))
                                    .accessibility_label(label)
                                    .tooltip(label)
                            },
                            |b| b.label(label),
                        )
                        .text_color(cx.theme().warning)
                        .text_size(px(12.))
                        .px_1()
                        .on_click(
                            cx.listener(|s, _, _, cx| cx.open_url(s.preferences.update_url())),
                        ),
                )
            })
    }

    fn account_link(&self, compact: bool, cx: &Context<Self>) -> impl IntoElement {
        let account = self
            .identity
            .accounts
            .iter()
            .find(|a| self.identity.verified && a.uid == self.identity.active_uid);
        let initial = account
            .and_then(|a| a.name.chars().next())
            .unwrap_or('?')
            .to_uppercase()
            .to_string();
        let theme = cx.theme();
        row()
            .id("account")
            .rounded(px(7.))
            .cursor_pointer()
            .p(if compact { px(3.) } else { px(8.) })
            .role(Role::Button)
            .aria_label(crate::tr("账号", "Accounts"))
            .tab_index(0)
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, window, cx| {
                if matches!(e.keystroke.key.as_str(), "enter" | "space") {
                    cx.stop_propagation();
                    window.blur(cx);
                    s.navigate(Page::Accounts, cx);
                }
            }))
            .hover(|el| el.bg(surface2(cx)))
            .child(
                row()
                    .justify_center()
                    .flex_none()
                    .size(px(32.))
                    .rounded_full()
                    .bg(accent_soft(cx))
                    .text_color(theme.primary)
                    .font_weight(FontWeight::BOLD)
                    .child(initial),
            )
            .when(!compact, |el| {
                el.child(
                    column()
                        .min_w_0()
                        .gap_0()
                        .flex_1()
                        .child(
                            heading(account.map_or_else(
                                || crate::tr("未登录", "Not signed in").into(),
                                |a| a.name.clone(),
                            ))
                            .truncate()
                            .text_size(px(13.5)),
                        )
                        .child(
                            muted(account.map_or_else(
                                || crate::tr("前往账号页登录", "Open Accounts to sign in").into(),
                                |a| format!("UID {}", a.uid),
                            ))
                            .truncate()
                            .text_size(px(12.)),
                        ),
                )
            })
            .on_click(cx.listener(|s, _, window, cx| {
                window.blur(cx);
                s.navigate(Page::Accounts, cx);
            }))
    }

    fn theme_switch(&self, narrow: bool, cx: &Context<Self>) -> Div {
        row()
            .gap(px(2.))
            .p(px(3.))
            .rounded(px(7.))
            .bg(surface2(cx))
            .w(px(if narrow { 164. } else { 198. }))
            .flex_none()
            .children(THEMES.iter().enumerate().map(|(index, &(theme, label))| {
                let current = self.chrome.theme == index;
                Button::new(("theme", index))
                    .ghost()
                    .selected(current)
                    .aria_selected(current)
                    .accessibility_label(label)
                    .h(px(28.))
                    .when_else(
                        narrow,
                        |b| b.flex_auto().child(div().text_size(px(12.5)).child(label)),
                        |b| b.flex_1().label(label),
                    )
                    .px_1()
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .disabled(self.show_busy())
                    .when(current, |b| {
                        b.bg(cx.theme().background)
                            .text_color(cx.theme().primary)
                            .shadow_sm()
                    })
                    .on_click(cx.listener(move |s, _, _, cx| {
                        if !current
                            && s.submit(
                                Request {
                                    action: Action::SaveTheme as i32,
                                    theme: theme.into(),
                                    ..Default::default()
                                },
                                cx,
                            )
                        {
                            s.chrome.saving_theme = Some(index);
                        }
                    }))
            }))
    }

    fn sidebar(&self, top_width: Option<Pixels>, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        if let Some(width) = top_width {
            let narrow = width < px(480.);
            return row()
                .flex_none()
                .px(px(if narrow { 6. } else { 12. }))
                .gap(px(if narrow { 4. } else { 10. }))
                .h(px(52.))
                .w_full()
                .bg(theme.sidebar)
                .border_b_1()
                .border_color(theme.border)
                .child(self.brand(top_width, cx).flex_1())
                .child(self.account_link(true, cx))
                .child(self.theme_switch(narrow, cx));
        }
        column()
            .flex_none()
            .h_full()
            .w(px(224.))
            .px(px(12.))
            .pt(px(18.))
            .pb(px(14.))
            .border_r_1()
            .border_color(theme.border)
            .bg(theme.sidebar)
            .child(self.brand(None, cx))
            .child(self.navigation(None, cx))
            .child(div().flex_1())
            .child(
                column()
                    .gap(px(10.))
                    .child(self.account_link(false, cx))
                    .child(self.theme_switch(false, cx)),
            )
    }

    fn session_bar(&self, compact: bool, narrow: bool, short: bool, cx: &Context<Self>) -> Div {
        let live = self.room.as_ref().is_some_and(|r| r.live);
        let connected = self.obs.connected;
        let busy = self.show_busy();
        let connecting = busy && self.pending.is_some_and(|(_, a)| a == Action::ConnectObs);
        let (label, action) = if !self.identity.verified {
            (crate::tr("登录账号", "Sign in"), None)
        } else if self.room.is_none() {
            (
                crate::tr("载入直播间", "Load room"),
                Some(Action::RefreshRoom),
            )
        } else if live {
            (
                crate::tr("结束直播", "End broadcast"),
                Some(Action::StopLive),
            )
        } else {
            (crate::tr("开始直播", "Go live"), Some(Action::StartLive))
        };
        let obs_action = if connected {
            Action::DisconnectObs
        } else {
            Action::ConnectObs
        };
        let obs_text = if connecting {
            crate::tr("OBS 连接中…", "OBS connecting…")
        } else if self.obs.reconnecting {
            crate::tr("OBS 重连中", "OBS reconnecting")
        } else if self.obs.active {
            crate::tr("OBS 推流中", "OBS streaming")
        } else if connected {
            crate::tr("OBS 已连接", "OBS connected")
        } else {
            crate::tr("OBS 未连接", "OBS offline")
        };
        let obs_tone = if connecting || self.obs.reconnecting {
            Tone::Wait
        } else if connected {
            Tone::Good
        } else {
            Tone::Off
        };
        let can_cancel = busy
            && !self.canceling
            && self.pending.is_some_and(|(_, a)| {
                !matches!(
                    a,
                    Action::Initialize
                        | Action::PollLogin
                        | Action::LoginLink
                        | Action::CancelLogin
                        | Action::CancelCover
                        | Action::SaveTheme
                )
            });
        row()
            .flex_none()
            .min_h(px(60.))
            .w_full()
            .px(px(if compact { 12. } else { 22. }))
            .gap(px(10.))
            .when(compact, |bar| bar.flex_wrap().py_2().gap_y_1())
            .when(short, |bar| bar.min_h_0().py_1())
            .bg(cx.theme().background)
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                row()
                    .gap(px(6.))
                    .flex_none()
                    .when(compact, |el| el.flex_1().flex_wrap())
                    .when(narrow, |el| el.flex_none().w_full())
                    .child(pill(
                        if live {
                            crate::tr("直播中", "LIVE")
                        } else if self.room.is_some() {
                            crate::tr("未开播", "Off air")
                        } else {
                            crate::tr("房间未载入", "No room")
                        },
                        if live { Tone::Live } else { Tone::Off },
                        cx,
                    ))
                    .child(pill(obs_text, obs_tone, cx))
                    .child(pill(
                        if self.chat.connected {
                            crate::tr("弹幕已连接", "Chat connected")
                        } else {
                            crate::tr("弹幕未连接", "Chat offline")
                        },
                        if self.chat.connected {
                            Tone::Good
                        } else {
                            Tone::Off
                        },
                        cx,
                    )),
            )
            .when(!compact, |bar| {
                bar.child(muted(self.status.clone()).min_w_0().flex_1().truncate())
            })
            .when(can_cancel && !compact, |bar| {
                bar.child(self.cancel_button(cx))
            })
            .child(
                row()
                    .gap(px(8.))
                    .flex_none()
                    .when(narrow, |el| el.flex_1())
                    .child(
                        button(
                            "obs-action",
                            if connecting {
                                crate::tr("连接中…", "Connecting…")
                            } else {
                                crate::action_label(obs_action)
                            },
                        )
                        .when(narrow, |b| b.flex_1().px_1())
                        .disabled(busy)
                        .on_click(cx.listener(move |s, _, window, cx| {
                            s.open_action(obs_action, window, cx)
                        })),
                    )
                    .child(
                        button("live-action", label)
                            .when_else(narrow, |b| b.flex_1().px_1(), |b| b.min_w(px(128.)))
                            .disabled(action.is_some() && busy)
                            .when_else(live, |b| b.danger(), |b| b.primary())
                            .on_click(cx.listener(move |s, _, window, cx| {
                                if let Some(action) = action {
                                    s.open_action(action, window, cx);
                                } else {
                                    window.blur(cx);
                                    s.navigate(Page::Accounts, cx);
                                }
                            })),
                    ),
            )
            .when(compact && (!short || busy), |bar| {
                bar.child(
                    row()
                        .w_full()
                        .h(px(24.))
                        .child(muted(self.status.clone()).min_w_0().flex_1().truncate())
                        .when(can_cancel, |line| line.child(self.cancel_button(cx))),
                )
            })
    }

    // 清除期间会话正在关闭，失败后也不能再向旧会话提交操作。
    fn erase_view(&self, cx: &Context<Self>) -> Div {
        let content = if let Some(error) = &self.erase_error {
            card(cx)
                .max_h(relative(1.))
                .child(page_header(
                    crate::tr("数据清除未完成", "Data removal incomplete"),
                    "",
                ))
                .child(
                    div()
                        .id("erase-error")
                        .focusable()
                        .min_h_0()
                        .overflow_y_scrollbar()
                        .child(selectable(error.clone()).whitespace_normal())
                        .child(
                            muted(crate::tr(
                                "处理上述问题后，请重新打开应用再试。",
                                "Resolve the issue, then reopen the app and try again.",
                            ))
                            .mt_3(),
                        ),
                )
                .child(
                    row().justify_end().flex_none().child(
                        button("erase-quit", crate::tr("退出", "Quit"))
                            .primary()
                            .on_click(|_, _, cx| cx.quit()),
                    ),
                )
        } else {
            card(cx).child(page_header(
                crate::tr("正在清除应用数据…", "Erasing application data…"),
                crate::tr("完成后将自动退出。", "The app will quit when finished."),
            ))
        };
        column()
            .size_full()
            .bg(cx.theme().muted)
            .text_color(cx.theme().foreground)
            .p_4()
            .items_center()
            .justify_center()
            .child(content.max_w(px(520.)))
    }

    fn cancel_button(&self, cx: &Context<Self>) -> Button {
        button("cancel-command", crate::tr("取消", "Cancel"))
            .ghost()
            .h(px(24.))
            .px_1()
            .on_click(cx.listener(|s, _, _, cx| s.request(Action::Cancel, cx)))
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.erasing() || self.erase_error.is_some() {
            return self.erase_view(cx);
        }
        let size = window.viewport_size();
        let compact = size.width <= px(900.);
        let chat = self.page == Page::Chat;
        let fixed = matches!(self.page, Page::Chat | Page::Activity);
        let short = size.height < crate::chat::SHORT_HEIGHT;
        let page = match self.page {
            Page::Studio => self.studio(window, cx),
            Page::Chat => self.chat(short, window, cx),
            Page::Overlay | Page::Voice => self.outputs(window, cx),
            Page::Activity => self.activity_view(size.width, short, cx).into_any_element(),
            Page::Accounts => self.accounts(window, cx),
            Page::Settings => self.settings(window, cx),
            Page::Guide => self.guide(window, cx),
        };
        let body = div()
            .w_full()
            .max_w(px(if chat { 1400. } else { 1240. }))
            .when_else(
                compact,
                |el| el.px(px(14.)).py(px(16.)),
                |el| el.p(px(24.)).pb(px(if chat { 20. } else { 32. })),
            )
            .when(fixed, |el| el.h_full())
            .when(short && self.page == Page::Activity, |el| el.p_2())
            .when(chat && compact, |el| el.p_0())
            .child(page);
        let content = div()
            .id("page-scroll")
            // 只读文本拖选后也需要焦点，才能由 Root 处理复制；子控件优先获得焦点。
            .focusable()
            .tab_stop(false)
            .flex()
            .justify_center()
            .items_start()
            .flex_1()
            .min_h_0()
            .w_full()
            .when(!fixed, |el| {
                el.overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .vertical_scrollbar(&self.scroll)
            })
            .child(body);
        let workspace = column()
            .gap_0()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .w_full()
            .h_full()
            .child(self.session_bar(
                compact,
                size.width <= px(620.),
                short && (fixed || self.status.is_empty()),
                cx,
            ))
            .child(if self.page == Page::Activity {
                content.into_any_element()
            } else {
                self.chrome
                    .with_notices(content, short, cx)
                    .into_any_element()
            });
        div()
            .relative()
            .size_full()
            .flex()
            .gap_0()
            .bg(cx.theme().muted)
            .text_color(cx.theme().foreground)
            .text_size(px(14.5))
            .line_height(px(21.75))
            .when_else(compact, |el| el.flex_col(), |el| el.flex_row())
            // 极矮的紧凑窗口保留底部导航和直播控制，给固定视口的列表留出空间。
            .when(
                !compact || !fixed || size.height >= crate::chat::MINIMAL_HEIGHT,
                |el| el.child(self.sidebar(compact.then_some(size.width), cx)),
            )
            .child(workspace)
            .when(compact, |el| {
                el.child(self.navigation(Some(size.width), cx))
            })
    }
}
