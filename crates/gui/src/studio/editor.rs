use crate::{Action, Shell, ui::*};
use arcana_engine::{Blocklist, Reply, Request, Room, RoomChanges};
use gpui_kit::{
    base::input::Rope,
    component::{
        ActiveTheme, Disableable, WindowExt,
        button::{Button, ButtonVariants},
        input::{Input, InputEvent, InputState},
        menu::{DropdownMenu, PopupMenuItem},
        scroll::ScrollableElement,
    },
    prelude::*,
    *,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Field {
    Title,
    Announcement,
    Tags,
    Global,
    Voice,
}

impl Field {
    const ALL: [Self; 5] = [
        Self::Title,
        Self::Announcement,
        Self::Tags,
        Self::Global,
        Self::Voice,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Title => crate::tr("标题", "Title"),
            Self::Announcement => crate::tr("公告", "Notice"),
            Self::Tags => crate::tr("标签", "Tags"),
            Self::Global => crate::tr("全局屏蔽词", "Global block words"),
            Self::Voice => crate::tr("播报屏蔽词", "Speech block words"),
        }
    }

    fn is_text(self) -> bool {
        matches!(self, Self::Title | Self::Announcement)
    }
}

struct Draft {
    input: Entity<InputState>,
    confirmed: Rope,
}

impl Draft {
    fn dirty(&self, cx: &App) -> bool {
        self.input.read(cx).text() != &self.confirmed
    }

    fn reset(&mut self, value: &str, window: &mut Window, cx: &mut App) {
        if self.input.read(cx).text() != value {
            self.input
                .update(cx, |input, cx| input.set_value(value, window, cx));
        }
        self.confirmed = self.input.read(cx).text().clone();
    }
}

pub(super) struct RoomEditor {
    pub(super) room_id: Option<i64>,
    fields: [Draft; Field::ALL.len()],
    words: Option<Blocklist>,
    global_scroll: UniformListScrollHandle,
    voice_scroll: UniformListScrollHandle,
    // 只清除这次添加或保存的草稿；提交后新输入的内容以及另一组屏蔽词不受影响。
    submitted: Option<(Field, Rope)>,
}

impl RoomEditor {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Shell>) -> Self {
        let fields = Field::ALL.map(|field| {
            let input = input(
                match field {
                    Field::Tags => crate::tr(
                        "输入标签后回车，多个标签用逗号分隔",
                        "Type a tag and press Enter; separate several with commas",
                    ),
                    Field::Global | Field::Voice => crate::tr(
                        "输入屏蔽词后回车，多个词用逗号分隔",
                        "Type a word and press Enter; separate several with commas",
                    ),
                    _ => "",
                },
                window,
                cx,
            );
            cx.subscribe(
                &input,
                move |shell, input, event: &InputEvent, cx| match event {
                    InputEvent::Change if field.is_text() => cx.notify(),
                    InputEvent::PressEnter { .. } if !input.read(cx).is_composing() => {
                        shell.save_field(field, None, cx);
                    }
                    _ => {}
                },
            )
            .detach();
            Draft {
                input,
                confirmed: Rope::new(),
            }
        });
        Self {
            fields,
            room_id: None,
            words: None,
            global_scroll: UniformListScrollHandle::new(),
            voice_scroll: UniformListScrollHandle::new(),
            submitted: None,
        }
    }

    pub(super) fn clear_room(&mut self, window: &mut Window, cx: &mut App) {
        self.room_id = None;
        self.submitted = None;
        for field in [Field::Title, Field::Announcement, Field::Tags] {
            self.fields[field as usize].reset("", window, cx);
        }
    }

    pub(super) fn apply(
        &mut self,
        room: Option<&Room>,
        action: Action,
        reply: &mut Reply,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(words) = reply.blocklist.take() {
            self.words = Some(words);
        }
        if matches!(action, Action::SaveRoom | Action::SaveBlocklist)
            && let Some((field, submitted)) = self.submitted.take()
            && reply.error.is_empty()
        {
            let draft = &mut self.fields[field as usize];
            if draft.input.read(cx).text() == &submitted {
                draft.reset(
                    match field {
                        Field::Title => room.map_or("", |room| room.title.as_str()),
                        Field::Announcement => room.map_or("", |room| room.announcement.as_str()),
                        _ => "",
                    },
                    window,
                    cx,
                );
            }
        }
        let Some(room) = room else { return };
        if self.room_id.is_some()
            && !matches!(
                action,
                Action::QueryRoom
                    | Action::RefreshRoom
                    | Action::SaveRoom
                    | Action::SwitchAccount
                    | Action::ConfirmLogin
                    | Action::DeleteAccount
            )
        {
            return;
        }
        self.room_id = Some(room.id);
        for (field, text) in [
            (Field::Title, &room.title),
            (Field::Announcement, &room.announcement),
        ] {
            let draft = &mut self.fields[field as usize];
            if !draft.dirty(cx) {
                draft.reset(text, window, cx);
            } else if draft.confirmed != text.as_str() {
                draft.confirmed = Rope::from(text.as_str());
            }
        }
    }
}

