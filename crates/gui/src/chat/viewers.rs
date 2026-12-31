mod panel;

use super::*;
use crate::commands::action;
use ViewerGroup::{Admins, Audience, Blocks, Fleet, Mutes};
use arcana_bridge::{
    ChatMessage, FindViewer, ListedViewer, Moderate, ViewSpeaker, Viewer, ViewerList, ViewerMatch,
    reply,
};
use gpui_kit::component::{
    dialog::DialogId,
    input::{Input, InputState},
};
use std::sync::Arc;

pub(super) struct ViewerDialog {
    pub(super) id: DialogId,
    view: Entity<Viewers>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Members,
    Management,
    List,
    Search,
    Profile,
    Duration,
    Hours,
    Confirm,
}

struct Viewers {
    shell: WeakEntity<Shell>,
    room_id: i64,
    group: ViewerGroup,
    step: Step,
    list: Option<ViewerList>,
    scroll: UniformListScrollHandle,
    target: Viewer,
    sequence: u64,
    remove: bool,
    hours: i64,
    avatar: Option<Arc<RenderImage>>,
    decoding: Option<Task<()>>,
    search: Entity<InputState>,
    duration: Entity<InputState>,
    cancel: FocusHandle,
    busy: Option<Action>,
    error: SharedString,
    result: SharedString,
}

impl Shell {
    pub(super) fn open_viewers(
        &mut self,
        group: ViewerGroup,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_viewers(group, None, window, cx);
    }

    pub(super) fn open_sender(
        &mut self,
        message: &ChatMessage,
        group: Option<ViewerGroup>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_viewers(group.unwrap_or(Audience), Some(message), window, cx);
    }

    fn show_viewers(
        &mut self,
        group: ViewerGroup,
        message: Option<&ChatMessage>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(room) = &self.room else { return };
        if self.pending.is_some() || !self.identity.verified || window.has_active_dialog(cx) {
            return;
        }
        let room_id = room.id;
        let members = message.is_none() && matches!(group, Audience | Fleet);
        let step = if members {
            Step::Members
        } else if message.is_none() {
            Step::Management
        } else {
            match group {
                Audience => Step::Profile,
                Mutes => Step::Duration,
                _ => Step::Confirm,
            }
        };
        let sequence = message.map_or(0, |message| message.sequence);
        let target = message.map_or_else(Viewer::default, |message| Viewer {
            uid: message.uid,
            name: if message.name.is_empty() {
                format!("UID {}", message.uid)
            } else {
                message.name.clone()
            },
            medal: message.medal.clone(),
            ..Default::default()
        });
        let command = if members {
            Some(Command::ListViewers(group as i32))
        } else {
            message.map(|message| {
                Command::ViewSpeaker(ViewSpeaker {
                    sequence,
                    uid: message.uid,
                })
            })
        };
        let busy = command.as_ref().map(action);
        if let Some(command) = command
            && !self.submit(command, cx)
        {
            return;
        }
        let search = input(
            crate::tr(
                "输入 B 站用户名或 UID 查找",
                "Search by Bilibili name or UID",
            ),
            window,
            cx,
        );
        let duration = input(
            crate::tr(
                "禁言小时数（正整数）",
                "Mute duration in hours (whole numbers only)",
            ),
            window,
            cx,
        );
        let shell = cx.weak_entity();
        let view = cx.new(|cx| {
            cx.on_release(Viewers::clear_avatar).detach();
            Viewers {
                shell: shell.clone(),
                room_id,
                group,
                step,
                target,
                sequence,
                busy,
                search,
                duration,
                list: None,
                scroll: UniformListScrollHandle::new(),
                remove: false,
                hours: 0,
                avatar: None,
                decoding: None,
                cancel: cx.focus_handle(),
                error: SharedString::default(),
                result: SharedString::default(),
            }
        });
        let body = view.clone();
        let id = window.open_dialog(cx, move |dialog, _, _| {
            let submit = body.clone();
            let cancel = body.clone();
            dialog
                .entrance(gpui_kit::component::dialog::DialogEntrance::Fade)
                .centered()
                .width(px(if members { 840. } else { 496. }))
                .close_button(false)
                .overlay_closable(false)
                .child(body.clone())
                .on_ok(move |_, window, cx| {
                    submit.update(cx, |view, cx| view.submit_form(window, cx));
                    false
                })
                .on_cancel(move |_, window, cx| {
                    cancel.update(cx, |view, cx| view.dismiss(window, cx));
                    false
                })
        });
        self.chat.dialog = Some(ViewerDialog { id, view });
    }
}

impl ViewerDialog {
    pub(super) fn apply(
        &self,
        action: Action,
        reply: &mut Reply,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.view.update(cx, |view, cx| {
            view.busy = None;
            view.error = reply.error.clone().into();
            let result = reply.result.take();
            match action {
                Action::ListViewers => {
                    if let Some(reply::Result::Viewers(list)) = result {
                        view.list = Some(list);
                    }
                }
                Action::FindViewer => {
                    let (target, avatar) = match result {
                        Some(reply::Result::Match(ViewerMatch { viewer, avatar })) => {
                            (viewer, avatar)
                        }
                        _ => (None, Vec::new()),
                    };
                    view.load_avatar(avatar, cx);
                    if view.step == Step::Search
                        && let Some(target) = target
                    {
                        view.target = target;
                        view.remove = false;
                        view.begin_add(view.group, window, cx);
                    }
                }
                Action::ViewSpeaker | Action::ViewListed => {
                    let avatar = match result {
                        Some(reply::Result::Image(bytes)) => bytes,
                        _ => Vec::new(),
                    };
                    view.load_avatar(avatar, cx);
                }
                Action::Moderate => {
                    view.result = reply.notice.clone().into();
                    if view.sequence != 0 {
                        view.step = Step::Profile;
                    } else if let Some(reply::Result::Viewers(list)) = result {
                        view.list = Some(list);
                        view.search
                            .update(cx, |input, cx| input.set_value("", window, cx));
                        view.step = Step::List;
                    } else if view.error.is_empty() {
                        // 写入已生效但刷新失败，不能继续展示可供操作的旧名单。
                        view.list = None;
                        view.step = Step::Management;
                    } else {
                        view.step = view.return_step();
                    }
                }
                _ => unreachable!(),
            }
            cx.notify();
        });
    }
}

