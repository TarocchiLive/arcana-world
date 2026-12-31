use crate::{Action, Shell};
use arcana_bridge::{Unit, request::Command};
use gpui_kit::{
    component::{WindowExt, button::ButtonVariant},
    *,
};
use std::rc::Rc;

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
    pub(super) fn open_action(
        &mut self,
        action: Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if window.has_active_dialog(cx) {
            return;
        }
        if self.pending.is_some() {
            return self.notice(
                crate::tr(
                    "请等待当前操作完成，或先取消操作",
                    "Wait for the current action to finish or cancel it first",
                ),
                cx,
            );
        }
        match action {
            Action::StartLive | Action::StopLive | Action::DisconnectObs => {
                self.confirm_session_action(action, window, cx)
            }
            Action::Cover => self.open_cover(window, cx),
            Action::Login => self.request(Command::Login, cx),
            Action::RefreshRoom => self.request(Command::RefreshRoom, cx),
            Action::Category => self.request(Command::ListAreas, cx),
            Action::StreamInfo => self.request(Command::StreamInfo, cx),
            Action::ViewCover => self.request(Command::ViewCover, cx),
            Action::ConnectObs => self.request(Command::ConnectObs, cx),
            _ => {}
        }
    }

    fn confirm_session_action(
        &mut self,
        action: Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (title, message) = if action == Action::DisconnectObs {
            (crate::tr("断开 OBS", "Disconnect OBS"), crate::tr("断开 OBS 控制连接？RTMP 或 SRT 推流不会停止，但由本应用转发的 RTMPSRT 推流会中断。", "Disconnect OBS control? RTMP and SRT streams continue. An RTMPSRT stream relayed by this app will stop.").to_string())
        } else {
            let Some(room) = &self.room else {
                return self.notice(
                    crate::tr(
                        "请先登录并获取直播间信息",
                        "Sign in and load your room first",
                    ),
                    cx,
                );
            };
            if room.live == (action == Action::StartLive) {
                return self.notice(
                    crate::tr(
                        "直播状态已变更，请刷新房间",
                        "Stream status changed. Refresh the room.",
                    ),
                    cx,
                );
            }
            if action == Action::StartLive {
                if room.area.as_ref().is_none_or(|area| area.id <= 0) {
                    return self
                        .notice(crate::tr("请先选择直播分区", "Choose a category first"), cx);
                }
                if !self.obs.connected && self.auto_stream() && !self.auto_connect() {
                    return self.notice(
                        crate::tr(
                            "自动推流已开启，请先连接 OBS 或开启自动连接",
                            "Auto-stream is on; connect OBS or enable auto-connect first",
                        ),
                        cx,
                    );
                }
                let mut message =
                    String::from(crate::tr("确定在 B 站开播？", "Start live on Bilibili?"));
                if !self.obs.connected && self.auto_connect() {
                    message.push_str(crate::tr(
                        "未连接时会先尝试连接 OBS。",
                        " OBS will be connected first if needed.",
                    ));
                }
                message.push_str(if self.auto_stream() {
                    crate::tr("将自动写入推流配置并启动 OBS 推流。", " Stream settings will be written and OBS streaming started automatically.")
                } else {
                    crate::tr("连接 OBS 时自动写入配置，但不自动启动推流。", " If OBS is connected, settings will be written without starting streaming.")
                });
                if self.room_has_drafts(cx) {
                    message.push_str(crate::tr(
                        "未保存的房间修改不会生效。",
                        " Unsaved room changes will not apply.",
                    ));
                }
                (crate::tr("开播", "Go live"), message)
            } else if self.obs.connected || self.auto_stream() {
                (
                    crate::tr("停播", "End broadcast"),
                    crate::tr(
                        "确定停播？应用会自动停止 OBS 推流并关闭直播间。",
                        "End broadcast? OBS streaming will stop and the room will close.",
                    )
                    .into(),
                )
            } else {
                (crate::tr("停播", "End broadcast"), crate::tr("确定关闭 B 站直播间？OBS 未连接，请确认已手动停止推流。", "Close the Bilibili room? OBS is disconnected; confirm that streaming has been stopped manually.").into())
            }
        };
        let target = (
            self.generation,
            self.room.as_ref().map(|room| (room.id, room.live)),
        );
        let shell = cx.entity();
        let message = SharedString::from(message);
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let shell = shell.clone();
            dialog
                .entrance(gpui_kit::component::dialog::DialogEntrance::Fade)
                .centered()
                .confirm()
                .width(px(520.))
                .title(title)
                .description(message.clone())
                .cancel_text(crate::tr("取消", "Cancel"))
                .ok_text(title)
                .on_ok(move |_, _, cx| {
                    shell.update(cx, |shell, cx| {
                        if action == Action::DisconnectObs {
                            if !shell.obs.connected {
                                return true;
                            }
                        } else if (
                            shell.generation,
                            shell.room.as_ref().map(|room| (room.id, room.live)),
                        ) != target
                        {
                            shell.notice(
                                crate::tr(
                                    "直播间状态已变更，请重新确认",
                                    "Room status changed. Confirm again.",
                                ),
                                cx,
                            );
                            return true;
                        }
                        let command = match action {
                            Action::StartLive => Command::StartLive,
                            Action::StopLive => Command::StopLive,
                            _ => Command::DisconnectObs,
                        };
                        shell.submit(command(Unit {}), cx)
                    })
                })
        });
    }
}
