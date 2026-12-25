use crate::{Action, Page, Shell, ui::*};
use gpui_kit::{
    assets::IconName as I,
    component::{
        ActiveTheme,
        button::{Button, ButtonVariants},
        input::{Input, InputEvent, InputState},
    },
    prelude::*,
    *,
};

pub(super) struct Studio {
    title: Entity<InputState>,
    announcement: Entity<InputState>,
    tags: Entity<InputState>,
    delay: Entity<InputState>,
    filter: usize,
    blocked: [Entity<InputState>; 2],
    chat: std::cell::OnceCell<ChatInputs>,
    channel: usize,
    members: usize,
    mute_duration: usize,
    paused: bool,
}

struct ChatInputs {
    message: Entity<InputState>,
    search: Entity<InputState>,
    _send: Subscription,
}

impl ChatInputs {
    fn new(window: &mut Window, cx: &mut Context<Shell>) -> Self {
        let message = input("发条弹幕…", window, cx);
        let send = cx.subscribe(&message, |shell, input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                shell.send_chat(&input, cx);
            }
        });
        Self {
            message,
            search: input("搜索昵称或 UID", window, cx),
            _send: send,
        }
    }
}

impl Studio {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Shell>) -> Self {
        Self {
            title: input("给这场直播起个标题", window, cx),
            announcement: input("向观众介绍今天的直播内容", window, cx),
            tags: input("输入标签，用逗号分隔", window, cx),
            delay: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("秒")
                    .validate(|value, _| {
                        value.is_empty()
                            || value.bytes().all(|c| c.is_ascii_digit())
                                && value.parse::<u32>().is_ok()
                    })
            }),
            filter: 0,
            blocked: std::array::from_fn(|_| input("输入屏蔽词", window, cx)),
            chat: Default::default(),
            channel: 0,
            members: 0,
            mute_duration: 0,
            paused: false,
        }
    }
}

impl Shell {
    fn control(&self, action: Action, glyph: I, cx: &Context<Self>) -> Button {
        button(action.label(), action.label())
            .icon(icon(glyph))
            .on_click(
                cx.listener(move |shell, _, window, cx| shell.open_action(action, window, cx)),
            )
    }

