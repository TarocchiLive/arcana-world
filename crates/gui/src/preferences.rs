mod guide;

use std::{cell::OnceCell, collections::VecDeque};

use crate::{Action, Page, Shell, ui::*};
use gpui_kit::{
    assets::IconName as I,
    component::{
        ActiveTheme, Disableable, WindowExt,
        button::{ButtonVariant, ButtonVariants},
        input::{Input, InputEvent, InputState, NumberInput},
        switch::Switch,
    },
    prelude::*,
    *,
};

const CONNECTIONS: usize = 0;
const BEHAVIOR: usize = 1;
const UPDATES: usize = 2;
const MAINTENANCE: usize = 3;
const ACTIVITY: usize = 4;
const CLEAR_CONFIRMATION: &str = "arcanaworldclear";

struct ConnectionInputs {
    obs_url: Entity<InputState>,
    proxy: Entity<InputState>,
    broadcast_addr: Entity<InputState>,
}

pub(super) struct Preferences {
    tab: usize,
    connections: OnceCell<ConnectionInputs>,
    auto_connect: bool,
    auto_stream: bool,
    protocol: usize,
    broadcast: bool,
    listen: bool,
    other_events: bool,
    chat_limit: OnceCell<Entity<InputState>>,
    stop_obs: bool,
    stop_live: bool,
    check_updates: bool,
    clear_confirmation: OnceCell<(Entity<InputState>, Subscription)>,
    paused_activity: Option<VecDeque<SharedString>>,
    guide: Option<guide::Guide>,
}

impl Preferences {
    pub(super) fn new() -> Self {
        Self {
            tab: CONNECTIONS,
            connections: OnceCell::new(),
            auto_connect: true,
            auto_stream: true,
            protocol: 0,
            broadcast: false,
            listen: true,
            other_events: false,
            chat_limit: OnceCell::new(),
            stop_obs: true,
            stop_live: true,
            check_updates: true,
            clear_confirmation: OnceCell::new(),
            paused_activity: None,
            guide: None,
        }
    }

    pub(super) fn open_connections(&mut self) {
        self.tab = CONNECTIONS;
    }

    fn toggle(
        &mut self,
        label: &'static str,
        hint: &'static str,
        value: fn(&mut Self) -> &mut bool,
        cx: &Context<Shell>,
    ) -> Div {
        setting(
            label,
            hint,
            Switch::new(label)
                .accessibility_label(label)
                .checked(*value(self))
                .on_change(cx.listener(move |shell, checked: &bool, _, cx| {
                    *value(&mut shell.preferences) = *checked;
                    cx.notify();
                })),
        )
    }

    fn connections(&mut self, window: &mut Window, cx: &mut Context<Shell>) -> Div {
        let fields = self.connections.get_or_init(|| ConnectionInputs {
            obs_url: cx.new(|cx| InputState::new(window, cx).default_value("ws://127.0.0.1:4455")),
            proxy: input("例如 http://127.0.0.1:7890", window, cx),
            broadcast_addr: cx
                .new(|cx| InputState::new(window, cx).default_value("127.0.0.1:7391")),
        });
        let obs_url = Input::new(&fields.obs_url);
        let proxy = Input::new(&fields.proxy).cleanable(true);
        let broadcast_addr = Input::new(&fields.broadcast_addr).disabled(!self.broadcast);
        let protocol = tabs(
            "settings-protocol",
            &["RTMP", "RTMPSRT", "SRT 优先", "仅 SRT"],
            self.protocol,
            cx,
            |shell, index, _| shell.preferences.protocol = index,
        );
        let protocol_hint = match self.protocol {
            1 => "需安装 libsrt 1.5。OBS 与本应用须在同一台电脑上，并保持连接。",
            2 => "直播间未提供 SRT 地址时，自动改用 RTMP。",
            3 => "直播间未提供 SRT 地址时将无法推流，不会切换到 RTMP。",
            _ => "默认协议，适合大多数直播间。",
        };
        column()
            .flex_none()
            .child(
                card(cx)
                    .child(section(I::Monitor, "OBS Studio"))
                    .child(field("WebSocket 地址", obs_url))
                    .child(setting(
                        "OBS 密码",
                        "使用 OBS 的服务器密码，不是 B 站密码。",
                        badge("预览不接受密码"),
                    ))
                    .child(self.toggle(
                        "自动连接 OBS",
                        "启动时连接，开播前若未连接则再试一次。",
                        |p| &mut p.auto_connect,
                        cx,
                    ))
                    .child(self.toggle(
                        "开播时自动推流",
                        "关闭后需在 OBS 中手动开始推流。",
                        |p| &mut p.auto_stream,
                        cx,
                    ))
                    .child(setting("推流协议", "", protocol))
                    .child(muted(protocol_hint)),
            )
            .child(
                card(cx)
                    .child(section(I::Network, "网络代理"))
                    .child(field("HTTP、HTTPS 或 SOCKS5 地址", proxy))
                    .child(muted(
                        "留空使用系统环境变量，输入 direct 直连。请勿填写账号或密码。",
                    )),
            )
            .child(
                card(cx)
                    .child(section(I::Radio, "WebSocket 广播"))
                    .child(self.toggle(
                        "启用广播",
                        "向浏览器源或脚本转发弹幕和礼物等事件。",
                        |p| &mut p.broadcast,
                        cx,
                    ))
                    .child(field("监听地址（IP:端口）", broadcast_addr))
                    .child(setting(
                        "访问令牌",
                        "建议启用验证，防止其他网页读取广播内容。",
                        badge("预览不接受令牌"),
                    ))
                    .when(self.broadcast && !self.listen, |card| {
                        card.child(muted("「行为」中的「接收弹幕」已关闭，广播将没有新事件。"))
                    }),
            )
    }

