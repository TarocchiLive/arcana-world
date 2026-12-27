mod form;
mod guide;

use std::rc::Rc;

use crate::{Action, Page, Shell, ui::*};
use arcana_engine::{Reply, Request};
use form::Draft;
use gpui_kit::{
    component::{
        ActiveTheme, Disableable, WindowExt,
        button::{Button, ButtonVariant, ButtonVariants},
        input::{Input, InputEvent, InputState},
    },
    prelude::*,
    *,
};

const CLEAR_CONFIRMATION: &str = "arcanaworldclear";

#[derive(Default)]
pub(super) struct Preferences {
    draft: Option<Draft>,
    update_url: String,
    update_result: SharedString,
    guide: Option<guide::Guide>,
    help_topic: Option<&'static str>,
}

impl Preferences {
    pub(super) fn update_url(&self) -> &str {
        &self.update_url
    }
}

pub(super) fn confirm(
    title: &'static str,
    message: impl Into<SharedString>,
    ok: &'static str,
    window: &mut Window,
    cx: &mut Context<Shell>,
    submit: impl Fn(&mut Shell, &mut Context<Shell>) -> bool + 'static,
) {
    let shell = cx.entity();
    let message = message.into();
    let submit = Rc::new(submit);
    window.open_alert_dialog(cx, move |dialog, _, _| {
        let shell = shell.clone();
        let submit = submit.clone();
        dialog
            .confirm()
            .entrance(gpui_kit::component::dialog::DialogEntrance::Fade)
            .centered()
            .title(title)
            .description(message.clone())
            .cancel_text(crate::tr("取消", "Cancel"))
            .ok_text(ok)
            .ok_variant(ButtonVariant::Danger)
            .on_ok(move |_, _, cx| shell.update(cx, |shell, cx| submit(shell, cx)))
    });
}

impl Shell {
    // 启动检查只有一次。手动回执到达后，即使复查失败也不再采用迟到的启动通知。
    pub(super) fn apply_update(&mut self, reply: &mut Reply, cx: &mut Context<Self>) {
        let state = &mut self.preferences;
        if reply.id == 0 && !state.update_result.is_empty() {
            return;
        }
        if !reply.update_url.is_empty()
            && !reply
                .update_url
                .starts_with("https://github.com/TarocchiLive/arcana-world/releases/tag/")
        {
            if reply.id == 0 {
                return;
            }
            reply.error = crate::tr(
                "版本检查失败：发布信息无效",
                "Update check failed: invalid release information",
            )
            .into();
        }
        // 只替换上次检查的浮动提示，操作记录保留每一次结果。失败保留已确认的发布入口。
        let failed = !reply.error.is_empty();
        let message: SharedString = if failed {
            std::mem::take(&mut reply.error).into()
        } else {
            state.update_url = std::mem::take(&mut reply.update_url);
            std::mem::take(&mut reply.notice).into()
        };
        state.update_result = message.clone();
        self.feedback(message, failed, Some(Action::CheckUpdate), cx);
    }

    pub(super) fn apply_preferences(
        &mut self,
        action: Action,
        reply: &mut Reply,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let state = &mut self.preferences;
        match action {
            // 启动监听失败时，已读取的设置仍有效。
            Action::Initialize | Action::ResetSettings => {
                if let Some(settings) = reply.settings.take() {
                    state.draft = Some(Draft::new(settings, window, cx));
                }
            }
            Action::SaveSettings | Action::SaveObsPassword | Action::SaveBroadcastToken => {
                if let Some(draft) = &mut state.draft {
                    draft.finish(reply, window, cx);
                }
            }
            _ => {}
        }
    }

    pub(super) fn studio_obs(&self, cx: &Context<Self>) -> Div {
        let busy = self.show_busy();
        let body = match &self.preferences.draft {
            Some(draft) => draft.obs_fields(busy, cx).child(draft.protocol(busy)),
            None => muted(crate::tr(
                "正在读取连接设置…",
                "Loading connection settings…",
            )),
        };
        panel("OBS Studio", Some(help_button("obs", cx)), body, cx)
    }

    pub(super) fn auto_stream(&self) -> bool {
        self.preferences
            .draft
            .as_ref()
            .is_some_and(|draft| draft.settings.auto_stream)
    }

    pub(super) fn auto_connect(&self) -> bool {
        self.preferences
            .draft
            .as_ref()
            .is_some_and(|draft| draft.settings.auto_connect)
    }

    pub(super) fn open_help(&mut self, topic: &'static str, cx: &mut Context<Self>) {
        self.preferences.help_topic = Some(topic);
        self.navigate(Page::Guide, cx);
    }

    pub(super) fn settings(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let page = column()
            .w_full()
            .flex_none()
            .child(page_header(crate::tr("设置", "Settings"), ""));
        let busy = self.show_busy();
        let Some(draft) = &mut self.preferences.draft else {
            return page
                .child(muted(crate::tr(
                    "尚未载入设置，请查看操作记录。",
                    "Settings unavailable. Check Activity.",
                )))
                .into_any_element();
        };
        draft.prepare(window, cx);
        let auto_update = draft.updates(busy, cx);
        let group = |title, controls: Div| {
            column()
                .flex_basis(px(340.))
                .flex_grow_1()
                .min_w_0()
                .gap(px(10.))
                .child(heading(title))
                .child(controls)
        };
        // 按内容区实际宽度换行，侧栏收起时也不需要切换控件或重建草稿。
        let pair = |left: Div, right: Div| {
            row()
                .items_start()
                .flex_wrap()
                .gap_x(px(32.))
                .gap_y(px(20.))
                .child(left)
                .child(right)
        };
        let divider = || div().h(px(1.)).bg(cx.theme().border);
        page.child(
            card(cx)
                .child(pair(
                    group(crate::tr("弹幕", "Chat"), draft.chat(busy, cx)),
                    group(
                        crate::tr("直播与退出", "Streaming & exit"),
                        draft.streaming(busy, cx),
                    ),
                ))
                .child(divider())
                .child(pair(
                    group(
                        crate::tr("连接", "Connections"),
                        draft.connections(busy, cx),
                    ),
                    group(
                        crate::tr("WebSocket 广播", "WebSocket broadcast"),
                        draft.broadcast(busy, cx),
                    ),
                ))
                .child(divider())
                .child(pair(
                    group(
                        crate::tr("更新", "Updates"),
                        self.updates(auto_update, busy, cx),
                    ),
                    group(crate::tr("维护", "Maintenance"), self.maintenance(busy, cx)),
                )),
        )
        .into_any_element()
    }

