mod form;
mod guide;

use std::{collections::VecDeque, rc::Rc};

use crate::{Action, Page, Shell, ui::*};
use arcana_engine::{Reply, Request};
use form::Draft;
use gpui_kit::{
    component::{
        ActiveTheme, Disableable, WindowExt,
        button::{Button, ButtonVariant, ButtonVariants},
        input::{Input, InputEvent, InputState},
        scroll::ScrollableElement,
    },
    prelude::*,
    *,
};

const CONNECTIONS: usize = 0;
const BEHAVIOR: usize = 1;
const UPDATES: usize = 2;
const MAINTENANCE: usize = 3;
const ACTIVITY: usize = 4;
const BROADCAST: usize = 5;
static SECTIONS: std::sync::LazyLock<[&'static str; 6]> = std::sync::LazyLock::new(|| {
    [
        crate::tr("连接", "Connection"),
        crate::tr("行为", "Behavior"),
        crate::tr("更新", "Updates"),
        crate::tr("维护", "Maintenance"),
        crate::tr("操作记录", "Activity"),
        crate::tr("WebSocket 广播", "WebSocket broadcast"),
    ]
});
const CLEAR_CONFIRMATION: &str = "arcanaworldclear";

#[derive(Default)]
pub(super) struct Preferences {
    tab: usize,
    draft: Option<Draft>,
    update_url: String,
    update_result: SharedString,
    paused_activity: Option<VecDeque<SharedString>>,
    activity_scroll: ScrollHandle,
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
        if action == Action::CheckUpdate || !reply.update_url.is_empty() {
            state.update_result = if reply.error.is_empty() {
                reply.notice.clone().into()
            } else {
                reply.error.clone().into()
            };
            // 顶栏和设置页共用已经核对来源的发布链接。
            state.update_url = if reply
                .update_url
                .starts_with("https://github.com/TarocchiLive/arcana-world/releases/tag/")
            {
                std::mem::take(&mut reply.update_url)
            } else {
                String::new()
            };
        }
    }

    pub(super) fn studio_obs(&self, cx: &Context<Self>) -> Div {
        let body = match &self.preferences.draft {
            Some(draft) => draft.obs_fields(true, self.show_busy(), cx),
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
        let tab = self.preferences.tab;
        if let Some(draft) = &mut self.preferences.draft {
            draft.prepare(tab, window, cx);
        }
        let state = &self.preferences;
        let compact = window.viewport_size().width <= px(900.);
        let nav = subnav(
            "settings-sections",
            &*SECTIONS,
            tab,
            &self.section_focus,
            compact,
            cx,
            |shell, index, _| {
                shell.preferences.tab = index;
            },
        );
        let busy = self.show_busy();
        let content = match (tab, &state.draft) {
            (ACTIVITY, _) => self.activity_view(window, cx),
            (_, None) => muted(crate::tr(
                "尚未载入设置，请查看操作记录。",
                "Settings unavailable. Check Activity.",
            )),
            (CONNECTIONS, Some(draft)) => draft.connections(busy, cx),
            (BEHAVIOR, Some(draft)) => draft.behavior(busy, cx),
            (BROADCAST, Some(draft)) => draft.broadcast(busy, cx),
            (MAINTENANCE, _) => self.maintenance(cx),
            (UPDATES, Some(draft)) => column()
                .child(draft.updates(busy, cx))
                .child(muted(tr_format!(
                    "当前版本 {}",
                    "Current version {}",
                    self.version
                )))
                .child(
                    row()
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
                .when(!state.update_result.is_empty(), |panel| {
                    panel.child(muted(state.update_result.clone()))
                }),
            _ => unreachable!(),
        };
        column()
            .w_full()
            .flex_none()
            .gap(px(18.))
            .child(page_header(crate::tr("设置", "Settings"), ""))
            .child(
                row()
                    .w_full()
                    .gap(px(18.))
                    .items_start()
                    .when(compact, |el| el.flex_col())
                    .child(nav)
                    .child(
                        card(cx)
                            .when(!compact, |el| el.flex_1())
                            .min_w_0()
                            .gap(px(18.))
                            .p(px(20.))
                            .child(heading(SECTIONS[tab]))
                            .child(content),
                    ),
            )
            .into_any_element()
    }

    fn maintenance(&self, cx: &Context<Self>) -> Div {
        let zone = |title, description, action: Button| {
            column()
                .flex_basis(px(260.))
                .flex_grow_1()
                .items_start()
                .p(px(16.))
                .gap(px(10.))
                .rounded(px(10.))
                .border_1()
                .border_color(cx.theme().danger.opacity(0.3))
                .child(heading(title).text_size(px(14.)))
                .child(muted(description).flex_1())
                .child(action.danger().disabled(self.show_busy()))
        };
        div().flex().flex_wrap().gap(px(14.))
            .child(zone(
                crate::tr("重置偏好设置", "Reset preferences"),
                crate::tr("恢复应用偏好设置，执行前需要确认。", "Restore application preferences. You will review the operation before it runs."),
                button("settings-reset", crate::tr("重置设置…", "Reset settings…")).on_click(cx.listener(|_, _, window, cx| {
                    confirm(
                        crate::tr("重置偏好设置？", "Reset preferences?"),
                        crate::tr("将重置代理、广播、推流协议、退出行为、浮层和语音播报等偏好，丢弃相关设置中未保存的修改。保留账号、OBS 配置、屏蔽词和本地模型。", "Reset proxy, broadcast, streaming protocol, exit, overlay and voice preferences. Unsaved changes will be discarded. Accounts, OBS settings, block words and local models are kept."),
                        crate::tr("重置设置", "Reset settings"), window, cx,
                        |shell, cx| shell.submit(Request {
                            action: Action::ResetSettings as i32,
                            ..Default::default()
                        }, cx),
                    );
                })),
            ))
            .child(zone(
                crate::tr("清除本地数据", "Remove local data"),
                crate::tr("清除账号、所有设置、弹幕历史和日志并退出。下次使用时需要重新登录。", "Erase accounts, preferences, chat history and logs, then quit. Sign in again next time."),
                button("settings-clear-data", crate::tr("清除数据…", "Erase data…")).on_click(cx.listener(|_, _, window, cx| {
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
            dialog.confirm().centered()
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

    fn visible_activity(&self) -> &VecDeque<SharedString> {
        self.preferences
            .paused_activity
            .as_ref()
            .unwrap_or(&self.activity)
    }

    fn activity_view(&self, window: &Window, cx: &Context<Self>) -> Div {
        let paused = self.preferences.paused_activity.is_some();
        let records = self.visible_activity();
        let scroll = &self.preferences.activity_scroll;
        if !paused && scroll.max_offset().y + scroll.offset().y < px(70.) {
            scroll.scroll_to_bottom();
        }
        column()
            .gap(px(18.))
            .child(row().flex_wrap()
                .child(button("activity-pause", if paused { crate::tr("恢复更新", "Resume updates") } else { crate::tr("暂停更新", "Pause updates") })
                    .on_click(cx.listener(|shell, _, _, cx| {
                        let snapshot = &mut shell.preferences.paused_activity;
                        *snapshot = snapshot.is_none().then(|| shell.activity.clone());
                        cx.notify();
                    })))
                .child(button("activity-copy", crate::tr("复制记录", "Copy records"))
                    .disabled(records.is_empty())
                    .on_click(cx.listener(|shell, _, _, cx| {
                        let mut text = String::new();
                        for entry in shell.visible_activity().iter().rev() {
                            if !text.is_empty() {
                                text.push('\n');
                            }
                            text.push_str(entry);
                        }
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                        shell.feedback(crate::tr("已复制当前显示的记录，分享前请检查隐私信息。", "Records copied. Review for private information before sharing.").into(), false, cx);
                    })))
                .child(button("activity-help", crate::tr("故障排查", "Troubleshooting")).ghost()
                    .on_click(cx.listener(|shell, _, _, cx| shell.open_help("troubleshooting", cx)))))
            .child(muted(if paused {
                crate::tr("更新已暂停，显示内容可能不是最新。", "Updates paused. Displayed entries may be out of date.")
            } else {
                crate::tr("最近 200 条操作。详细诊断信息位于数据目录下的 logs/arcana-world.log。记录可能包含房间隐私信息，分享前请检查。", "Recent operations, last 200 entries. Detailed diagnostics are in logs/arcana-world.log in the data directory. Review before sharing: records can contain private room information.")
            }))
            .child(div()
                .id("activity-log")
                .min_h(px(200.))
                .max_h(window.viewport_size().height * 0.58)
                .track_scroll(scroll)
                .overflow_y_scroll()
                .vertical_scrollbar(scroll)
                .tab_index(0)
                .rounded(px(7.))
                .bg(surface2(cx))
                .child(column().gap_0().p(px(14.))
                    .text_size(px(13.))
                    .line_height(px(22.))
                    .when(records.is_empty(), |el| el.child(crate::tr("暂无操作记录。", "No operations recorded.")))
                    .children(records.iter().rev().map(|entry| div().child(entry.clone())))))
    }
}
