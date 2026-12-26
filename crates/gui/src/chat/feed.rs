mod menu;
mod message;

use super::*;
use arcana_engine::ChatMessage;
use menu::MessageMenu;
use std::{collections::VecDeque, rc::Rc};

type Messages = VecDeque<Rc<ChatMessage>>;

pub(super) struct Feed {
    live: Messages,
    frozen: Option<Messages>,
    list: ListState,
    focus: FocusHandle,
    unread: bool,
    menu: Option<MessageMenu>,
    menu_focus: FocusHandle,
}

impl Feed {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Shell>) -> Self {
        let list = ListState::new(0, ListAlignment::Top, px(240.));
        list.set_follow_mode(FollowMode::Tail);
        let shell = cx.weak_entity();
        list.set_scroll_handler(move |_, window, cx| {
            // 列表仍持有可变借用，延迟到滚动事件结束再读取锚点。
            let shell = shell.clone();
            window.defer(cx, move |window, cx| {
                let _ = shell.update(cx, |shell, cx| {
                    let feed = &mut shell.chat.feed;
                    feed.hide_menu(true, window, cx);
                    if feed.unread && feed.near_end() {
                        feed.unread = false;
                        cx.notify();
                    }
                });
            });
        });
        let menu_focus = cx.focus_handle();
        cx.on_blur(&menu_focus, window, |shell, window, cx| {
            shell.chat.feed.hide_menu(false, window, cx);
        })
        .detach();
        cx.observe_window_bounds(window, |shell, window, cx| {
            shell.chat.feed.hide_menu(true, window, cx);
        })
        .detach();
        Self {
            live: Messages::new(),
            frozen: None,
            list,
            focus: cx.focus_handle(),
            unread: false,
            menu: None,
            menu_focus,
        }
    }

    pub(super) fn clear(&mut self) {
        self.live = Messages::new();
        self.frozen = None;
        self.menu = None;
        self.list.reset(0);
        self.follow();
    }

    fn visible(&self) -> &Messages {
        self.frozen.as_ref().unwrap_or(&self.live)
    }

    fn current(&self, message: &ChatMessage) -> bool {
        self.live
            .binary_search_by_key(&message.sequence, |item| item.sequence)
            .is_ok_and(|index| self.live[index].as_ref() == message)
    }

    fn near_end(&self) -> bool {
        self.list.is_following_tail()
            || self.list.item_count() == 0
            || self
                .list
                .bounds_for_item(self.list.item_count() - 1)
                .is_some_and(|last| last.bottom() - self.list.viewport_bounds().bottom() < px(70.))
    }

    fn follow(&mut self) {
        self.list.set_follow_mode(FollowMode::Tail);
        self.unread = false;
    }

    pub(super) fn paused(&self) -> bool {
        self.frozen.is_some()
    }

    pub(super) fn toggle_pause(&mut self) {
        if let Some(previous) = self.frozen.take() {
            self.replace_rows(&previous);
        } else {
            // 只冻结消息引用，不复制正文。后台和暂停视图分别受显示条数限制。
            self.frozen = Some(self.live.clone());
        }
    }

    // 重新筛选、撤回、恢复更新时，用序号找回原来正在阅读的那一行。
    fn replace_rows(&mut self, previous: &Messages) {
        let follow = self.near_end();
        let mut anchor = self.list.logical_scroll_top();
        self.list.reset(self.live.len());
        if follow || self.live.is_empty() {
            self.follow();
        } else {
            if let Some(message) = previous.get(anchor.item_ix) {
                anchor.item_ix = self
                    .live
                    .binary_search_by_key(&message.sequence, |item| item.sequence)
                    .unwrap_or_else(|index| index.min(self.live.len() - 1));
            }
            self.list.scroll_to(anchor);
            self.unread |=
                self.live.back().map(|m| m.sequence) != previous.back().map(|m| m.sequence);
        }
    }

    pub(super) fn receive(
        &mut self,
        messages: Vec<ChatMessage>,
        reset: bool,
        limit: usize,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) {
        let skip = messages.len().saturating_sub(limit);
        let messages = messages.into_iter().skip(skip).map(Rc::new);
        if reset {
            let next = messages.collect();
            let previous = std::mem::replace(&mut self.live, next);
            if !self.paused() {
                self.replace_rows(&previous);
            }
        } else {
            let added = messages.len();
            let removed = (self.live.len() + added).saturating_sub(limit);
            if added == 0 && removed == 0 {
                return;
            }
            self.live.drain(..removed);
            let start = self.live.len();
            self.live.extend(messages);
            if !self.paused() {
                let follow = self.near_end();
                // 仅增删两端，保留中间行的测量结果及屏幕上的像素偏移。
                if removed > 0 {
                    self.list.splice(0..removed, 0);
                }
                if added > 0 {
                    self.list.splice(start..start, added);
                }
                if follow || self.live.is_empty() {
                    self.follow();
                } else {
                    self.unread |= added > 0;
                }
            }
        }
        if self
            .menu
            .as_ref()
            .is_some_and(|menu| !self.current(&menu.message))
        {
            self.hide_menu(true, window, cx);
        }
    }

    fn scroll_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Shell>) {
        let height = self.list.viewport_bounds().size.height;
        match event.keystroke.key.as_str() {
            "home" => self.list.scroll_to(ListOffset::default()),
            "end" => self.follow(),
            "up" => self.list.scroll_by(-px(36.)),
            "down" => self.list.scroll_by(px(36.)),
            "pageup" => self.list.scroll_by(-height),
            "pagedown" => self.list.scroll_by(height),
            _ => return,
        }
        if self.near_end() {
            self.unread = false;
        }
        cx.stop_propagation();
        cx.notify();
    }
}