    fn updates(&self, auto_update: Div, busy: bool, cx: &Context<Self>) -> Div {
        let state = &self.preferences;
        column()
            .gap(px(10.))
            .child(auto_update)
            .child(
                row()
                    .flex_wrap()
                    .child(selectable_detail(tr_format!(
                        "当前版本 {}",
                        "Current version {}",
                        self.version
                    )))
                    .child(
                        button("settings-check-update", crate::tr("立即检查", "Check now"))
                            .disabled(busy)
                            .on_click(cx.listener(|shell, _, _, cx| {
                                shell.request(Action::CheckUpdate, cx);
                            })),
                    )
                    .when(!state.update_url.is_empty(), |line| {
                        line.child(
                            button(
                                "settings-update-release",
                                crate::tr("打开 GitHub 发布页", "Open GitHub releases"),
                            )
                            .primary()
                            .on_click(cx.listener(
                                |shell, _, _, cx| {
                                    cx.open_url(shell.preferences.update_url());
                                },
                            )),
                        )
                    }),
            )
            .when(!state.update_result.is_empty(), |el| {
                el.child(selectable_detail(state.update_result.clone()))
            })
    }

    fn maintenance(&self, busy: bool, cx: &Context<Self>) -> Div {
        let action = |description, button: Button| {
            row()
                .gap(px(14.))
                .child(muted(description).flex_1().min_w_0())
                .child(button.disabled(busy))
        };
        column().gap(px(12.))
            .child(action(
                crate::tr("恢复默认偏好，保留账号和 OBS 配置。", "Restore defaults. Keep accounts and OBS settings."),
                button("settings-reset", crate::tr("重置设置…", "Reset settings…")).on_click(cx.listener(|_, _, window, cx| {
                    confirm(
                        crate::tr("重置偏好设置？", "Reset preferences?"),
                        crate::tr("将重置代理、广播、推流协议、退出行为、浮层和语音播报等偏好，丢弃相关设置中未保存的修改。保留账号、OBS 配置、屏蔽词和本地模型。", "Reset proxy, broadcast, streaming protocol, exit, overlay and speech preferences. Unsaved changes will be discarded. Accounts, OBS settings, block words and local models are kept."),
                        crate::tr("重置设置", "Reset settings"), window, cx,
                        |shell, cx| shell.submit(Request {
                            action: Action::ResetSettings as i32,
                            ..Default::default()
                        }, cx),
                    );
                })),
            ))
            .child(action(
                crate::tr("删除账号、设置、弹幕历史和日志并退出。", "Erase accounts, settings, chat history and logs, then quit."),
                button("settings-clear-data", crate::tr("清除数据…", "Erase data…")).danger().on_click(cx.listener(|_, _, window, cx| {
                    Self::confirm_clear(window, cx);
                })),
            ))
    }

    fn confirm_clear(window: &mut Window, cx: &mut Context<Self>) {
        let shell = cx.entity();
        let confirmation = input(
            crate::tr(
                "输入 arcanaworldclear 确认",
                "Type arcanaworldclear to confirm",
            ),
            window,
            cx,
        );
        let invalid = Rc::new(std::cell::Cell::new(false));
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let shell = shell.clone();
            let confirmation = confirmation.clone();
            let invalid = invalid.clone();
            dialog.confirm()
                .entrance(gpui_kit::component::dialog::DialogEntrance::Fade)
                .centered()
                .title(crate::tr("永久清除应用数据并退出？", "Permanently erase local data and quit?"))
                .description(crate::tr("退出时将按退出设置清理直播会话，删除所有设置、账号、密码、令牌、API Key、弹幕历史、日志和模板。应用目录中的本地模型会保留。此操作无法撤销。", "Exit settings apply to your broadcast. Preferences, accounts, passwords, tokens, API keys, chat history, logs and templates will be erased. Local models are kept. This cannot be undone."))
                .child(field(crate::tr("请输入 arcanaworldclear 以清除", "Type arcanaworldclear to erase"), Input::new(&confirmation).aria_label(crate::tr("清除应用数据确认文字", "Confirmation text"))))
                .when(invalid.get(), |dialog| dialog.child(muted(crate::tr("确认文字不匹配，尚未清除数据。", "Confirmation text does not match. No data was erased."))))
                .cancel_text(crate::tr("取消", "Cancel"))
                .ok_text(crate::tr("清除并退出", "Erase and quit"))
                .ok_variant(ButtonVariant::Danger)
                .on_ok(move |_, window, cx| {
                    if confirmation.read(cx).text() != CLEAR_CONFIRMATION {
                        invalid.set(true);
                        confirmation.update(cx, |state, cx| state.focus(window, cx));
                        window.refresh();
                        return false;
                    }
                    shell.update(cx, |shell, cx| shell.submit(Request {
                        action: Action::ClearData as i32,
                        confirmation: CLEAR_CONFIRMATION.into(),
                        ..Default::default()
                    }, cx))
                })
        });
    }
}
