use super::*;
use arcana_bridge::Settings;
use gpui_kit::component::{
    IndexPath, Rope,
    input::{InputContentType, NumberInput},
    select::{Select, SelectEvent, SelectState},
    switch::Switch,
};

static PROTOCOLS: std::sync::LazyLock<[(&'static str, &'static str); 4]> =
    std::sync::LazyLock::new(|| {
        [
            ("rtmp", "RTMP"),
            ("rtmpsrt", "RTMPSRT"),
            (
                "srt-fallback",
                crate::tr(
                    "SRT 优先，无 SRT 时退回 RTMP",
                    "Prefer SRT, fall back to RTMP if unavailable",
                ),
            ),
            (
                "srt",
                crate::tr(
                    "仅 SRT（不支持时报告错误）",
                    "SRT only (report error if unsupported)",
                ),
            ),
        ]
    });

fn protocol_index(settings: &Settings) -> Option<IndexPath> {
    PROTOCOLS
        .iter()
        .position(|(id, _)| *id == settings.protocol)
        .map(IndexPath::new)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Field {
    Address,
    Password,
    Proxy,
    BroadcastAddress,
    Token,
    Limit,
}

impl Field {
    fn label(self, settings: &Settings) -> &'static str {
        match self {
            Self::Address => crate::tr("OBS WebSocket 地址", "OBS WebSocket address"),
            Self::Password => crate::tr("OBS 密码", "OBS password"),
            Self::Proxy if settings.proxy_hidden => {
                crate::tr("网络代理（已隐藏）", "Network proxy (hidden)")
            }
            Self::Proxy => crate::tr("网络代理", "Network proxy"),
            Self::BroadcastAddress => crate::tr("监听地址（IP:端口）", "Listen address (IP:port)"),
            Self::Token => crate::tr("访问令牌", "Access token"),
            Self::Limit => crate::tr("保留消息数", "Message limit"),
        }
    }

    fn value(self, settings: &Settings) -> String {
        match self {
            Self::Address => settings.obs_url.clone(),
            Self::Password | Self::Token => String::new(),
            Self::Proxy => settings.proxy.clone(),
            Self::BroadcastAddress => settings.broadcast_addr.clone(),
            Self::Limit => settings.chat_limit.to_string(),
        }
    }

    fn secret(self) -> bool {
        matches!(self, Self::Password | Self::Token)
    }
}

struct Editor {
    input: Entity<InputState>,
    confirmed: Rope,
    dirty: bool,
    _subscription: Subscription,
}

impl Editor {
    fn new(key: Field, settings: &Settings, window: &mut Window, cx: &mut Context<Shell>) -> Self {
        let input = cx.new(|cx| {
            let state = InputState::new(window, cx).default_value(key.value(settings));
            match key {
                Field::Address => state.placeholder("ws://127.0.0.1:4455"),
                Field::BroadcastAddress => state.placeholder("127.0.0.1:7391"),
                Field::Proxy if !settings.proxy_hidden => state.placeholder(crate::tr(
                    "留空使用系统代理，输入 direct 直连",
                    "Blank for system proxy, direct to bypass",
                )),
                Field::Limit => state
                    .min(1.)
                    .max(1000.)
                    .step(1.)
                    .validate(|value, _| value.bytes().all(|c| c.is_ascii_digit())),
                _ => state
                    .masked(key.secret())
                    .placeholder(crate::tr("输入新值以替换", "Enter a new value to replace")),
            }
        });
        let subscription = cx.subscribe(
            &input,
            move |shell, _, event: &InputEvent, cx| match event {
                InputEvent::Change => {
                    // 输入框自己绘制文字，只有保存和撤销按钮显隐变化时才重建页面。
                    let draft = shell.preferences.draft.as_mut().unwrap();
                    let editor = draft.editors[key as usize].as_mut().unwrap();
                    let dirty = editor.changed(cx);
                    if editor.dirty != dirty {
                        editor.dirty = dirty;
                        cx.notify();
                    }
                }
                InputEvent::PressEnter { .. } => shell.commit_field(key, false, cx),
                InputEvent::Blur if key == Field::Limit => shell.commit_field(key, false, cx),
                _ => {}
            },
        );
        Self {
            confirmed: input.read(cx).text().clone(),
            dirty: false,
            input,
            _subscription: subscription,
        }
    }

