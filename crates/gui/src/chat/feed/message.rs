use super::*;
use gpui_kit::{
    base::{
        SelectableText, TextSelection, TextSelectionHandle, TextSelectionRegistration,
        TextSelectionRun,
    },
    component::tooltip::Tooltip,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tone {
    Chat,
    Positive,
    Highlight,
    Warning,
    System,
}

fn event(kind: &str) -> (&'static str, Tone) {
    use Tone::*;
    match kind {
        "chat" => (crate::tr("弹幕", "Chat"), Tone::Chat),
        "gift" => (crate::tr("礼物", "Gift"), Positive),
        "sc" => (crate::tr("醒目留言", "Super Chat"), Highlight),
        "guard" => (crate::tr("大航海", "Fleet"), Highlight),
        "enter" => (crate::tr("进场", "Joined"), System),
        "follow" => (crate::tr("关注", "Follow"), Positive),
        "mutual_follow" => (crate::tr("互相关注", "Mutual follow"), Positive),
        "special_follow" => (crate::tr("特别关注", "Special follow"), Positive),
        "share" => (crate::tr("分享", "Share"), Positive),
        "like" => (crate::tr("点赞", "Like"), System),
        "likes" => (crate::tr("点赞统计", "Likes"), System),
        "watched" => (crate::tr("观看统计", "Views"), System),
        "rank_count" => (crate::tr("榜单人数", "Ranking"), System),
        "notice" => (crate::tr("公告", "Notice"), System),
        "recommendation" => (crate::tr("推荐", "Recommendation"), System),
        "stop_rooms" => (crate::tr("停播", "End broadcast"), System),
        "live" => (crate::tr("开播", "Go live"), Positive),
        "preparing" => (crate::tr("下播", "Offline"), System),
        "room_change" => (crate::tr("房间更新", "Room update"), System),
        "room_block" => (crate::tr("禁言", "Mute"), Warning),
        "cut_off" => (crate::tr("直播切断", "Interrupted"), Warning),
        "delete" => (crate::tr("消息撤回", "Removed"), System),
        "detail" => (crate::tr("互动事件", "Event"), System),
        "gap" => (crate::tr("连接记录", "Connection"), System),
        _ => (crate::tr("事件", "Event"), System),
    }
}

pub(super) fn has_speaker(message: &ChatMessage) -> bool {
    message.uid > 0
        && !message.mystery
        && matches!(
            message.kind.as_str(),
            "chat"
                | "gift"
                | "sc"
                | "guard"
                | "enter"
                | "follow"
                | "mutual_follow"
                | "special_follow"
                | "share"
                | "like"
                | "room_block"
                | "detail"
        )
}

// 可点击昵称需要 InteractiveText 的精确字形位置和提示。将同一份排版交给
// Label 所用的窗口选区，不另排一层文字，也不拦截列表的右键和滚动事件。
fn chat_selection(text: SharedString, layout: TextLayout, name_end: usize) -> impl IntoElement {
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds, hitbox, window, cx| {
            let mouse = window.mouse_position();
            if bounds.contains(&mouse)
                && layout.index_for_position(mouse).is_ok_and(|i| i < name_end)
            {
                window.set_cursor_style(CursorStyle::PointingHand, &hitbox);
            }
            let state = window.use_state(cx, |window, cx| {
                let handle = TextSelectionHandle::new(String::new(), cx);
                let refresh = handle.refresh_window_on_change(window, cx);
                (handle, refresh)
            });
            let handle = state.read(cx).0.clone();
            let registration = TextSelectionRegistration::new(hitbox, bounds)
                .with_text_bounds(vec![bounds])
                .with_rendered_element(&handle, window, cx)
                .in_paint_order();
            handle.register(registration, window, cx);
            let run = TextSelectionRun::new(text, layout.clone(), bounds);
            let selection = handle.update_runs(&[run], cx);
            let Some(range) = &selection.ranges()[0] else {
                return;
            };
            let (Some(start), Some(end)) = (
                layout.position_for_index(range.start),
                layout.position_for_index(range.end),
            ) else {
                return;
            };
            let height = layout.line_height();
            let color = cx.theme().selection;
            let mut highlight = |from, to| {
                window.paint_quad(fill(Bounds::from_corners(from, to), color));
            };
            let bottom = end + point(px(0.), height);
            if start.y == end.y {
                highlight(start, bottom);
            } else {
                highlight(start, point(bounds.right(), start.y + height));
                if start.y + height < end.y {
                    highlight(
                        point(bounds.left(), start.y + height),
                        point(bounds.right(), end.y),
                    );
                }
                highlight(point(bounds.left(), end.y), bottom);
            }
        },
    )
    .absolute()
    .inset_0()
}