impl Viewers {
    // 头像只属于当前用户，不让全局图片缓存保留每个查看过的观众。
    fn clear_avatar(&mut self, cx: &mut App) {
        self.decoding = None;
        if let Some(image) = self.avatar.take() {
            cx.drop_image(image, None);
        }
    }

    fn load_avatar(&mut self, bytes: Vec<u8>, cx: &mut Context<Self>) {
        self.clear_avatar(cx);
        if bytes.is_empty() {
            return;
        }
        let renderer = cx.svg_renderer();
        let decode = cx.background_spawn(async move {
            Image::from_bytes(ImageFormat::Jpeg, bytes).to_image_data(renderer)
        });
        self.decoding = Some(cx.spawn(async move |view, cx| {
            let image = decode.await.ok();
            let _ = view.update(cx, |view, cx| {
                view.decoding = None;
                view.avatar = image;
                cx.notify();
            });
        }));
    }

    // 同一浮窗内完成多步操作；只有确认页的取消会退回上一步，其他页面的 Esc 关闭整个流程。
    fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.step == Step::Confirm {
            if self.busy != Some(Action::Moderate) {
                self.back(window, cx);
            }
            return;
        }
        let busy = self.busy.is_some();
        let _ = self.shell.update(cx, |shell, cx| {
            if let Some(dialog) = shell.chat.dialog.take() {
                window.close_dialog_by_id(dialog.id, cx);
                if busy {
                    shell.cancel(cx);
                }
            }
        });
    }

    fn return_step(&self) -> Step {
        if self.step == Step::Hours
            || (self.step == Step::Confirm && self.group == Mutes && !self.remove)
        {
            Step::Duration
        } else if self.sequence != 0 {
            Step::Profile
        } else if matches!(self.step, Step::List | Step::Search) {
            Step::Management
        } else if self.remove {
            Step::List
        } else {
            Step::Search
        }
    }

    fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.step {
            Step::Hours => self
                .duration
                .update(cx, |field, cx| field.set_value("", window, cx)),
            Step::Search => self
                .search
                .update(cx, |field, cx| field.set_value("", window, cx)),
            _ => {}
        }
        self.goto(self.return_step(), window, cx);
    }

    fn goto(&mut self, step: Step, window: &mut Window, cx: &mut Context<Self>) {
        self.step = step;
        self.error = SharedString::default();
        self.result = SharedString::default();
        match step {
            Step::Search => self.search.focus_handle(cx).focus(window, cx),
            Step::Hours => self.duration.focus_handle(cx).focus(window, cx),
            Step::Confirm => self.cancel.focus(window, cx),
            _ => {}
        }
        cx.notify();
    }

    fn request(&mut self, command: Command, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        let action = action(&command);
        if self
            .shell
            .update(cx, |shell, cx| shell.submit_to(self.room_id, command, cx))
            .unwrap_or(false)
        {
            self.busy = Some(action);
            self.error = SharedString::default();
            self.result = SharedString::default();
            cx.notify();
        }
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        self.request(Command::ListViewers(self.group as i32), cx);
    }

    fn begin_add(&mut self, group: ViewerGroup, window: &mut Window, cx: &mut Context<Self>) {
        self.group = group;
        self.hours = 0;
        if group == Mutes {
            self.duration
                .update(cx, |field, cx| field.set_value("", window, cx));
            self.goto(Step::Duration, window, cx);
        } else {
            self.goto(Step::Confirm, window, cx);
        }
    }

    fn begin_remove(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        let Some(list) = &self.list else { return };
        self.target = list.entries[index].clone();
        self.remove = true;
        self.hours = 0;
        self.clear_avatar(cx);
        self.goto(Step::Confirm, window, cx);
        let command = Command::ViewListed(ListedViewer {
            group: self.group as i32,
            uid: self.target.uid,
        });
        self.request(command, cx);
    }

    fn submit_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        match self.step {
            Step::Search => {
                let query = self.search.read(cx).value();
                if query.trim().is_empty() {
                    self.error = crate::tr("请输入用户名或 UID", "Enter a username or UID").into();
                    cx.notify();
                    return;
                }
                let command = Command::FindViewer(FindViewer {
                    group: self.group as i32,
                    query: query.trim().to_owned(),
                });
                self.request(command, cx);
            }
            Step::Hours => {
                let text = self.duration.read(cx).value();
                if let Ok(hours) = text.parse::<i64>()
                    && hours > 0
                    && text.bytes().all(|b| b.is_ascii_digit())
                {
                    self.hours = hours;
                    self.goto(Step::Confirm, window, cx);
                } else {
                    self.error = crate::tr(
                        "请输入有效范围内的正整数小时数",
                        "Enter a positive whole number of hours within the supported integer range",
                    )
                    .into();
                    cx.notify();
                }
            }
            _ => {}
        }
    }

    fn confirm(&mut self, cx: &mut Context<Self>) {
        if self.step != Step::Confirm || self.decoding.is_some() {
            return;
        }
        let command = Command::Moderate(Moderate {
            group: self.group as i32,
            uid: self.target.uid,
            hours: self.hours,
            remove: self.remove,
            sequence: self.sequence,
        });
        self.request(command, cx);
    }
}