impl Shell {
    pub(crate) fn room_has_drafts(&self, cx: &App) -> bool {
        [Field::Title, Field::Announcement, Field::Tags]
            .into_iter()
            .any(|field| self.studio.editor.fields[field as usize].dirty(cx))
    }

    fn field_words(&self, field: Field) -> Option<&[String]> {
        match field {
            Field::Global => Some(&self.studio.editor.words.as_ref()?.global),
            Field::Voice => Some(&self.studio.editor.words.as_ref()?.tts),
            Field::Tags => self
                .room
                .as_ref()
                .filter(|room| room.tags_loaded)
                .map(|room| room.tags.as_slice()),
            _ => None,
        }
    }

    fn save_field(&mut self, field: Field, remove: Option<usize>, cx: &mut Context<Self>) {
        if self.pending.is_some() {
            return self.notice(
                crate::tr(
                    "请等待当前操作完成，或先取消操作",
                    "Wait for the current action to finish or cancel it first",
                ),
                cx,
            );
        }
        let draft = &self.studio.editor.fields[field as usize];
        let input = draft.input.read(cx);
        if field.is_text() && (self.room.is_none() || !draft.dirty(cx)) {
            return;
        }
        let value = if remove.is_none() {
            input.text().to_string()
        } else {
            String::new()
        };
        if remove.is_none() && value.trim().is_empty() {
            match field {
                Field::Title => {
                    return self.notice(crate::tr("直播标题不能为空", "Enter a stream title"), cx);
                }
                Field::Announcement => {}
                _ => return,
            }
        }
        let mut request = Request::default();
        match field {
            Field::Global | Field::Voice => {
                let Some(mut words) = self.studio.editor.words.clone() else {
                    return;
                };
                let list = if field == Field::Global {
                    &mut words.global
                } else {
                    &mut words.tts
                };
                if let Some(i) = remove {
                    list.remove(i);
                } else {
                    if value
                        .split([',', '，', '、', ';', '；', '\n', '\r'])
                        .any(|word| word.trim().chars().count() > 50)
                    {
                        return self.notice(
                            crate::tr(
                                "单个屏蔽词最多 50 个字",
                                "Use at most 50 characters per block word.",
                            ),
                            cx,
                        );
                    }
                    list.push(value);
                }
                request.action = Action::SaveBlocklist as i32;
                request.blocklist = Some(words);
            }
            _ => {
                let mut changes = RoomChanges::default();
                match field {
                    Field::Title => changes.title = Some(value),
                    Field::Announcement => changes.announcement = Some(value),
                    Field::Tags => {
                        let Some(tags) = self.field_words(field) else {
                            return;
                        };
                        let mut desired = String::new();
                        for (i, tag) in tags.iter().enumerate() {
                            if remove != Some(i) {
                                desired.push_str(tag);
                                desired.push(',');
                            }
                        }
                        if remove.is_none() {
                            desired.push_str(&value);
                        }
                        changes.tags = Some(desired);
                    }
                    _ => unreachable!(),
                }
                request.action = Action::SaveRoom as i32;
                request.room = Some(changes);
            }
        }
        let submitted = remove.is_none().then(|| (field, input.text().clone()));
        if self.submit(request, cx) {
            self.studio.editor.submitted = submitted;
        }
    }

