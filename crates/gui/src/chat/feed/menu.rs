use super::*;
use message::has_speaker;

static ITEMS: std::sync::LazyLock<[&'static str; 7]> = std::sync::LazyLock::new(|| {
    [
        crate::tr("复制正文", "Copy message"),
        crate::tr("复制 UID", "Copy UID"),
        crate::tr("查看用户", "View user"),
        crate::tr("打开主页", "Open homepage"),
        crate::tr("禁言", "Mute"),
        crate::tr("加入黑名单", "Add to blacklist"),
        crate::tr("设为房管", "Set as moderator"),
    ]
});

pub(super) struct MessageMenu {
    pub(super) message: Rc<ChatMessage>,
    position: Point<Pixels>,
    restore: FocusHandle,
    selected: usize,
}

impl MessageMenu {
    fn items(&self) -> &'static [&'static str] {
        if has_speaker(&self.message) {
            &*ITEMS
        } else {
            &ITEMS[..1]
        }
    }
}

impl Feed {
    pub(super) fn hide_menu(
        &mut self,
        restore: bool,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) {
        if let Some(menu) = self.menu.take() {
            if restore {
                if self.current(&menu.message) {
                    menu.restore.focus(window, cx);
                } else {
                    self.focus.focus(window, cx);
                }
            }
            cx.notify();
        }
    }

    pub(super) fn menu_trigger(
        &self,
        message: &Rc<ChatMessage>,
        open: bool,
        shell: &Entity<Shell>,
    ) -> impl IntoElement + use<> {
        let shell = shell.clone();
        let message = message.clone();
        div()
            .id(("chat-actions", message.sequence))
            .tab_index(0)
            .role(Role::Button)
            .aria_label(tr_format!(
                "消息操作：{}",
                "Message actions: {}",
                message.name
            ))
            .aria_expanded(open)
            .aria_keyshortcuts("Shift+F10")
            .cursor_pointer()
            .flex_none()
            .rounded(px(5.))
            .px_2()
            .line_height(px(24.))
            .text_size(px(12.))
            .when(!open, |el| {
                el.opacity(0.)
                    .group_hover("chat-row", |s| s.opacity(1.))
                    .focus_visible(|s| s.opacity(1.))
            })
            .child(crate::tr("操作", "Actions"))
            .on_click(move |_, window, cx| {
                shell.update(cx, |shell, cx| {
                    if open {
                        shell.chat.feed.hide_menu(true, window, cx);
                    } else {
                        shell.show_chat_menu(&message, None, window, cx);
                    }
                });
            })
    }
}

impl Shell {
    pub(super) fn show_chat_menu(
        &mut self,
        message: &Rc<ChatMessage>,
        pointer: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let feed = &mut self.chat.feed;
        if self.pending.is_some() || window.has_active_dialog(cx) || !feed.current(message) {
            return;
        }
        let position = pointer.unwrap_or_else(|| {
            let rows = feed.visible();
            let bounds = rows
                .binary_search_by_key(&message.sequence, |row| row.sequence)
                .ok()
                .and_then(|index| feed.list.bounds_for_item(index))
                .unwrap_or_else(|| feed.list.viewport_bounds());
            point(bounds.right() - px(200.), bounds.bottom() + px(4.))
        });
        let restore = window
            .focused(cx)
            .filter(|focus| feed.focus.contains_focused(window, cx) && focus != &feed.menu_focus)
            .unwrap_or_else(|| feed.focus.clone());
        feed.menu = Some(MessageMenu {
            message: message.clone(),
            position,
            restore,
            selected: 0,
        });
        feed.menu_focus.focus(window, cx);
        cx.notify();
    }

    fn chat_menu_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = &mut self.chat.feed.menu else {
            return;
        };
        let count = menu.items().len();
        let index = menu.selected;
        match event.keystroke.key.as_str() {
            "up" => menu.selected = (index + count - 1) % count,
            "down" => menu.selected = (index + 1) % count,
            "home" => menu.selected = 0,
            "end" => menu.selected = count - 1,
            "enter" | "space" => self.chat_menu_action(index, window, cx),
            "escape" | "tab" => self.chat.feed.hide_menu(true, window, cx),
            _ => return,
        }
        cx.stop_propagation();
        window.prevent_default();
        cx.notify();
    }

    fn chat_menu_action(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = &self.chat.feed.menu else {
            return;
        };
        let message = menu.message.clone();
        self.chat.feed.hide_menu(true, window, cx);
        if !self.chat.feed.current(&message) || self.pending.is_some() {
            return;
        }
        match index {
            0 | 1 => {
                let value = if index == 0 {
                    message.text.clone()
                } else {
                    message.uid.to_string()
                };
                cx.write_to_clipboard(ClipboardItem::new_string(value));
                self.feedback(crate::tr("已复制。", "Copied.").into(), false, cx);
            }
            2 => self.view_sender(&message, None, window, cx),
            3 => crate::open_link(cx, &format!("https://space.bilibili.com/{}", message.uid)),
            4 => self.view_sender(&message, Some(ViewerGroup::Mutes), window, cx),
            5 => self.view_sender(&message, Some(ViewerGroup::Blocks), window, cx),
            6 => self.view_sender(&message, Some(ViewerGroup::Admins), window, cx),
            _ => unreachable!(),
        }
    }

    pub(super) fn view_sender(
        &mut self,
        message: &ChatMessage,
        group: Option<ViewerGroup>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if has_speaker(message) && self.chat.feed.current(message) {
            self.open_sender(message, group, window, cx);
        }
    }

    pub(in crate::chat) fn chat_menu(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let menu = self.chat.feed.menu.as_ref()?;
        let theme = cx.theme();
        let mut items = column()
            .id("chat-menu")
            .track_focus(&self.chat.feed.menu_focus)
            .role(Role::Menu)
            .aria_label(crate::tr("消息操作", "Message actions"))
            .occlude()
            .w(px(190.))
            .gap_0()
            .p(px(5.))
            .bg(theme.background)
            .border_1()
            .border_color(theme.border)
            .rounded(px(10.))
            .shadow_lg()
            .on_mouse_down_out(
                cx.listener(|shell, _, window, cx| shell.chat.feed.hide_menu(false, window, cx)),
            )
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .capture_key_down(
                cx.listener(|shell, event, window, cx| shell.chat_menu_key(event, window, cx)),
            );
        for (index, &label) in menu.items().iter().enumerate() {
            if index == 4 {
                items = items.child(div().w_full().h_px().my_1().bg(theme.border));
            }
            let danger = matches!(index, 4 | 5);
            let hover = if danger {
                theme.danger.opacity(0.12)
            } else {
                surface2(cx)
            };
            items = items.child(
                row()
                    .id(("chat-menu-item", index))
                    .role(Role::MenuItem)
                    .w_full()
                    .h(px(34.))
                    .px(px(10.))
                    .cursor_pointer()
                    .rounded(px(6.))
                    .when(danger, |el| el.text_color(theme.danger))
                    .when(index == menu.selected, |el| {
                        el.bg(hover).aria_active_descendant()
                    })
                    .hover(move |s| s.bg(hover))
                    .child(label)
                    .on_click(cx.listener(move |shell, _, window, cx| {
                        shell.chat_menu_action(index, window, cx)
                    })),
            );
        }
        Some(
            deferred(
                anchored()
                    .position(menu.position)
                    .snap_to_window_with_margin(Edges::all(px(8.)))
                    .child(items),
            )
            .with_priority(2)
            .into_any_element(),
        )
    }
}
