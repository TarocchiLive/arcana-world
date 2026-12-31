use crate::{Action, Desktop, Page, Shell};
use arcana_bridge::{Job, JobKind, Push, Reply, push, reply, request::Command};
use gpui_kit::{Context, SharedString, Window};

impl Shell {
    pub(crate) fn restore_snapshot(&mut self, cx: &mut Context<Self>) {
        self.request(Command::RestoreWindow, cx);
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
        let Some((id, action)) = self.pending else {
            return;
        };
        if id != reply.id {
            return;
        }
        self.pending = None;
        self.busy_delay = None;
        self.canceling = false;
        if matches!(reply.result, Some(reply::Result::Quit(_))) {
            Desktop::quit(cx);
            return;
        }
        let mut state = reply.state.take().unwrap_or_default();
        if action == Action::RestoreWindow
            && (!reply.error.is_empty()
                || state.identity.is_none()
                || state.settings.is_none()
                || state.outputs.is_none())
        {
            Desktop::restore_failed(self, reply.generation, state.room_cleared, cx);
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
        if changed || state.room_cleared {
            self.room = None;
        }
        if let Some(room) = state.room.take() {
            self.room = Some(room);
        }
        Desktop::confirm(self, action, reply.generation, &state, cx);
        if let Some(identity) = state.identity.take() {
            self.identity = identity;
        }
        if let Some(obs) = state.obs.take() {
            self.obs = obs;
        }
        if matches!(action, Action::Initialize | Action::RestoreWindow) {
            self.version = std::mem::take(&mut state.version).into();
        }
        if action == Action::Initialize {
            self.startup_obs = state.settings.as_ref().is_some_and(|s| s.auto_connect);
        }
        let failed = !reply.error.is_empty();
        self.chrome.accept_theme(action, failed, &state, window, cx);
        if failed {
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
        self.apply_chat(action, &mut reply, &mut state, changed, window, cx);
        self.apply_room(action, &mut reply, &mut state, changed, window, cx);
        self.apply_preferences(action, &mut reply, &mut state, window, cx);
        self.apply_outputs(action, &mut reply, &mut state, window, cx);
        if let Some(job) = state.job.take() {
            self.track_job(job);
        }
        if self.pending.is_none() {
            if (action == Action::Initialize
                || (changed && matches!(action, Action::SaveSettings | Action::ResetSettings)))
                && !self.identity.active_uid.is_empty()
            {
                self.request(Command::QueryRoom, cx);
            } else if self.startup_obs && matches!(action, Action::Initialize | Action::QueryRoom) {
                self.startup_obs = false;
                self.request(Command::ConnectObs, cx);
            }
        }
        Desktop::completed(action, failed, self, cx);
        cx.notify();
    }

    // 宿主主动推送；代次已由 Desktop 核对。
    pub(super) fn receive_push(&mut self, push: Push, window: &mut Window, cx: &mut Context<Self>) {
        match push.body {
            Some(push::Body::Obs(obs)) if self.obs != obs => {
                self.obs = obs;
                cx.notify();
            }
            Some(push::Body::Chat(chat)) => self.push_chat(chat, window, cx),
            Some(push::Body::Thumbnail(thumbnail)) => self.apply_thumbnail(thumbnail, cx),
            Some(push::Body::OverlayMoved(moved)) => self.overlay_moved(moved, cx),
            Some(push::Body::OverlayPreview(preview)) => self.overlay_preview(preview, cx),
            Some(push::Body::Job(job)) => {
                if job.done {
                    self.finish_job(*job, push.notice, window, cx);
                } else {
                    self.track_job(*job);
                    cx.notify();
                }
                return;
            }
            Some(push::Body::Outputs(outputs)) => self.sync_outputs(*outputs, window, cx),
            Some(push::Body::Update(update)) => {
                self.preferences.update.restore(update.url, update.text);
                cx.notify();
            }
            _ => {}
        }
        if !push.notice.is_empty() {
            self.notice(push.notice, cx);
        }
    }

    fn track_job(&mut self, job: Job) {
        if job.kind() == JobKind::CheckUpdate {
            self.update_job = Some(job.id);
        } else {
            self.voice_job = Some(job);
        }
    }

    // 恢复后的窗口可能不知道任务编号；同类任务同时只有一个，按种类清除。
    fn finish_job(
        &mut self,
        job: Job,
        notice: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if job.kind() == JobKind::CheckUpdate {
            self.update_job = None;
            let update = job.update.unwrap_or_default();
            let text = if job.error.is_empty() {
                update.text
            } else {
                job.error.clone()
            };
            self.preferences.update.restore(update.url, text);
        } else {
            self.voice_job = None;
        }
        if let Some(data) = job.outputs {
            self.outputs.replace(data, false, window, cx);
        }
        if job.error.is_empty() {
            if !notice.is_empty() {
                self.feedback(notice.into(), false, cx);
            }
        } else if notice.is_empty() {
            self.notice(job.error, cx);
        } else {
            self.notice(format!("{} · {notice}", job.error), cx);
        }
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