    fn remove_word(
        &mut self,
        field: Field,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if field != Field::Tags {
            return self.save_field(field, Some(index), cx);
        }
        let Some(room) = &self.room else { return };
        let target = (self.generation, room.id);
        let tag = room.tags[index].clone();
        let prompt = SharedString::from(tr_format!(
            "删除标签「{tag}」？重新添加需再次审核。",
            "Remove tag “{tag}”? Adding it back requires another review."
        ));
        let shell = cx.entity();
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let shell = shell.clone();
            let tag = tag.clone();
            dialog
                .confirm()
                .centered()
                .width(px(520.))
                .title(crate::tr("删除标签", "Remove tag"))
                .description(prompt.clone())
                .cancel_text(crate::tr("取消", "Cancel"))
                .ok_text(crate::tr("删除标签", "Remove tag"))
                .on_ok(move |_, _, cx| {
                    shell.update(cx, |shell, cx| {
                        if shell.room.as_ref().is_some_and(|room| {
                            (shell.generation, room.id) == target
                                && room.tags.get(index) == Some(&tag)
                        }) {
                            shell.save_field(field, Some(index), cx);
                        } else {
                            shell.notice(
                                crate::tr(
                                    "直播间或标签已变更，请重新确认",
                                    "Room or tags changed. Confirm again.",
                                ),
                                cx,
                            );
                        }
                    });
                    true
                })
        });
    }

    fn reset_field(&self, field: Field, window: &mut Window, cx: &mut Context<Self>) {
        let draft = &self.studio.editor.fields[field as usize];
        draft.input.update(cx, |input, cx| {
            input.set_value(draft.confirmed.to_string(), window, cx);
            input.focus(window, cx);
        });
        cx.notify();
    }

    fn field_line(&self, field: Field, cx: &Context<Self>) -> Div {
        let draft = &self.studio.editor.fields[field as usize];
        let label = field.label();
        let disabled = if field.is_text() {
            self.room.is_none()
        } else {
            self.field_words(field).is_none()
        };
        let mut input = Input::new(&draft.input)
            .aria_label(label)
            .disabled(disabled)
            .h(px(36.));
        if field == Field::Title
            && self
                .room
                .as_ref()
                .is_some_and(|room| !room.recent_titles.is_empty())
        {
            let shell = cx.weak_entity();
            input = input.suffix(
                button("recent-titles", crate::tr("历史", "History"))
                    .compact()
                    .ghost()
                    .tooltip(crate::tr("最近使用的标题", "Recent titles"))
                    .dropdown_menu(move |menu, _, cx| {
                        let Some(shell) = shell.upgrade() else {
                            return menu;
                        };
                        let shell = shell.read(cx);
                        let Some(room) = &shell.room else { return menu };
                        room.recent_titles.iter().fold(menu, |menu, title| {
                            let title = SharedString::from(title.clone());
                            let input = shell.studio.editor.fields[Field::Title as usize]
                                .input
                                .clone();
                            menu.item(PopupMenuItem::new(title.clone()).on_click(
                                move |_, window, cx| {
                                    input.update(cx, |input, cx| {
                                        input.replace_all(&title, window, cx);
                                        input.focus(window, cx);
                                    });
                                },
                            ))
                        })
                    }),
            );
        }
        let line = row().gap(px(6.)).child(
            div()
                .min_w_0()
                .flex_1()
                .capture_key_down(cx.listener(move |shell, event: &KeyDownEvent, window, cx| {
                    let draft = &shell.studio.editor.fields[field as usize];
                    if event.keystroke.key == "escape"
                        && draft.dirty(cx)
                        && !draft.input.read(cx).is_composing()
                    {
                        cx.stop_propagation();
                        shell.reset_field(field, window, cx);
                    }
                }))
                .child(input),
        );
        if field.is_text() && !draft.dirty(cx) {
            return line;
        }
        line.when(field.is_text(), |line| {
            line.child(
                Button::new(("undo-field", field as usize))
                    .label(crate::tr("撤销", "Undo"))
                    .ghost()
                    .compact()
                    .on_click(cx.listener(move |shell, _, window, cx| {
                        shell.reset_field(field, window, cx)
                    })),
            )
        })
        .child(
            Button::new(("save-field", field as usize))
                .label(if field.is_text() {
                    crate::tr("保存", "Save")
                } else {
                    crate::tr("添加", "Add")
                })
                .primary()
                .compact()
                .h(px(30.))
                .disabled(disabled || self.show_busy())
                .on_click(cx.listener(move |shell, _, window, cx| {
                    shell.save_field(field, None, cx);
                    if !field.is_text() {
                        shell.studio.editor.fields[field as usize]
                            .input
                            .update(cx, |input, cx| input.focus(window, cx));
                    }
                })),
        )
    }

    fn word_field(&self, field: Field, cx: &Context<Self>) -> Div {
        let words = self.field_words(field);
        let hint = match field {
            Field::Tags if words.is_none() => crate::tr(
                "未获取完整标签，刷新房间后再编辑。",
                "Refresh the room to load all tags before editing.",
            ),
            Field::Tags => crate::tr(
                "最多 20 个，每个不超过 20 字。",
                "Up to 20 tags, 20 characters each.",
            ),
            Field::Global => crate::tr(
                "弹幕列表和浮层都不显示，也不播报。",
                "Hidden from chat and the overlay, and not read aloud.",
            ),
            Field::Voice => crate::tr(
                "只跳过语音播报，弹幕照常显示。",
                "Not read aloud; still shown in Chat.",
            ),
            _ => unreachable!(),
        };
        let words = words.unwrap_or_default();
        let mut body = column()
            .gap_2()
            .p(px(14.))
            .rounded(px(10.))
            .border_1()
            .border_color(cx.theme().border)
            .child(
                row()
                    .justify_between()
                    .child(heading(field.label()).text_size(px(14.)))
                    .child(muted(tr_format!("共 {} 个", "{} total", words.len()))),
            )
            .child(muted(hint))
            .child(self.field_line(field, cx));
        if words.is_empty() {
            body = body.child(muted(if field == Field::Tags {
                crate::tr("暂无标签", "No tags yet")
            } else {
                crate::tr("暂无屏蔽词", "No words yet")
            }));
        } else if field == Field::Tags || words.len() <= 12 {
            let shell = cx.entity();
            body = body.child(
                row()
                    .id(("word-list", field as usize))
                    .flex_wrap()
                    .gap(px(6.))
                    .max_h(px(220.))
                    .overflow_y_scroll()
                    .children(words.iter().enumerate().map(|(index, word)| {
                        Self::word_chip(&shell, field, index, word, self.show_busy(), cx)
                    })),
            );
        } else {
            // 大列表只构造视口内的行，避免每帧创建数百个移除按钮及监听器。
            let shell = cx.entity();
            let rows = words.len().div_ceil(2);
            let scroll = if field == Field::Global {
                &self.studio.editor.global_scroll
            } else {
                &self.studio.editor.voice_scroll
            };
            let list =
                uniform_list(("word-rows", field as usize), rows, move |range, _, cx| {
                    let state = shell.read(cx);
                    let words = state.field_words(field).unwrap_or_default();
                    range
                        .map(|row_index| {
                            let start = row_index * 2;
                            row().h(px(34.)).w_full().gap_2().children(
                                words.iter().enumerate().skip(start).take(2).map(
                                    |(index, word)| {
                                        div().flex_1().min_w_0().child(Self::word_chip(
                                            &shell,
                                            field,
                                            index,
                                            word,
                                            state.show_busy(),
                                            cx,
                                        ))
                                    },
                                ),
                            )
                        })
                        .collect()
                })
                .track_scroll(scroll)
                .size_full();
            body = body.child(
                div()
                    .id(("word-scroll", field as usize))
                    .w_full()
                    .h(px(204.))
                    .child(list)
                    .vertical_scrollbar(scroll),
            );
        }
        body
    }

    fn word_chip(
        shell: &Entity<Self>,
        field: Field,
        index: usize,
        word: &str,
        busy: bool,
        cx: &App,
    ) -> Div {
        let shell = shell.clone();
        let label = SharedString::new(word);
        row()
            .gap(px(2.))
            .max_w_full()
            .pl(px(10.))
            .pr(px(2.))
            .py(px(2.))
            .bg(accent_soft(cx))
            .border_1()
            .border_color(cx.theme().primary.opacity(0.22))
            .rounded_full()
            .child(
                div()
                    .min_w_0()
                    .text_size(px(13.))
                    .truncate()
                    .child(label.clone()),
            )
            .child(
                Button::new((field.label(), index))
                    .label("×")
                    .accessibility_label(tr_format!("移除 {word}", "Remove {word}"))
                    .tooltip(label.clone())
                    .ghost()
                    .compact()
                    .size(px(22.))
                    .p_0()
                    .rounded_full()
                    .disabled(busy)
                    .on_click(move |_, window, cx| {
                        shell.update(cx, |shell, cx| {
                            if shell
                                .field_words(field)
                                .and_then(|words| words.get(index))
                                .is_some_and(|word| word == label.as_str())
                            {
                                shell.remove_word(field, index, window, cx);
                            }
                        });
                    }),
            )
    }

    pub(super) fn room_fields(&self, cx: &Context<Self>) -> Div {
        column()
            .gap(px(14.))
            .child(field(
                crate::tr("标题", "Title"),
                self.field_line(Field::Title, cx),
            ))
            .child(field(
                crate::tr("公告", "Notice"),
                self.field_line(Field::Announcement, cx),
            ))
            .when(self.room.is_some(), |el| {
                el.child(self.word_field(Field::Tags, cx))
            })
    }

    pub(super) fn blocklist_card(&self, cx: &Context<Self>) -> Div {
        let body = column().gap(px(14.))
            .child(muted(crate::tr("昵称、弹幕内容、礼物名或其他事件文字包含屏蔽词时不显示或不播报，不区分大小写和全角／半角。弹幕历史仍完整保存，移除屏蔽词后重新显示。", "Messages whose name, text, gift or other event details contain a block word are hidden or not read aloud. Matching ignores letter case and full-width forms. Chat history keeps every message; removing a word shows its messages again.")).line_height(px(20.)))
            .child(self.word_field(Field::Global, cx))
            .child(self.word_field(Field::Voice, cx));
        panel(crate::tr("屏蔽词", "Block words"), None, body, cx)
    }
}