    pub(super) fn studio(&self, cx: &mut Context<Self>) -> AnyElement {
        let studio = &self.studio;
        let room = card(cx)
            .child(
                row()
                    .justify_between()
                    .child(heading("直播间信息"))
                    .child(self.control(Action::RefreshRoom, I::RefreshCw, cx).ghost()),
            )
            .child(field("直播标题", Input::new(&studio.title)))
            .child(
                row()
                    .flex_wrap()
                    .child(self.control(Action::Category, I::LayoutGrid, cx))
                    .child(self.control(Action::Cover, I::Image, cx))
                    .child(self.control(Action::StreamInfo, I::KeyRound, cx)),
            )
            .child(field("公告", Input::new(&studio.announcement)))
            .child(field("房间标签", Input::new(&studio.tags)))
            .child(setting(
                "直播延时（秒）",
                "",
                div().w(px(110.)).child(Input::new(&studio.delay)),
            ))
            .child(
                row()
                    .justify_end()
                    .child(self.control(Action::SaveRoom, I::Check, cx).primary()),
            );
        let blocklist = card(cx)
            .child(heading("屏蔽词"))
            .child(tabs(
                "filter",
                &["全局屏蔽词", "播报屏蔽词"],
                studio.filter,
                cx,
                |shell, i, _| shell.studio.filter = i,
            ))
            .child(
                row()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(&studio.blocked[studio.filter])),
                    )
                    .child(self.control(Action::SaveBlocklist, I::Check, cx)),
            );
        let welcome = card(cx)
            .gap_2()
            .bg(cx.theme().primary.opacity(0.1))
            .border_color(cx.theme().primary.opacity(0.18))
            .child(muted("BILIBILI LIVE"))
            .child(heading("准备开播").text_size(px(22.)))
            .child(muted("尚未绑定直播间"))
            .child(
                row()
                    .mt_2()
                    .child(self.control(Action::Login, I::QrCode, cx).primary()),
            );
        let checklist = card(cx).child(heading("开播准备")).children(
            [
                ("登录账号", Page::Accounts),
                ("设置房间信息", Page::Studio),
                ("配置 OBS", Page::Settings),
            ]
            .into_iter()
            .enumerate()
            .map(|(index, (label, page))| {
                let hover = cx.theme().muted;
                row()
                    .id(("check", index))
                    .rounded_md()
                    .py_1()
                    .cursor_pointer()
                    .hover(move |el| el.bg(hover))
                    .child(icon(I::Circle).text_color(cx.theme().muted_foreground))
                    .child(div().flex_1().child(label))
                    .child(icon(I::ChevronRight))
                    .on_click(cx.listener(move |shell, _, window, cx| {
                        if page == Page::Settings {
                            shell.preferences.open_connections();
                        }
                        shell.navigate(page, cx);
                        if page == Page::Studio {
                            shell.studio.title.focus_handle(cx).focus(window, cx);
                        }
                    }))
            }),
        );
        let obs = card(cx)
            .child(
                row()
                    .justify_between()
                    .child(heading("OBS Studio"))
                    .child(badge("未连接")),
            )
            .child(muted("通过 WebSocket 控制推流"))
            .child(
                row()
                    .flex_wrap()
                    .child(self.control(Action::ConnectObs, I::Plug, cx))
                    .child(button("obs-config", "配置").ghost().on_click(cx.listener(
                        |shell, _, _, cx| {
                            shell.preferences.open_connections();
                            shell.navigate(Page::Settings, cx);
                        },
                    ))),
            );
        row()
            .w_full()
            .items_start()
            .gap_4()
            .child(column().min_w_0().flex_1().child(room).child(blocklist))
            .child(
                column()
                    .w(px(308.))
                    .flex_none()
                    .child(welcome)
                    .child(checklist)
                    .child(obs),
            )
            .into_any_element()
    }

    fn send_chat(&mut self, message: &Entity<InputState>, cx: &mut Context<Self>) {
        if message.read(cx).value().trim().is_empty() {
            self.notice("请输入弹幕内容", cx);
        } else {
            self.request(Action::SendChat, cx);
        }
    }

    pub(super) fn chat(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let studio = &self.studio;
        let inputs = studio.chat.get_or_init(|| ChatInputs::new(window, cx));
        let message = inputs.message.clone();
        let search = inputs.search.clone();
        let timeline = card(cx)
            .child(
                row().justify_between().child(heading("实时消息")).child(
                    button(
                        "pause-chat",
                        if studio.paused {
                            "恢复滚动"
                        } else {
                            "暂停滚动"
                        },
                    )
                    .icon(icon(if studio.paused { I::Play } else { I::Pause }))
                    .ghost()
                    .on_click(cx.listener(|shell, _, _, cx| {
                        shell.studio.paused = !shell.studio.paused;
                        cx.notify();
                    })),
                ),
            )
            .child(tabs(
                "channel",
                &["全部", "弹幕", "礼物", "醒目留言", "进场"],
                studio.channel,
                cx,
                |shell, i, _| shell.studio.channel = i,
            ))
            .child(
                column()
                    .h(px(318.))
                    .bg(cx.theme().muted)
                    .rounded_lg()
                    .items_center()
                    .justify_center()
                    .child(
                        icon(I::MessagesSquare)
                            .size(px(34.))
                            .text_color(cx.theme().primary),
                    )
                    .child(heading("尚未连接直播间"))
                    .child(muted("连接后可在这里查看实时互动"))
                    .child(self.control(Action::ConnectChat, I::Radio, cx)),
            )
            .child(
                row()
                    .child(div().min_w_0().flex_1().child(Input::new(&message)))
                    .child(
                        button("send", "发送")
                            .primary()
                            .icon(icon(I::Send))
                            .on_click(
                                cx.listener(move |shell, _, _, cx| shell.send_chat(&message, cx)),
                            ),
                    ),
            );
        let people = card(cx)
            .child(
                row().justify_between().child(heading("观众管理")).child(
                    self.control(Action::RefreshMembers, I::RefreshCw, cx)
                        .ghost(),
                ),
            )
            .child(tabs(
                "members",
                &["在线", "大航海", "房管", "黑名单", "禁言"],
                studio.members,
                cx,
                |shell, i, _| shell.studio.members = i,
            ))
            .child(
                row()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(&search).cleanable(true)),
                    )
                    .child(
                        Button::new("search-member")
                            .icon(I::Search)
                            .tooltip("查找观众")
                            .accessibility_label("查找观众")
                            .on_click(cx.listener(move |shell, _, _, cx| {
                                if search.read(cx).value().trim().is_empty() {
                                    shell.notice("请输入昵称或 UID", cx);
                                } else {
                                    shell.request(Action::SearchMember, cx);
                                }
                            })),
                    ),
            )
            .child(
                column()
                    .h(px(220.))
                    .items_center()
                    .justify_center()
                    .child(icon(I::Users))
                    .child(muted(
                        [
                            "暂无在线观众",
                            "暂无大航海成员",
                            "暂无房管记录",
                            "暂无黑名单记录",
                            "暂无禁言记录",
                        ][studio.members],
                    )),
            )
            .when(studio.members == 4, |panel| {
                panel.child(field(
                    "禁言时长",
                    tabs(
                        "mute-duration",
                        &["1 小时", "24 小时", "永久"],
                        studio.mute_duration,
                        cx,
                        |shell, i, _| shell.studio.mute_duration = i,
                    ),
                ))
            })
            .when_some(
                match studio.members {
                    2 => Some(Action::AddModerator),
                    3 => Some(Action::Block),
                    4 => Some(Action::Mute),
                    _ => None,
                },
                |panel, action| {
                    let search = inputs.search.clone();
                    panel.child(
                        button(
                            "moderate",
                            if action == Action::Mute {
                                "禁言观众"
                            } else {
                                action.label()
                            },
                        )
                        .on_click(cx.listener(
                            move |shell, _, window, cx| {
                                if search.read(cx).value().trim().is_empty() {
                                    shell.notice("请先输入要管理的昵称或 UID", cx);
                                    search.focus_handle(cx).focus(window, cx);
                                    return;
                                }
                                shell.open_action(action, window, cx);
                            },
                        )),
                    )
                },
            )
            .child(muted("选择观众后可查看资料、设置房管或禁言。"));
        row()
            .w_full()
            .items_start()
            .gap_4()
            .child(div().flex_1().min_w_0().child(timeline))
            .child(div().w(px(360.)).flex_none().child(people))
            .into_any_element()
    }
}