    fn behavior(&mut self, window: &mut Window, cx: &mut Context<Shell>) -> Div {
        let limit = NumberInput::new(self.chat_limit.get_or_init(|| {
            cx.new(|cx| {
                InputState::new(window, cx)
                    .default_value("30")
                    .min(1.)
                    .max(1000.)
                    .validate(|value, _| value.bytes().all(|c| c.is_ascii_digit()))
            })
        }));
        column()
            .flex_none()
            .child(
                card(cx)
                    .child(section(I::MessagesSquare, "弹幕"))
                    .child(self.toggle(
                        "接收弹幕",
                        "关闭后，浮层、语音播报和广播也将收不到新消息。",
                        |p| &mut p.listen,
                        cx,
                    ))
                    .child(self.toggle(
                        "显示其他事件",
                        "包括分享、抽奖和 PK 进展等消息。",
                        |p| &mut p.other_events,
                        cx,
                    ))
                    .child(setting(
                        "保留消息数",
                        "实时列表保留 1 至 1000 条消息，不影响本地历史。",
                        limit
                            .accessibility_label("保留消息数")
                            .placeholder("1–1000")
                            .w(px(148.)),
                    )),
            )
            .child(
                card(cx)
                    .child(section(I::LogOut, "退出应用时"))
                    .child(self.toggle(
                        "停止 OBS 推流",
                        "不会关闭 OBS Studio。",
                        |p| &mut p.stop_obs,
                        cx,
                    ))
                    .child(self.toggle(
                        "关闭直播间",
                        "结束 B 站直播，与停止推流分别控制。",
                        |p| &mut p.stop_live,
                        cx,
                    )),
            )
    }

    fn maintenance(&self, window: &mut Window, cx: &mut Context<Shell>) -> Div {
        let (confirmation, _) = self.clear_confirmation.get_or_init(|| {
            let state = input("输入 arcanaworldclear 确认", window, cx);
            let subscription = cx.subscribe(&state, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            });
            (state, subscription)
        });
        let confirmation = confirmation.clone();
        let confirmed = &*confirmation.read(cx).value() == CLEAR_CONFIRMATION;
        column()
            .flex_none()
            .child(
                card(cx)
                    .child(section(I::RefreshCcw, "恢复默认设置"))
                    .child(setting(
                        "重置应用偏好、浮层和语音播报",
                        "保留账号、OBS 配置、屏蔽词和本地模型。",
                        button("settings-reset", "恢复默认设置").on_click(cx.listener(|_, _, window, cx| {
                            let shell = cx.entity();
                            window.open_alert_dialog(cx, move |dialog, _, _| {
                                let shell = shell.clone();
                                dialog.confirm().centered()
                                    .title("恢复默认设置？")
                                    .description("恢复默认设置会停止浮层与播报。当前为预览，不会修改本地数据。")
                                    .cancel_text("取消")
                                    .ok_text("确认重置")
                                    .ok_variant(ButtonVariant::Danger)
                                    .on_ok(move |_, _, cx| {
                                        shell.update(cx, |shell, cx| shell.request(Action::ResetSettings, cx));
                                        true
                                    })
                            });
                        })),
                    )),
            )
            .child(
                card(cx)
                    .child(section(I::TriangleAlert, "清除应用数据"))
                    .child(muted("清除范围包括设置、登录信息、弹幕历史、日志和模板。请先备份；本地语音模型会保留。"))
                    .child(row().child(muted("请输入以下文字确认：")).child(badge(CLEAR_CONFIRMATION)))
                    .child(row()
                        .child(div().flex_1().min_w_0().child(Input::new(&confirmation).cleanable(true)))
                        .child(button("settings-clear-data", "清除应用数据").danger().disabled(!confirmed)
                            .on_click(cx.listener(move |shell, _, window, cx| {
                                confirmation.update(cx, |state, cx| state.set_value("", window, cx));
                                shell.request(Action::ClearData, cx);
                            })))),
            )
    }
}

fn section(name: I, title: &'static str) -> Div {
    row().child(icon(name)).child(heading(title))
}