// 让昵称、勋章和正文共享一个排版段落，长消息换行后仍与首行左边对齐。
fn body(
    message: &Rc<ChatMessage>,
    label: &'static str,
    tone: Tone,
    gold: Hsla,
    shell: &Entity<Shell>,
    interactive: bool,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let muted = theme.muted_foreground;
    let clickable = tone == Tone::Chat && has_speaker(message);
    let mut text =
        String::with_capacity(message.name.len() + message.medal.len() + message.text.len() + 32);
    let deleted = message.deleted;
    let style_body = !message.text.is_empty() && (deleted || tone == Tone::Highlight);
    // 每行有一个昵称或事件标签，普通弹幕无需预留多个高亮区间。
    let mut highlights = Vec::with_capacity(
        1 + usize::from(message.mystery)
            + usize::from(!message.medal.is_empty())
            + usize::from(deleted)
            + usize::from(style_body),
    );
    let mut name_end = 0;
    if tone == Tone::Chat {
        if !message.name.is_empty() {
            text.push_str(&message.name);
        } else if clickable {
            text.push_str(&format!("UID {}", message.uid));
        } else {
            text.push_str(crate::tr("系统", "System"));
        }
        name_end = text.len();
        highlights.push((
            0..name_end,
            HighlightStyle {
                color: Some(if clickable {
                    theme.primary
                } else {
                    theme.foreground
                }),
                font_weight: Some(FontWeight::SEMIBOLD),
                ..Default::default()
            },
        ));
        text.push('：');
    }
    let mut chip = |label: &str, fg: Hsla, bg: Hsla| {
        let start = text.len();
        text.push(' ');
        text.push_str(label);
        text.push(' ');
        highlights.push((
            start..text.len(),
            HighlightStyle {
                color: Some(fg),
                background_color: Some(bg),
                font_weight: Some(FontWeight::SEMIBOLD),
                ..Default::default()
            },
        ));
        text.push(' ');
    };
    match tone {
        Tone::Chat => {}
        Tone::Positive => chip(label, theme.success, theme.success.opacity(0.12)),
        Tone::Highlight => chip(label, theme.background, gold),
        Tone::Warning => chip(label, theme.danger_foreground, theme.danger),
        Tone::System => chip(label, muted, theme.muted),
    }
    if message.mystery {
        chip(crate::tr("神秘用户", "Mystery user"), muted, theme.muted);
    }
    if !message.medal.is_empty() {
        chip(&message.medal, theme.primary, accent_soft(cx));
    }
    if deleted {
        chip(crate::tr("已撤回", "Removed"), muted, theme.muted);
    }
    let start = text.len();
    text.push_str(&message.text);
    if style_body {
        highlights.push((
            start..text.len(),
            HighlightStyle {
                color: deleted.then_some(muted),
                strikethrough: deleted.then_some(StrikethroughStyle {
                    thickness: px(1.),
                    color: Some(muted),
                }),
                font_weight: (tone == Tone::Highlight).then_some(FontWeight::SEMIBOLD),
                ..Default::default()
            },
        ));
    }
    if !clickable || !interactive {
        return SelectableText::new(("chat-text", message.sequence), text)
            .in_paint_order()
            .highlights(highlights)
            .into_any_element();
    }
    let content = SharedString::from(text);
    let text = StyledText::new(content.clone()).with_highlights(highlights);
    let shell = shell.clone();
    let uid = message.uid;
    let message = message.clone();
    // 普通点击可在同一帧内完成按下和释放；用同一份排版判断两端是否都在昵称内。
    let layout = text.layout().clone();
    let over_name = move |point| layout.index_for_position(point).is_ok_and(|i| i < name_end);
    div()
        .id(("chat-speaker", message.sequence))
        .relative()
        .child(chat_selection(content, text.layout().clone(), name_end))
        .child(
            InteractiveText::new(("chat-text", message.sequence), text).tooltip(
                move |index, window, cx| {
                    (index < name_end).then(|| {
                        Tooltip::new(tr_format!("查看用户 · UID {uid}", "View user · UID {uid}"))
                            .build(window, cx)
                    })
                },
            ),
        )
        .on_click(move |event, window, cx| {
            if let ClickEvent::Mouse(click) = event
                && (click.down.click_count != 1
                    || click.down.modifiers.shift
                    || !over_name(click.down.position)
                    || TextSelection::has_selection(window, cx))
            {
                return;
            }
            if over_name(event.position()) {
                shell.update(cx, |shell, cx| {
                    shell.view_sender(&message, None, window, cx)
                });
            }
        })
        .into_any_element()
}