    fn changed(&self, cx: &App) -> bool {
        self.input.read(cx).text() != &self.confirmed
    }

    fn restore(&mut self, key: Field, settings: &Settings, window: &mut Window, cx: &mut App) {
        // set_value 同时清除撤销历史，保存后的密码不能再用 Ctrl+Z 取回。
        self.input.update(cx, |state, cx| {
            state.set_value(key.value(settings), window, cx);
        });
        self.confirmed = self.input.read(cx).text().clone();
        self.dirty = false;
    }
}

// 直播台与设置共用编辑器。每次只把当前字段叠加到最后一次成功的快照上，
// 未保存的文本不会被其他开关顺带提交，也不会被无关回执覆盖。
pub(super) struct Draft {
    pub(super) settings: Settings,
    editors: [Option<Editor>; 6],
    submitted: Option<Field>,
    protocol: Entity<SelectState<Vec<&'static str>>>,
    _protocol_subscription: Subscription,
}

impl Draft {
    pub(super) fn new(settings: Settings, window: &mut Window, cx: &mut Context<Shell>) -> Self {
        let mut editors: [Option<Editor>; 6] = Default::default();
        for key in [Field::Address, Field::Password] {
            editors[key as usize] = Some(Editor::new(key, &settings, window, cx));
        }
        let protocol = cx.new(|cx| {
            SelectState::new(
                PROTOCOLS
                    .iter()
                    .map(|&(_, label)| label)
                    .collect::<Vec<_>>(),
                protocol_index(&settings),
                window,
                cx,
            )
        });
        let subscription = cx.subscribe_in(
            &protocol,
            window,
            |shell, _, event: &SelectEvent<Vec<&'static str>>, window, cx| {
                let SelectEvent::Confirm(Some(label)) = event else {
                    return;
                };
                let Some(&(id, _)) = PROTOCOLS.iter().find(|(_, title)| title == label) else {
                    return;
                };
                let draft = shell.preferences.draft.as_ref().unwrap();
                if draft.settings.protocol == id {
                    return;
                }
                let mut next = draft.settings.clone();
                id.clone_into(&mut next.protocol);
                if !shell.submit(settings_request(next), cx) {
                    shell
                        .preferences
                        .draft
                        .as_ref()
                        .unwrap()
                        .sync_protocol(window, cx);
                }
            },
        );
        Self {
            settings,
            editors,
            submitted: None,
            protocol,
            _protocol_subscription: subscription,
        }
    }

    // 仅在首次打开设置时补齐编辑器，直播台使用的 OBS 草稿继续共用。
    pub(super) fn prepare(&mut self, window: &mut Window, cx: &mut Context<Shell>) {
        for key in [
            Field::Limit,
            Field::Proxy,
            Field::BroadcastAddress,
            Field::Token,
        ] {
            self.editors[key as usize]
                .get_or_insert_with(|| Editor::new(key, &self.settings, window, cx));
        }
    }

    fn control(&self, key: Field) -> &Editor {
        self.editors[key as usize]
            .as_ref()
            .expect("当前设置页已初始化")
    }

    fn sync_protocol(&self, window: &mut Window, cx: &mut App) {
        let index = protocol_index(&self.settings);
        if self.protocol.read(cx).selected_index(cx) != index {
            self.protocol.update(cx, |state, cx| {
                state.set_selected_index(index, window, cx);
                cx.notify();
            });
        }
    }

    pub(super) fn finish(&mut self, reply: &mut Reply, window: &mut Window, cx: &mut App) {
        let submitted = self.submitted.take();
        if reply.error.is_empty() {
            if let Some(settings) = reply.settings.take() {
                self.settings = settings;
            }
            if let Some(key) = submitted {
                self.editors[key as usize].as_mut().unwrap().restore(
                    key,
                    &self.settings,
                    window,
                    cx,
                );
            }
        }
        self.sync_protocol(window, cx);
    }

    fn editor(&self, key: Field, busy: bool, cx: &Context<Shell>) -> Div {
        let editor = self.control(key);
        let label = key.label(&self.settings);
        let dirty = editor.dirty;
        let disabled = busy
            || self.submitted == Some(key)
            || key == Field::Proxy && self.settings.proxy_locked
            || key == Field::BroadcastAddress && self.settings.broadcast_locked;
        let line = if key == Field::Limit {
            div().child(
                NumberInput::new(&editor.input)
                    .w_full()
                    .h(px(36.))
                    .accessibility_label(label)
                    .placeholder("1–1000")
                    .disabled(disabled),
            )
        } else {
            let input = Input::new(&editor.input)
                .aria_label(label)
                .h(px(36.))
                .disabled(disabled)
                .when(key.secret(), |input| {
                    input.content_type(InputContentType::Password)
                })
                .when(dirty, |input| {
                    input.border_color(cx.theme().primary).bg(accent_soft(cx))
                });
            row()
                .gap(px(6.))
                .min_w_0()
                .child(div().flex_1().min_w_0().child(input))
                .when(dirty, |line| {
                    line.child(
                        Button::new(("preference-undo", key as usize))
                            .label(crate::tr("撤销", "Undo"))
                            .ghost()
                            .px(px(6.))
                            .disabled(disabled)
                            .on_click(cx.listener(move |shell, _, window, cx| {
                                shell.revert_field(key, window, cx);
                            })),
                    )
                    .child(
                        Button::new(("preference-save", key as usize))
                            .label(crate::tr("保存", "Save"))
                            .primary()
                            .px(px(8.))
                            .disabled(disabled)
                            .on_click(cx.listener(move |shell, _, _, cx| {
                                shell.commit_field(key, false, cx);
                            })),
                    )
                })
                .when(key.secret() || key == Field::Proxy, |line| {
                    line.child(
                        Button::new(("preference-clear", key as usize))
                            .label(crate::tr("清空", "Clear"))
                            .ghost()
                            .px(px(6.))
                            .disabled(disabled)
                            .on_click(cx.listener(move |shell, _, window, cx| {
                                let warning = match key {
                                    Field::Password => crate::tr("清空后会断开 OBS 连接。仅在 OBS 已关闭身份验证时使用。", "Clearing this disconnects OBS. Use only if authentication is disabled in OBS."),
                                    Field::Token => crate::tr("清空令牌会关闭广播验证，能连接到监听地址的设备都可以读取直播间事件。", "Clearing the token disables authentication. Any device that can reach this address will be able to read room events."),
                                    _ if shell.preferences.draft.as_ref().unwrap().settings.proxy_hidden => crate::tr("这会清除已保存的代理地址及凭据，恢复使用系统环境变量。", "Clear the proxy address and credentials and use the system environment instead."),
                                    _ => return shell.commit_field(key, true, cx),
                                };
                                confirm(crate::tr("确认清空？", "Clear this value?"), warning, crate::tr("清空", "Clear"), window, cx, move |shell, cx| {
                                    shell.commit_field(key, true, cx);
                                    shell.preferences.draft.as_ref().unwrap().submitted == Some(key)
                                });
                            })),
                    )
                })
        };
        field(label, line).when(dirty && !disabled, |field| {
            field.capture_key_down(cx.listener(move |shell, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    window.prevent_default();
                    shell.revert_field(key, window, cx);
                }
            }))
        })
    }

    pub(super) fn obs_fields(&self, busy: bool, cx: &Context<Shell>) -> Div {
        let settings = &self.settings;
        column()
            .gap(px(10.))
            .child(self.editor(Field::Address, busy, cx))
            .child(self.editor(Field::Password, busy, cx))
            .child(toggle(
                crate::tr("自动连接 OBS", "Auto-connect OBS"),
                settings.auto_connect,
                busy || settings.auto_connect_locked,
                |s, checked| s.auto_connect = checked,
                cx,
            ))
            .child(toggle(
                crate::tr("开播时自动推流", "Start OBS when going live"),
                settings.auto_stream,
                busy || settings.auto_stream_locked,
                |s, checked| s.auto_stream = checked,
                cx,
            ))
    }

    pub(super) fn protocol(&self, busy: bool) -> Div {
        let label = crate::tr("推流协议", "Stream protocol");
        field(
            label,
            Select::new(&self.protocol)
                .accessibility_label(label)
                .disabled(busy)
                .w_full()
                .h(px(36.)),
        )
    }

    pub(super) fn connections(&self, busy: bool, cx: &Context<Shell>) -> Div {
        let s = &self.settings;
        self.obs_fields(busy, cx)
            .child(self.editor(Field::Proxy, busy, cx))
            .when(
                s.proxy_locked || s.auto_connect_locked || s.auto_stream_locked,
                |el| {
                    el.child(muted(crate::tr(
                        "启动参数指定的设置为只读。",
                        "Startup overrides are read-only.",
                    )))
                },
            )
    }

    pub(super) fn chat(&self, busy: bool, cx: &Context<Shell>) -> Div {
        let s = &self.settings;
        column()
            .gap(px(10.))
            .child(toggle(
                crate::tr("接收弹幕", "Receive chat"),
                s.listen,
                busy,
                |s, v| s.listen = v,
                cx,
            ))
            .child(toggle(
                crate::tr("显示其他事件", "Show other events"),
                s.other_events,
                busy,
                |s, v| s.other_events = v,
                cx,
            ))
            .child(self.editor(Field::Limit, busy, cx))
    }

    pub(super) fn streaming(&self, busy: bool, cx: &Context<Shell>) -> Div {
        let s = &self.settings;
        column()
            .gap(px(10.))
            .child(toggle(
                crate::tr("退出时停止 OBS 推流", "Stop OBS streaming on exit"),
                s.stop_obs,
                busy,
                |s, v| s.stop_obs = v,
                cx,
            ))
            .child(toggle(
                crate::tr("退出时关闭直播间", "Close live room on exit"),
                s.stop_live,
                busy,
                |s, v| s.stop_live = v,
                cx,
            ))
            .child(self.protocol(busy))
    }

    pub(super) fn broadcast(&self, busy: bool, cx: &Context<Shell>) -> Div {
        let s = &self.settings;
        column()
            .gap(px(10.))
            .child(self.editor(Field::BroadcastAddress, busy, cx))
            .child(self.editor(Field::Token, busy, cx))
            .child(toggle(
                crate::tr("启用 WebSocket 广播", "Enable WebSocket broadcast"),
                s.broadcast,
                busy || s.broadcast_locked,
                |s, v| s.broadcast = v,
                cx,
            ))
            .child(muted(crate::tr("向浏览器源或脚本转发弹幕和礼物等事件。建议仅监听 127.0.0.1。允许其他设备接入前请设置随机长令牌，更换令牌将断开已有连接。", "Forward chat and gift events to browser sources or scripts. Prefer 127.0.0.1. Set a long random token before allowing other devices. Replacing it disconnects clients.")))
            .when(s.broadcast_locked, |el| el.child(muted(crate::tr("启动参数已指定广播地址，开关和地址为只读。", "Broadcast was set at launch. Its switch and address are read-only."))))
            .when(s.broadcast && !s.listen, |el| el.child(muted(crate::tr("「接收弹幕」已关闭，广播将没有新事件。", "Receive chat is off. No new events will be broadcast."))))
    }

    pub(super) fn updates(&self, busy: bool, cx: &Context<Shell>) -> Div {
        toggle(
            crate::tr("启动时检查更新", "Check for updates at startup"),
            self.settings.check_updates,
            busy,
            |s, v| s.check_updates = v,
            cx,
        )
    }
}

