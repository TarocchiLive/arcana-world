use crate::{Action, Desktop, Page, Shell};
use arcana_bridge::Reply;
use gpui_kit::{Context, SharedString, Window};

impl Shell {
    pub(crate) fn restore_snapshot(&mut self, cx: &mut Context<Self>) {
        self.request(Action::RestoreWindow, cx);
        if self.pending.is_none() {
            Desktop::completed(Action::RestoreWindow, true, self, cx);
        }
        cx.notify();
    }

    pub(super) fn receive(
        &mut self,
        mut reply: Reply,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if reply.id == 0 {
            if reply.generation != 0 && self.generation != reply.generation {
                return;
            }
            if !reply.progress.is_empty()
                && !self.canceling
                && self.pending.is_some_and(|(id, _)| id == reply.operation_id)
            {
                if self.busy_delay.take().is_some() || self.status.as_str() != reply.progress {
                    self.status = reply.progress.into();
                    cx.notify();
                }
                return;
            }
            if reply.chat.is_some() {
                self.apply_chat(Action::Invalid, &mut reply, false, window, cx);
            }
            if !reply.thumbnail.is_empty() {
                self.apply_thumbnail(&mut reply, cx);
            }
            if let Some(obs) = reply.obs
                && self.obs != obs
            {
                self.obs = obs;
                cx.notify();
            }
            if !reply.update_url.is_empty() {
                self.apply_preferences(Action::CheckUpdate, &mut reply, window, cx);
            }
            if reply.overlay_preview.is_some() || reply.overlay_offset.is_some() {
                self.apply_outputs(Action::Invalid, &mut reply, window, cx);
                cx.notify();
            }
            if !reply.notice.is_empty() {
                self.notice(reply.notice, cx);
            }
            return;
        }
        let Some((id, action)) = self.pending else {
            return;
        };
        if id != reply.id {
            return;
        }
        self.pending = None;
        self.busy_delay = None;
        self.canceling = false;
        if reply.quit {
            Desktop::quit(cx);
            return;
        }
        if action == Action::RestoreWindow
            && (!reply.error.is_empty()
                || reply.identity.is_none()
                || reply.settings.is_none()
                || reply.outputs.is_none())
        {
            Desktop::restore_failed(self, &reply, cx);
            if reply.error.is_empty() {
                self.notice(
                    crate::tr("无法恢复主窗口", "Cannot restore the main window"),
                    cx,
                );
            } else {
                self.notice(reply.error, cx);
            }
            Desktop::completed(action, true, self, cx);
            return;
        }
        let changed = self.generation != 0 && self.generation != reply.generation;
        self.generation = reply.generation;
        if changed || reply.room_cleared {
            self.room = None;
        }
        if let Some(room) = reply.room.take() {
            self.room = Some(room);
        }
        Desktop::confirm(self, action, &reply, cx);
        if let Some(identity) = reply.identity.take() {
            self.identity = identity;
        }
        if let Some(obs) = reply.obs {
            self.obs = obs;
        }
        if matches!(action, Action::Initialize | Action::RestoreWindow) {
            self.version = std::mem::take(&mut reply.version).into();
        }
        if action == Action::Initialize {
            self.startup_obs = reply.settings.as_ref().is_some_and(|s| s.auto_connect);
        }
        self.chrome.accept_theme(action, &reply, window, cx);
        if !reply.error.is_empty() {
            let error = if reply.notice.is_empty() {
                reply.error.clone()
            } else {
                format!("{} · {}", reply.notice, reply.error)
            };
            self.notice(error, cx);
        } else if !reply.notice.is_empty() {
            if action == Action::Initialize {
                self.status = std::mem::take(&mut reply.notice).into();
                self.activity.push(self.status.clone(), false);
            } else {
                self.feedback(reply.notice.clone().into(), false, cx);
            }
        } else if action != Action::PollLogin {
            self.status = SharedString::default();
        }
        self.apply_chat(action, &mut reply, changed, window, cx);
        self.apply_room(action, &mut reply, changed, window, cx);
        self.apply_preferences(action, &mut reply, window, cx);
        self.apply_outputs(action, &mut reply, window, cx);
        if self.pending.is_none() {
            if (action == Action::Initialize
                || (changed && matches!(action, Action::SaveSettings | Action::ResetSettings)))
                && !self.identity.active_uid.is_empty()
            {
                self.request(Action::QueryRoom, cx);
            } else if self.startup_obs && matches!(action, Action::Initialize | Action::QueryRoom) {
                self.startup_obs = false;
                self.request(Action::ConnectObs, cx);
            }
        }
        Desktop::completed(action, !reply.error.is_empty(), self, cx);
        cx.notify();
    }

    pub(super) fn notice(&mut self, message: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.feedback(message.into(), true, cx);
    }

    pub(super) fn feedback(
        &mut self,
        message: SharedString,
        warning: bool,
        cx: &mut Context<Self>,
    ) {
        if self.pending.is_none() {
            self.status = if warning {
                SharedString::default()
            } else {
                message.clone()
            };
        }
        // 暂停或向上翻阅时新记录不在视口内，仍需及时提示操作结果。
        if self.page != Page::Activity || !self.activity.following() {
            self.chrome.notify(message.clone(), warning, cx);
        }
        self.activity.push(message, warning);
        cx.notify();
    }
}
