mod feed;
mod viewers;

use crate::{Action, Page, Shell, ui::*};
use arcana_bridge::{ChatFeed, ChatPush, Reply, Request, State, ViewerGroup, request::Command};
use feed::Feed;
use gpui_kit::{
    component::{
        ActiveTheme, Disableable, WindowExt,
        button::{Button, ButtonVariants},
        input::{InputEvent, Textarea, TextareaState},
        scroll::ScrollableElement,
    },
    prelude::*,
    *,
};
use viewers::ViewerDialog;

pub(super) struct Chat {
    pub(super) connected: bool,
    room_id: i64,
    visit: u64,
    audience: SharedString,
    feed: Feed,
    dialog: Option<ViewerDialog>,
    draft: Entity<TextareaState>,
    window: AnyWindowHandle,
    clear_on_success: bool,
}

impl Chat {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Shell>) -> Self {
        let draft = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 5)
                .submit_on_enter(true)
                .placeholder(crate::tr("请先载入直播间", "Load your room first"))
        });
        // 输入法组词期间只有状态通知，没有 Change；回执不能覆盖尚未上屏的输入。
        let mut marked_len = None;
        cx.observe(&draft, move |shell, draft, cx| {
            let input = draft.read(cx);
            let next = input.is_composing().then(|| input.text().len_chars());
            if marked_len != next {
                marked_len = next;
                shell.chat.clear_on_success = false;
                cx.notify();
            }
        })
        .detach();
        cx.subscribe_in(
            &draft,
            window,
            |shell, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => {
                    // 发送期间即使改成同样长度的文字，回执也不能清掉新稿。
                    shell.chat.clear_on_success = false;
                    cx.notify();
                }
                InputEvent::PressEnter { shift: false, .. } => shell.send_chat(window, cx),
                InputEvent::Focus | InputEvent::Blur => cx.notify(),
                _ => {}
            },
        )
        .detach();
        Self {
            connected: false,
            room_id: 0,
            visit: 0,
            audience: SharedString::default(),
            feed: Feed::new(window, cx),
            dialog: None,
            draft,
            window: window.window_handle(),
            clear_on_success: false,
        }
    }

    fn leave(&mut self, cx: &mut Context<Shell>) {
        self.feed.clear();
        self.audience = SharedString::default();
        self.clear_on_success = false;
        if self.draft.read(cx).text().len_chars() != 0 {
            let window = self.window;
            let draft = self.draft.clone();
            cx.defer(move |cx| {
                let _ = window.update(cx, |_, window, cx| {
                    draft.update(cx, |input, cx| input.set_value("", window, cx));
                });
            });
        }
    }

    fn placeholder(&self) -> &'static str {
        if self.room_id == 0 {
            crate::tr("请先载入直播间", "Load your room first")
        } else {
            crate::tr("发送弹幕，Enter 发送", "Message · Enter to send")
        }
    }
}

impl Shell {
    // 订阅只影响窗口展示；监听、历史入库和输出不依赖当前页面。
    pub(super) fn set_chat_visible(&mut self, visible: bool, cx: &mut Context<Self>) -> bool {
        let request = Request {
            command: Some(Command::ChatVisible(visible)),
            ..Default::default()
        };
        match crate::Desktop::submit(request, cx) {
            Ok(id) => {
                self.chat.visit = id;
                if !visible {
                    self.chat.leave(cx);
                }
                true
            }
            Err(error) => {
                self.submit_error(error, cx);
                false
            }
        }
    }