impl Feed {
    pub(super) fn message_row(
        &self,
        index: usize,
        shell: &Entity<Shell>,
        interactive: bool,
        gold: Hsla,
        window: &Window,
        cx: &App,
    ) -> AnyElement {
        let message = &self.visible()[index];
        let theme = cx.theme();
        let (label, tone) = event(&message.kind);
        let open = self
            .menu
            .as_ref()
            .is_some_and(|menu| menu.message.sequence == message.sequence);
        let row = row()
            .id(("chat-row", message.sequence))
            .group("chat-row")
            .w_full()
            .items_start()
            .gap_2()
            .pl(px(16.))
            .pr(px(10.))
            .py(px(5.))
            .border_l(px(3.))
            .border_color(theme.border.opacity(0.))
            .hover(|el| {
                el.bg(if tone == Tone::Highlight {
                    gold.opacity(0.17)
                } else {
                    surface2(cx)
                })
            })
            .when(open, |el| el.bg(surface2(cx)))
            .when(tone == Tone::Highlight, |el| {
                el.pl(px(13.))
                    .rounded(px(7.))
                    .border_color(gold)
                    .bg(gold.opacity(0.12))
            })
            .when(tone == Tone::Warning, |el| {
                el.border_color(theme.danger).bg(theme.danger.opacity(0.1))
            })
            .when(window.viewport_size().width > px(560.), |el| {
                el.child(
                    div()
                        .flex_none()
                        .pt(px(2.))
                        .w(px(62.))
                        .text_size(px(11.5))
                        .text_color(theme.muted_foreground)
                        .opacity(0.8)
                        .child(message.time.clone()),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(14.))
                    .line_height(px(22.4))
                    .when(tone == Tone::System, |el| {
                        el.text_color(theme.muted_foreground).text_size(px(13.))
                    })
                    .child(body(message, label, tone, gold, shell, interactive, cx)),
            )
            .child(self.menu_trigger(message, open, shell))
            .on_mouse_down(MouseButton::Right, {
                let shell = shell.clone();
                let message = message.clone();
                move |event, window, cx| {
                    // 阻止外层列表在右键事件冒泡时重新取得焦点。
                    window.prevent_default();
                    shell.update(cx, |shell, cx| {
                        shell.show_chat_menu(&message, Some(event.position), window, cx)
                    });
                }
            })
            .on_key_down({
                let shell = shell.clone();
                let message = message.clone();
                move |event, window, cx| {
                    let key = &event.keystroke;
                    if matches!(key.key.as_str(), "menu" | "contextmenu" | "enter" | "space")
                        || (key.key == "f10" && key.modifiers.shift)
                    {
                        cx.stop_propagation();
                        window.prevent_default();
                        shell.update(cx, |shell, cx| {
                            shell.show_chat_menu(&message, None, window, cx)
                        });
                    }
                }
            });
        if tone == Tone::Highlight {
            div().w_full().px_2().py_1().child(row).into_any_element()
        } else {
            row.into_any_element()
        }
    }
}