impl Shell {
    pub(in crate::chat) fn chat_messages(&self, cx: &Context<Self>) -> Div {
        let feed = &self.chat.feed;
        let shell = cx.entity();
        let paused = feed.paused();
        let warning = cx.theme().warning;
        let mut content = div()
            .id("chat-feed")
            .role(Role::Log)
            .aria_label(crate::tr("实时弹幕", "Live chat"))
            .track_focus(&feed.focus)
            .tab_index(0)
            .size_full()
            .min_h_0()
            .min_w_0()
            .on_key_down(cx.listener(|shell, event, _, cx| shell.chat.feed.scroll_key(event, cx)));
        if feed.visible().is_empty() {
            content = content.child(div().flex().justify_center().p_6().text_center().child(
                muted(if self.room.is_some() {
                    crate::tr("观众消息会显示在这里。开播时保持此页打开，不错过每一次互动。", "Your audience appears here. Keep this page open while you run the show.")
                } else {
                    crate::tr("请先在直播台载入直播间。", "Load your room in Studio first.")
                }),
            ));
        } else {
            content = content
                .child(
                    list(feed.list.clone(), move |index, window, cx| {
                        let feed = &shell.read(cx).chat.feed;
                        feed.message_row(index, &shell, window, cx)
                    })
                    .size_full(),
                )
                .vertical_scrollbar(&feed.list);
        }
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .when(paused, |el| {
                el.border_2().border_color(warning.opacity(0.2))
            })
            .child(content)
            .when(paused, |el| {
                el.child(
                    row()
                        .absolute()
                        .top_2()
                        .left_0()
                        .right_0()
                        .justify_center()
                        .child(
                            div().rounded_full().bg(cx.theme().background).child(
                                div()
                                    .rounded_full()
                                    .px_3()
                                    .py(px(3.))
                                    .bg(warning.opacity(0.14))
                                    .text_color(warning)
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(crate::tr(
                                        "已暂停显示，后台仍在接收。",
                                        "Updates paused; receiving continues.",
                                    )),
                            ),
                        ),
                )
            })
            .when(feed.unread && !feed.near_end(), |el| {
                el.child(
                    row()
                        .absolute()
                        .bottom_3()
                        .left_0()
                        .right_0()
                        .justify_center()
                        .child(
                            button("chat-jump", crate::tr("最新消息", "Latest messages"))
                                .primary()
                                .rounded(px(99.))
                                .on_click(cx.listener(|shell, _, _, cx| {
                                    shell.chat.feed.follow();
                                    cx.notify();
                                })),
                        ),
                )
            })
    }
}