    pub(super) fn apply_chat(
        &mut self,
        action: Action,
        reply: &mut Reply,
        state: &mut State,
        changed_identity: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let room_id = self.room.as_ref().map_or(0, |room| room.id);
        let changed = changed_identity || self.chat.room_id != room_id;
        let sent = action == Action::SendChat
            && std::mem::take(&mut self.chat.clear_on_success)
            && reply.error.is_empty();
        if changed || sent {
            self.chat.clear_on_success = false;
            self.chat
                .draft
                .update(cx, |input, cx| input.set_value("", window, cx));
        }
        if changed {
            self.chat.room_id = room_id;
            let hint = self.chat.placeholder();
            self.chat
                .draft
                .update(cx, |input, cx| input.set_placeholder(hint, window, cx));
            self.chat.connected = false;
            self.chat.audience = SharedString::default();
            self.chat.feed.clear();
            if let Some(dialog) = self.chat.dialog.take() {
                window.close_dialog_by_id(dialog.id, cx);
            }
        }
        if changed {
            cx.notify();
        }
        if let Some(feed) = state.chat.take() {
            self.show_feed(feed, true, window, cx);
        }
        if matches!(
            action,
            Action::ListViewers
                | Action::FindViewer
                | Action::ViewSpeaker
                | Action::ViewListed
                | Action::Moderate
        ) && let Some(dialog) = &self.chat.dialog
        {
            dialog.apply(action, reply, window, cx);
        }
    }

    // 推送的连接状态在各页共用，正文只接受本次访问的分片。
    pub(super) fn push_chat(
        &mut self,
        push: ChatPush,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(feed) = push.feed {
            self.show_feed(feed, push.visit == self.chat.visit, window, cx);
        }
    }

    fn show_feed(
        &mut self,
        feed: ChatFeed,
        current: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if feed.room_id != self.chat.room_id {
            return;
        }
        let mut redraw = self.chat.connected != feed.connected;
        self.chat.connected = feed.connected;
        if self.page == Page::Chat && current {
            if self.chat.audience.as_str() != feed.audience {
                self.chat.audience = feed.audience.into();
                redraw = true;
            }
            redraw |=
                self.chat
                    .feed
                    .receive(feed.messages, feed.reset, feed.limit as usize, window, cx);
        }
        if redraw {
            cx.notify();
        }
    }

    fn can_send_chat(&self, input: &TextareaState) -> bool {
        self.chat.room_id > 0
            && self.identity.verified
            && self.pending.is_none()
            && !input.is_composing()
            && input.text().len_chars() <= 40
            && input.text().chunks().any(|chunk| !chunk.trim().is_empty())
    }

