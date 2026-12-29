use crate::{Action, Desktop, Shell, tr};
use arcana_bridge::{Request, SubmitError};
use gpui_kit::Context;

pub(super) fn action_label(action: Action) -> &'static str {
    match action {
        Action::Invalid => tr("未知操作", "Unknown action"),
        Action::Initialize => tr("读取配置", "Load settings"),
        Action::RestoreWindow => tr("恢复主窗口", "Restore Main Window"),
        Action::ReleaseWindow => tr("进入轻量模式", "Enter Lite Mode"),
        Action::Login => tr("扫码登录", "Sign in with QR"),
        Action::PollLogin => tr("等待扫码", "Wait for QR scan"),
        Action::CancelLogin | Action::CancelCover | Action::Cancel => tr("取消", "Cancel"),
        Action::ConfirmLogin => tr("确认登录", "Confirm sign-in"),
        Action::SwitchAccount => tr("切换账号", "Switch account"),
        Action::DeleteAccount => tr("删除账号", "Remove account"),
        Action::RefreshRoom | Action::QueryRoom => tr("刷新房间", "Refresh room"),
        Action::SaveRoom => tr("保存房间信息", "Save room"),
        Action::Cover => tr("选择封面", "Choose cover"),
        Action::ReframeCover => tr("调整取景", "Crop cover"),
        Action::ViewCover => tr("查看封面", "View cover"),
        Action::UploadCover => tr("上传封面", "Upload cover"),
        Action::Category => tr("选择分区", "Choose category"),
        Action::SetArea => tr("更新分区", "Update category"),
        Action::StreamInfo => tr("推流信息", "Stream key"),
        Action::StartLive => tr("开始直播", "Go live"),
        Action::StopLive => tr("停止直播", "End broadcast"),
        Action::ConnectObs => tr("连接 OBS", "Connect OBS"),
        Action::DisconnectObs => tr("断开 OBS", "Disconnect OBS"),
        Action::SetChatVisible => tr("切换弹幕页", "Switch chat view"),
        Action::SaveBlocklist => tr("保存屏蔽词", "Save block words"),
        Action::ChooseDisplays => tr("选择显示器", "Choose displays"),
        Action::PreviewVoice => tr("试听语音", "Preview voice"),
        Action::StopVoice => tr("停止试听", "Stop preview"),
        Action::InstallVoiceModel => tr("安装语音模型", "Install voice model"),
        Action::VerifyVoiceModel => tr("校验语音模型", "Verify voice model"),
        Action::SaveVoiceKey => tr("保存语音密钥", "Save voice key"),
        Action::SaveObsPassword => tr("保存 OBS 密码", "Save OBS password"),
        Action::SaveBroadcastToken => tr("保存广播令牌", "Save broadcast token"),
        Action::SaveSettings => tr("保存设置", "Save settings"),
        Action::SaveOutputs => tr("保存输出设置", "Save outputs"),
        Action::CheckUpdate => tr("检查更新", "Check for updates"),
        Action::ResetSettings => tr("恢复默认设置", "Restore default settings"),
        Action::ClearData => tr("清除应用数据", "Clear application data"),
        Action::SendChat => tr("发送弹幕", "Send chat message"),
        Action::ListViewers => tr("加载名单", "Load list"),
        Action::SearchViewers => tr("查找用户", "Find user"),
        Action::Moderate => tr("更新名单", "Update list"),
        Action::PreviewOverlay => tr("更新示例预览", "Update preview"),
        Action::UnlockOverlay => tr("解锁浮层", "Unlock overlay"),
        Action::SaveTheme => tr("保存外观", "Save appearance"),
        Action::LoginLink => tr("复制验证链接", "Copy verification link"),
        Action::CancelRelease => tr("取消轻量模式切换", "Cancel switching to Lite Mode"),
    }
}

impl Shell {
    pub(super) fn request(&mut self, action: Action, cx: &mut Context<Self>) {
        self.submit(
            Request {
                action: action as i32,
                ..Default::default()
            },
            cx,
        );
    }

    // 提交锁立即生效。短操作不绘制整页禁用态，收到回执即丢弃计时任务。
    pub(super) fn show_busy(&self) -> bool {
        self.busy_delay.is_none()
            && self
                .pending
                .is_some_and(|(_, action)| action != Action::PollLogin)
    }

    pub(super) fn submit(&mut self, mut req: Request, cx: &mut Context<Self>) -> bool {
        let mut action = req.action();
        if let Some((id, active)) = self.pending {
            if action == Action::Cancel && active == Action::Login {
                action = Action::CancelLogin;
                req.action = action as i32;
                req.operation_id = id;
            }
            let dismiss = matches!(
                (action, active),
                (
                    Action::CancelLogin,
                    Action::Login | Action::PollLogin | Action::LoginLink
                )
            );
            if dismiss
                || action == Action::Cancel
                || (action == Action::StopVoice && active == Action::PreviewVoice)
            {
                if !self.canceling {
                    let cancel = Request {
                        action: Action::Cancel as i32,
                        operation_id: id,
                        ..Default::default()
                    };
                    if Desktop::submit(cancel, cx).is_err() {
                        return false;
                    }
                    self.canceling = true;
                    self.busy_delay = None;
                    self.status = tr("正在取消…", "Canceling…").into();
                    cx.notify();
                }
                if !dismiss {
                    return true;
                }
            } else {
                if action != Action::PollLogin {
                    self.notice(
                        tr(
                            "请等待当前操作完成，或先取消操作",
                            "Wait for the current action to finish or cancel it first",
                        ),
                        cx,
                    );
                }
                return false;
            }
        } else if action == Action::Cancel {
            return false;
        }
        req.generation = self.generation;
        if req.room_id == 0 {
            req.room_id = self.room.as_ref().map_or(0, |room| room.id);
        }
        match Desktop::submit(req, cx) {
            Ok(id) => {
                self.pending = Some((id, action));
                self.canceling = false;
                self.busy_delay = (action != Action::PollLogin).then(|| {
                    cx.spawn(async move |view, cx| {
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(150))
                            .await;
                        let _ = view.update(cx, |shell, cx| {
                            shell.busy_delay = None;
                            shell.status = format!("{}…", action_label(action)).into();
                            cx.notify();
                        });
                    })
                });
                return true;
            }
            Err(error) => self.submit_error(error, cx),
        }
        false
    }

    pub(super) fn submit_error(&mut self, error: SubmitError, cx: &mut Context<Self>) {
        self.notice(submit_message(error), cx);
    }
}

pub(crate) fn submit_message(error: SubmitError) -> &'static str {
    match error {
        SubmitError::Full => tr(
            "操作较多，请稍后重试",
            "Too many operations. Try again shortly.",
        ),
        SubmitError::Closed => tr("窗口正在关闭", "Window is closing"),
        SubmitError::TooLarge => tr("提交的内容过大", "Request is too large"),
    }
}