fn settings_request(settings: Settings) -> Request {
    Request {
        action: Action::SaveSettings as i32,
        settings: Some(settings),
        ..Default::default()
    }
}

fn toggle(
    label: &'static str,
    checked: bool,
    disabled: bool,
    change: fn(&mut Settings, bool),
    cx: &Context<Shell>,
) -> Div {
    let apply = move |shell: &mut Shell, window: &mut Window, cx: &mut Context<Shell>| {
        let mut settings = shell.preferences.draft.as_ref().unwrap().settings.clone();
        let listening = settings.listen;
        change(&mut settings, !checked);
        if listening && !settings.listen {
            confirm(
                crate::tr("关闭弹幕监听？", "Disable listening?"),
                crate::tr(
                    "关闭后，弹幕列表、浮层、语音播报和广播都将收不到新消息。",
                    "Chat, Overlay, Speech and broadcasts will stop receiving messages.",
                ),
                crate::tr("停止监听", "Stop listening"),
                window,
                cx,
                |shell, cx| {
                    let mut next = shell.preferences.draft.as_ref().unwrap().settings.clone();
                    next.listen = false;
                    shell.submit(settings_request(next), cx)
                },
            );
        } else {
            shell.submit(settings_request(settings), cx);
        }
    };
    div().min_w_0().child(
        row()
            .id((ElementId::from(label), "toggle-row"))
            .min_h(px(30.))
            .gap(px(12.))
            .rounded(px(6.))
            .when_else(
                disabled,
                |el| el.opacity(0.6),
                |el| {
                    el.cursor_pointer()
                        .hover(|style| style.bg(surface2(cx)))
                        .on_click(cx.listener(move |shell, _, window, cx| {
                            apply(shell, window, cx);
                        }))
                },
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(13.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(label),
            )
            .child(
                Switch::new(label)
                    .accessibility_label(label)
                    .checked(checked)
                    .disabled(disabled)
                    .on_change(cx.listener(move |shell, _: &bool, window, cx| {
                        cx.stop_propagation();
                        apply(shell, window, cx);
                    })),
            ),
    )
}

impl Shell {
    fn revert_field(&mut self, key: Field, window: &mut Window, cx: &mut Context<Self>) {
        let draft = self.preferences.draft.as_mut().unwrap();
        let editor = draft.editors[key as usize].as_mut().unwrap();
        editor.restore(key, &draft.settings, window, cx);
        editor.input.update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    fn commit_field(&mut self, key: Field, clear: bool, cx: &mut Context<Self>) {
        let draft = self.preferences.draft.as_ref().unwrap();
        let editor = draft.control(key);
        if draft.submitted.is_some() || !clear && !editor.changed(cx) {
            return;
        }
        let value = if clear {
            String::new()
        } else {
            editor.input.read(cx).text().to_string()
        };
        let request = if key.secret() {
            Request {
                action: if key == Field::Password {
                    Action::SaveObsPassword
                } else {
                    Action::SaveBroadcastToken
                } as i32,
                secret: value,
                ..Default::default()
            }
        } else {
            let mut next = draft.settings.clone();
            match key {
                Field::Address => next.obs_url = value,
                Field::BroadcastAddress => next.broadcast_addr = value,
                Field::Proxy => {
                    if !clear && draft.settings.proxy_hidden && value.trim().is_empty() {
                        return self.notice(
                            crate::tr(
                                "请点击「清空」并确认删除已隐藏的代理凭据。",
                                "Use Clear to confirm removal of hidden proxy credentials.",
                            ),
                            cx,
                        );
                    }
                    if value.contains(['@', '?', '#']) {
                        return self.notice(crate::tr("代理地址不能包含账号、密码、查询参数或片段。", "Remove credentials, query parameters and fragments from the proxy address."), cx);
                    }
                    next.replace_proxy = true;
                    next.proxy = value;
                }
                Field::Limit => match value.parse::<i32>() {
                    Ok(n @ 1..=1000) => next.chat_limit = n,
                    _ => {
                        return self.notice(
                            crate::tr(
                                "保留消息数须为 1 至 1000 之间的整数。",
                                "Enter a whole number between 1 and 1000 for Message limit.",
                            ),
                            cx,
                        );
                    }
                },
                Field::Password | Field::Token => unreachable!(),
            }
            settings_request(next)
        };
        if self.submit(request, cx) {
            self.preferences.draft.as_mut().unwrap().submitted = Some(key);
        }
    }
}