    fn send_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.page != Page::Chat || window.has_active_dialog(cx) {
            return;
        }
        let input = self.chat.draft.read(cx);
        if !self.can_send_chat(input) {
            return;
        }
        let text = input.text().to_string();
        if self.submit(Command::SendChat(text), cx) {
            self.chat.clear_on_success = true;
            self.chat
                .draft
                .update(cx, |input, cx| input.focus(window, cx));
            cx.notify();
        }
    }

    fn chat_composer(&self, window: &Window, cx: &Context<Self>) -> Div {
        let focused = self.chat.draft.focus_handle(cx).is_focused(window);
        // set_value 不触发 Change，计数与按钮直接读取当前正文。
        let input = self.chat.draft.read(cx);
        let length = input.text().len_chars();
        let theme = cx.theme();
        div()
            .flex_none()
            .p_3()
            .border_t_1()
            .border_color(theme.border)
            .child(
                row()
                    .gap_2()
                    .p(px(6.))
                    .pl_1()
                    .rounded(px(10.))
                    .border_1()
                    .border_color(if focused { theme.primary } else { theme.border })
                    .child(
                        div().flex_1().min_w_0().child(
                            Textarea::new(&self.chat.draft)
                                .aria_label(crate::tr("发送到直播间", "Send to your live room"))
                                .appearance(false)
                                .bordered(false),
                        ),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(12.))
                            .text_color(theme.muted_foreground)
                            .when(length > 40, |el| {
                                el.text_color(theme.danger).font_weight(FontWeight::BOLD)
                            })
                            .child(format!("{length} / 40")),
                    )
                    .child(
                        button("chat-send", crate::tr("发送", "Send"))
                            .primary()
                            .disabled(!self.can_send_chat(input))
                            .on_click(
                                cx.listener(|shell, _, window, cx| shell.send_chat(window, cx)),
                            ),
                    ),
            )
    }

    fn chat_header(&self, cx: &Context<Self>) -> Div {
        let room: SharedString = match &self.room {
            Some(room) => {
                let title = if room.title.is_empty() {
                    crate::tr("未设置标题", "Untitled room")
                } else {
                    &room.title
                };
                tr_format!("{title} · 房间 {}", "{title} · Room {}", room.id).into()
            }
            None => crate::tr(
                "请先在直播台载入房间，再收发弹幕。",
                "Load your room in Studio to receive and send messages.",
            )
            .into(),
        };
        let paused = self.chat.feed.paused();
        row()
            .flex_none()
            .p_3()
            .pl(px(18.))
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .gap_0()
                    .child(heading(if paused {
                        crate::tr("弹幕显示已暂停", "Chat updates paused")
                    } else {
                        crate::tr("实时弹幕", "Live chat")
                    }))
                    .child(muted(room).truncate()),
            )
            .child(
                button(
                    "chat-pause",
                    if paused {
                        crate::tr("恢复更新", "Resume updates")
                    } else {
                        crate::tr("暂停更新", "Pause updates")
                    },
                )
                .ghost()
                .compact()
                .when(paused, |b| {
                    b.bg(cx.theme().warning.opacity(0.14))
                        .text_color(cx.theme().warning)
                })
                .on_click(cx.listener(|shell, _, _, cx| {
                    shell.chat.feed.toggle_pause();
                    cx.notify();
                })),
            )
    }

    fn chat_side(&self, width: Pixels, cx: &Context<Self>) -> AnyElement {
        let compact = width <= px(900.);
        let disabled = self.room.is_none() || !self.identity.verified || self.show_busy();
        let audience = if self.chat.audience.is_empty() {
            crate::tr("观众 —", "Viewers —").into()
        } else {
            self.chat.audience.clone()
        };
        let tools = [
            (ViewerGroup::Audience, audience),
            (ViewerGroup::Fleet, crate::tr("大航海", "Fleet").into()),
            (ViewerGroup::Admins, crate::tr("房管", "Moderators").into()),
            (ViewerGroup::Blocks, crate::tr("黑名单", "Blacklist").into()),
            (
                ViewerGroup::Mutes,
                crate::tr("禁言名单", "Muted users").into(),
            ),
        ];
        let buttons = column()
            .gap_1()
            .flex_none()
            .when(compact, |el| el.flex_row())
            .children(tools.into_iter().map(|(group, label)| {
                Button::new(("chat-tool", group as usize))
                    .label(label)
                    .disabled(disabled)
                    .bg(cx.theme().background)
                    .when(group == ViewerGroup::Audience, |b| {
                        b.font_weight(FontWeight::SEMIBOLD)
                            .tooltip(crate::tr("查看观众列表", "Open viewer list"))
                    })
                    .when_else(
                        compact,
                        |b| b.compact(),
                        |b| b.w_full().h(px(36.)).justify_start(),
                    )
                    .on_click(cx.listener(move |shell, _, window, cx| {
                        shell.open_viewers(group, window, cx);
                    }))
            }));
        if compact {
            row()
                .w_full()
                .h(px(48.))
                .flex_none()
                .px_3()
                .bg(cx.theme().background)
                .border_b_1()
                .border_color(cx.theme().border)
                .child(buttons)
                .overflow_x_scrollbar()
                .into_any_element()
        } else {
            column()
                .flex_none()
                .w(px(if width <= px(1100.) { 240. } else { 280. }))
                .h_full()
                .gap(px(10.))
                .child(
                    muted(crate::tr("观众与管理", "Viewers & moderation"))
                        .px_1()
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(buttons)
                .overflow_y_scrollbar()
                .into_any_element()
        }
    }

    pub(super) fn chat(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let width = window.viewport_size().width;
        let panel = column()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .gap_0()
            .overflow_hidden()
            .when(width > px(900.), |el| {
                el.rounded(px(12.))
                    .border_1()
                    .border_color(cx.theme().border)
            })
            .bg(cx.theme().background)
            .child(self.chat_header(cx))
            .child(self.chat_messages(cx))
            .child(self.chat_composer(window, cx));
        let side = self.chat_side(width, cx);
        let layout = if width <= px(900.) {
            column().gap_0().child(side).child(panel)
        } else {
            div()
                .flex()
                .flex_row()
                .gap(px(18.))
                .child(panel)
                .child(side)
        };
        layout
            .size_full()
            .min_h_0()
            .min_w_0()
            .children(self.chat_menu(cx))
            .into_any_element()
    }
}
