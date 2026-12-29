use crate::{Shell, tr, ui::*};
use gpui_kit::{
    component::{ActiveTheme, Sizable, clipboard::Clipboard},
    prelude::*,
    *,
};
use std::collections::VecDeque;

const LIMIT: usize = 200;
const LINE_HEIGHT: f32 = 22.;
type Records = VecDeque<Record>;

#[derive(Clone)]
struct Record {
    id: u64,
    time: SharedString,
    message: SharedString,
    warning: bool,
}

impl Record {
    fn view(&self, cx: &App) -> Div {
        let theme = cx.theme();
        row()
            .w_full()
            .items_start()
            .gap(px(14.))
            .child(
                selectable(self.time.clone())
                    .id(("activity-time", self.id))
                    .flex_none()
                    .line_height(px(LINE_HEIGHT))
                    .text_color(theme.muted_foreground),
            )
            .child(
                selectable(self.message.clone())
                    .id(("activity-message", self.id))
                    .min_w_0()
                    .flex_1()
                    .line_height(px(LINE_HEIGHT))
                    .whitespace_normal()
                    .when(self.warning, |el| el.text_color(theme.warning)),
            )
    }
}

#[derive(Default)]
pub(super) struct Activity {
    records: Records,
    paused: Option<Records>,
    list: Option<ListState>,
}

impl Activity {
    pub(super) fn restore(&mut self, records: Vec<arcana_bridge::ActivityRecord>) {
        let skip = records.len().saturating_sub(LIMIT);
        self.records = records
            .into_iter()
            .skip(skip)
            .enumerate()
            .map(|(index, record)| Record {
                id: index as u64 + 1,
                time: record.time.into(),
                message: record.message.into(),
                warning: record.warning,
            })
            .collect();
    }

    pub(super) fn snapshot(&self) -> Vec<arcana_bridge::ActivityRecord> {
        self.records
            .iter()
            .map(|record| arcana_bridge::ActivityRecord {
                time: record.time.to_string(),
                message: record.message.to_string(),
                warning: record.warning,
            })
            .collect()
    }

    pub(super) fn following(&self) -> bool {
        self.paused.is_none() && self.list.as_ref().is_none_or(ListState::is_following_tail)
    }

    pub(super) fn push(&mut self, message: SharedString, warning: bool) {
        let full = self.records.len() == LIMIT;
        if full {
            self.records.pop_front();
        }
        self.records.push_back(Record {
            id: self.records.back().map_or(1, |record| record.id + 1),
            time: jiff::ZonedDateTime::now()
                .strftime("[%H:%M:%S]")
                .to_string()
                .into(),
            message: if message.contains("\r\n") {
                message.replace("\r\n", "\n").into()
            } else {
                message
            },
            warning,
        });
        // 首次浏览前无需维护列表布局。暂停时只更新后台队列，保留阅读位置。
        if self.paused.is_none()
            && let Some(list) = &self.list
        {
            if full {
                list.splice(0..1, 0);
            }
            let end = list.item_count();
            list.splice(end..end, 1);
        }
    }

    fn visible(&self) -> &Records {
        self.paused.as_ref().unwrap_or(&self.records)
    }

    fn copy_text(&self) -> SharedString {
        let mut text = String::new();
        for record in self.visible() {
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(&record.message);
        }
        text.into()
    }

    fn toggle(&mut self) {
        if self.paused.take().is_some() {
            self.list = None;
        } else {
            self.paused = Some(self.records.clone());
        }
    }
}

impl Shell {
    pub(super) fn activity_view(&mut self, cx: &Context<Self>) -> Div {
        let paused = self.activity.paused.is_some();
        let count = self.activity.visible().len();
        let theme = cx.theme();
        let mut body = div()
            .id("activity-log")
            .role(Role::Log)
            .aria_label(tr("操作记录", "Activity"))
            .tab_index(0)
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .rounded(theme.radius)
            .bg(theme.background)
            .border_1()
            .border_color(theme.border)
            .p(px(14.))
            .font_family(theme.mono_font_family.clone())
            .text_size(theme.mono_font_size)
            .line_height(px(LINE_HEIGHT));
        if count == 0 {
            body = body
                .text_color(theme.muted_foreground)
                .child(tr("暂无操作记录。", "No operations recorded."));
        } else {
            let scroll = self.activity.list.get_or_insert_with(|| {
                // 单行高度只作估算，多行记录按日志区的实际宽度换行和测高。
                let scroll = ListState::new(count, ListAlignment::Top, px(96.))
                    .with_uniform_item_height(px(LINE_HEIGHT));
                scroll.set_follow_mode(FollowMode::Tail);
                scroll
            });
            let shell = cx.entity();
            body = body
                .on_key_down(cx.listener(|shell, event: &KeyDownEvent, window, cx| {
                    let Some(keys) = &shell.activity.list else {
                        return;
                    };
                    let height = keys.viewport_bounds().size.height;
                    match event.keystroke.key.as_str() {
                        "home" => keys.scroll_to(ListOffset::default()),
                        "end" => keys.set_follow_mode(FollowMode::Tail),
                        "pageup" => keys.scroll_by(-height),
                        "pagedown" => keys.scroll_by(height),
                        "up" => keys.scroll_by(-px(LINE_HEIGHT)),
                        "down" => keys.scroll_by(px(LINE_HEIGHT)),
                        _ => return,
                    }
                    cx.stop_propagation();
                    window.prevent_default();
                    cx.notify();
                }))
                .child(
                    list(scroll.clone(), move |index, _, cx| {
                        shell.read(cx).activity.visible()[index]
                            .view(cx)
                            .into_any_element()
                    })
                    .size_full(),
                );
        }
        column()
            .size_full()
            .min_h_0()
            .gap(px(16.))
            .child(
                page_header(
                    tr("操作记录", "Activity"),
                    tr(
                        "保留最近 200 条记录。分享前请检查隐私信息。",
                        "Last 200 operations. Check for private information before sharing.",
                    ),
                )
                .items_center()
                .flex_wrap()
                .child(
                    button(
                        "activity-pause",
                        if paused {
                            tr("恢复更新", "Resume updates")
                        } else {
                            tr("暂停更新", "Pause updates")
                        },
                    )
                    .on_click(cx.listener(|shell, _, _, cx| {
                        shell.activity.toggle();
                        cx.notify();
                    })),
                )
                .when(count > 0, |header| {
                    let shell = cx.entity();
                    header.child(
                        Clipboard::new("activity-copy")
                            .label(tr("复制记录", "Copy records"))
                            .with_size(gpui_kit::component::Size::Medium)
                            .value_fn(move |_, cx| shell.read(cx).activity.copy_text()),
                    )
                }),
            )
            .child(body)
    }
}