impl Shell {
    pub(super) fn settings(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let tab = self.preferences.tab;
        let navigation = tabs(
            "settings-tabs",
            &["连接", "行为", "更新", "维护", "操作记录"],
            tab,
            cx,
            |shell, index, _| shell.preferences.tab = index,
        );
        let content = match tab {
            CONNECTIONS => self.preferences.connections(window, cx),
            BEHAVIOR => self.preferences.behavior(window, cx),
            UPDATES => card(cx)
                .child(
                    row()
                        .justify_between()
                        .child(section(I::Download, "Arcana World"))
                        .child(badge(self.version.clone())),
                )
                .child(self.preferences.toggle(
                    "启动时检查更新",
                    "只查询最新稳定版，不会自动下载或安装。",
                    |p| &mut p.check_updates,
                    cx,
                ))
                .child(setting(
                    "手动检查",
                    "从 GitHub 获取发布信息。",
                    button("settings-check-update", "立即检查").on_click(
                        cx.listener(|shell, _, _, cx| shell.request(Action::CheckUpdate, cx)),
                    ),
                )),
            MAINTENANCE => self.preferences.maintenance(window, cx),
            ACTIVITY => self.activity_view(cx),
            _ => unreachable!(),
        };
        column()
            .w_full()
            .flex_none()
            .child(navigation)
            .when(tab != ACTIVITY, |page| {
                page.child(
                    row()
                        .justify_between()
                        .child(muted("仅供预览，修改不会保存，也不会影响直播或本地数据。"))
                        .when(tab != MAINTENANCE, |bar| {
                            bar.child(button("settings-save", "保存设置").primary().on_click(
                                cx.listener(|shell, _, _, cx| {
                                    shell.request(Action::SaveSettings, cx)
                                }),
                            ))
                        }),
                )
            })
            .child(content)
            .into_any_element()
    }

    fn visible_activity(&self) -> &VecDeque<SharedString> {
        self.preferences
            .paused_activity
            .as_ref()
            .unwrap_or(&self.activity)
    }

    fn activity_view(&self, cx: &Context<Self>) -> Div {
        let paused = self.preferences.paused_activity.is_some();
        let records = self.visible_activity();
        card(cx)
            .child(
                row()
                    .justify_between()
                    .child(section(I::Activity, "本次运行"))
                    .child(
                        row()
                            .child(
                                button(
                                    "activity-pause",
                                    if paused {
                                        "恢复更新"
                                    } else {
                                        "暂停更新"
                                    },
                                )
                                .on_click(cx.listener(
                                    |shell, _, _, cx| {
                                        let snapshot = &mut shell.preferences.paused_activity;
                                        *snapshot =
                                            snapshot.is_none().then(|| shell.activity.clone());
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(
                                button("activity-copy", "复制记录")
                                    .disabled(records.is_empty())
                                    .on_click(cx.listener(|shell, _, _, cx| {
                                        let mut text = String::new();
                                        for entry in shell.visible_activity() {
                                            if !text.is_empty() {
                                                text.push('\n');
                                            }
                                            text.push_str(entry);
                                        }
                                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                                        shell.notice(
                                            "已复制当前显示的记录，分享前请检查隐私信息。",
                                            cx,
                                        );
                                    })),
                            ),
                    ),
            )
            .child(muted(if paused {
                "显示已暂停，恢复后可查看新记录。"
            } else {
                "最新记录在上方，分享前请检查隐私信息。"
            }))
            .when(records.is_empty(), |panel| {
                panel.child(muted("暂无操作记录。"))
            })
            .children(records.iter().map(|entry| {
                div()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .pt(px(10.))
                    .child(entry.clone())
            }))
    }

    pub(super) fn accounts(&mut self, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        column()
            .w_full()
            .flex_none()
            .child(
                card(cx)
                    .child(row().justify_between().child(section(I::Users, "已保存账号")).child(badge("预览")))
                    .child(column().items_center().py(px(36.)).gap(px(12.))
                        .child(div().rounded_full().p(px(16.)).bg(cx.theme().muted).child(icon(I::UserRound)))
                        .child(heading("暂无可用账号"))
                        .child(muted("此处不读取已保存的账号，也不会生成登录二维码。"))
                        .child(row().mt(px(6.))
                            .child(button("accounts-login", "扫码登录").icon(icon(I::QrCode)).primary()
                                .on_click(cx.listener(|shell, _, window, cx| shell.open_action(Action::Login, window, cx))))
                            .child(button("accounts-help", "登录帮助").ghost()
                                .on_click(cx.listener(|shell, _, window, cx| {
                                    shell.preferences.guide.get_or_insert_with(|| guide::Guide::new(window, cx)).show_login(window, cx);
                                    shell.navigate(Page::Guide, cx);
                                }))))),
            )
            .child(card(cx)
                .child(section(I::ShieldCheck, "账号与安全"))
                .child(muted("请用哔哩哔哩手机客户端扫码并确认登录。不要分享二维码、验证链接或登录凭据。"))
                .child(muted("不同账号的直播间状态彼此独立。切换或移除账号前，请先核对昵称和 UID。")))
            .into_any_element()
    }
}
