mod displays;
mod form;
mod overlay;
mod voice;

use crate::{Action, Page, Shell, tr, ui::*};
use arcana_bridge::{self as api, reply, request::Command};
use form::Form;
use gpui_kit::{
    assets::IconName as I,
    component::{
        ActiveTheme, Disableable,
        button::{Button, ButtonVariants},
        checkbox::Checkbox,
        switch::Switch,
    },
    prelude::*,
    *,
};
use std::collections::VecDeque;

const GENERAL: usize = 0;
const POSITION: usize = 1;
const TYPOGRAPHY: usize = 2;
const COLORS: usize = 3;
const MOTION: usize = 4;
const OVERLAY_EVENTS: usize = 5;
const VOICE: usize = 0;
const VOICE_EVENTS: usize = 1;

type Edit = Box<dyn FnOnce(&mut api::Outputs)>;

#[derive(Default)]
pub(super) struct Outputs {
    overlay_tab: usize,
    voice_tab: usize,
    data: api::Outputs,
    form: Form,
    preview: bool,
    close_preview: bool,
    unlock_id: Option<u64>,
    dropped: Option<api::OverlayMoved>,
    refresh_controls: bool,
    queued: VecDeque<Edit>,
}

// 解锁只对确认时的几何配置有效。恢复前后也按同一规则丢弃旧拖动。
pub(crate) fn same_unlock_geometry(old: &api::Outputs, new: &api::Outputs) -> bool {
    let (Some(old), Some(new)) = (&old.overlay, &new.overlay) else {
        return false;
    };
    new.enabled
        && new.elegant
        && old.anchor == new.anchor
        && old.x == new.x
        && old.y == new.y
        && old.width == new.width
        && old.height == new.height
        && old.displays == new.displays
        && old.explicit_displays == new.explicit_displays
}

impl Outputs {
    pub(super) fn ready_for_lite(&self) -> bool {
        self.queued.is_empty() && self.dropped.is_none() && !self.close_preview
    }

    pub(super) fn snapshot_unlock(&self, state: &mut api::WindowState) {
        if let Some(id) = self.unlock_id {
            state.unlock_id = id;
            state.outputs = Some(self.draft());
        }
    }

    pub(super) fn restore_unlock(&mut self, id: u64, offset: Option<api::OverlayMoved>) {
        self.unlock_id = Some(id);
        self.dropped = offset;
    }

    pub(super) fn clear_unlock(&mut self) {
        self.unlock_id = None;
        self.dropped = None;
    }

    // saved 表示数据来自保存回执，已提交的文本输入据此确认。
    pub(super) fn replace(
        &mut self,
        data: api::Outputs,
        saved: bool,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) {
        if self.data.voice.as_ref().map(|s| &s.provider) != data.voice.as_ref().map(|s| &s.provider)
        {
            // 供应商回执可能晚于切页，旧供应商的字段下标和密钥不能复用。
            self.form.forget_provider();
        }
        if saved {
            self.form.accept_text(&self.data, &data, window, cx);
        }
        if self.data.overlay.is_some()
            && let Some(new) = &data.overlay
            && !same_unlock_geometry(&self.data, &data)
        {
            self.clear_unlock();
            self.form.refresh_offsets(new);
        }
        self.data = data;
    }

    // 只提交已确认的字段；未按保存的字体、供应商参数和密钥一律不随其他操作发出。
    fn draft(&self) -> api::Outputs {
        let voice = self.data.voice.as_ref().unwrap();
        api::Outputs {
            overlay: self.data.overlay.clone(),
            voice: Some(api::Voice {
                enabled: voice.enabled,
                provider: voice.provider.clone(),
                volume: voice.volume,
                ..Default::default()
            }),
            overlay_disabled: self.data.overlay_disabled.clone(),
            voice_disabled: self.data.voice_disabled.clone(),
            ..Default::default()
        }
    }

    fn events(&self, voice: bool, window: &Window, cx: &Context<Shell>) -> Div {
        let disabled = disabled_events(&self.data, voice);
        let total = self.data.event_ids.len();
        let count = total - disabled.len();
        let events = fields(window, true).children(self.data.event_ids.iter().enumerate().map(
            |(index, id)| {
                let checked = !disabled.contains(id);
                toggle(
                    ("output-event", index),
                    self.data.event_labels[index].clone(),
                    checked,
                    false,
                    false,
                    cx,
                    move |shell, value, cx| {
                        let id = shell.outputs.data.event_ids[index].clone();
                        shell.change_outputs(cx, move |data| {
                            let disabled = if voice {
                                &mut data.voice_disabled
                            } else {
                                &mut data.overlay_disabled
                            };
                            if value {
                                disabled.retain(|event| event != &id);
                            } else if !disabled.contains(&id) {
                                disabled.push(id);
                            }
                        });
                    },
                )
            },
        ));
        column()
            .gap_3()
            .child(
                row()
                    .justify_between()
                    .child(muted(tr_format!(
                        "已选 {count} / {total}",
                        "{count} of {total} selected"
                    )))
                    .child(
                        Checkbox::new("outputs-all-events")
                            .label(tr("全选", "Select all"))
                            .checked(count == total)
                            .indeterminate(count > 0 && count < total)
                            .on_change(cx.listener(move |shell, checked: &bool, _, cx| {
                                let ids = if *checked {
                                    Vec::new()
                                } else {
                                    shell.outputs.data.event_ids.clone()
                                };
                                shell.change_outputs(cx, move |data| {
                                    if voice {
                                        data.voice_disabled = ids
                                    } else {
                                        data.overlay_disabled = ids
                                    }
                                });
                            })),
                    ),
            )
            .child(events)
            .when(count == 0, |body| {
                body.child(muted(tr(
                    "未选择事件，此通道不会输出直播间消息。",
                    "No events selected. This channel will not output any room messages.",
                )))
            })
    }
}

fn disabled_events(data: &api::Outputs, voice: bool) -> &[String] {
    if voice {
        &data.voice_disabled
    } else {
        &data.overlay_disabled
    }
}

impl Shell {
    fn change_outputs(
        &mut self,
        cx: &mut Context<Self>,
        edit: impl FnOnce(&mut api::Outputs) + 'static,
    ) {
        // 失焦保存和紧随其后的点击可能发生在同一帧。基于上一条回执逐个应用，
        // 避免过期的整页快照覆盖刚保存的字段，也不让一个无效字段阻塞其他字段。
        if self.pending.is_some() {
            if self.outputs.queued.len() >= 16 {
                self.outputs.refresh_controls = true;
                self.notice(
                    tr(
                        "更改过多，请等待保存完成后重试。",
                        "Too many changes. Wait for saving to finish and try again.",
                    ),
                    cx,
                );
                return;
            }
            self.outputs.queued.push_back(Box::new(edit));
            return;
        }
        let mut data = self.outputs.draft();
        edit(&mut data);
        if !self.submit(Command::SaveOutputs(data), cx) {
            self.outputs.form.revert_controls();
            crate::Desktop::cancel_release(self, cx);
        }
    }

    fn change_overlay(
        &mut self,
        cx: &mut Context<Self>,
        edit: impl FnOnce(&mut api::Overlay) + 'static,
    ) {
        self.change_outputs(cx, move |data| edit(data.overlay.as_mut().unwrap()));
    }

    pub(super) fn leave_outputs(&mut self, cx: &mut Context<Self>) {
        self.outputs.close_preview =
            self.outputs.preview || matches!(self.pending, Some((_, Action::PreviewOverlay)));
        self.outputs.form.leave();
        self.outputs.refresh_controls |= matches!(self.pending, Some((_, Action::SaveOutputs)));
        self.flush_outputs(cx);
    }

    pub(super) fn flush_outputs(&mut self, cx: &mut Context<Self>) {
        if self.pending.is_some() {
            return;
        }
        if self.outputs.close_preview {
            self.outputs.close_preview = false;
            if self.outputs.preview {
                self.submit(Command::PreviewOverlay(false), cx);
                return;
            }
        }
        if let Some(edit) = self.outputs.queued.pop_front() {
            self.change_outputs(cx, edit);
        } else if let Some(offset) = self.outputs.dropped.take() {
            self.outputs.unlock_id = None;
            self.change_overlay(cx, move |overlay| {
                overlay.x = offset.x;
                overlay.y = offset.y;
            });
        }
    }

    pub(super) fn overlay_moved(&mut self, moved: api::OverlayMoved, cx: &mut Context<Self>) {
        if self.outputs.unlock_id == Some(moved.unlock_id) {
            self.outputs.dropped = Some(moved);
            self.flush_outputs(cx);
            cx.notify();
        }
    }

    pub(super) fn overlay_preview(&mut self, preview: bool, cx: &mut Context<Self>) {
        self.outputs.preview = preview;
        self.flush_outputs(cx);
        cx.notify();
    }

    pub(super) fn sync_outputs(
        &mut self,
        data: api::Outputs,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // 关闭浮层会同时结束示例预览。
        self.outputs.preview &= data.overlay.as_ref().is_some_and(|overlay| overlay.enabled);
        self.outputs.replace(data, false, window, cx);
        cx.notify();
    }

    pub(super) fn apply_outputs(
        &mut self,
        action: Action,
        reply: &mut api::Reply,
        state: &mut api::State,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if action == Action::UnlockOverlay && reply.error.is_empty() {
            self.outputs.unlock_id = Some(reply.id);
            self.outputs.dropped = None;
            self.feedback(
                tr(
                    "请在 10 秒内拖动浮层，松手即固定。",
                    "Drag the overlay within 10 seconds. Release to lock.",
                )
                .into(),
                false,
                cx,
            );
        }
        if let Some(preview) = state.overlay_preview {
            self.outputs.preview = preview;
        }
        if let Some(reply::Result::Displays(displays)) = &mut reply.result
            && self.page == Page::Overlay
        {
            self.pick_displays(std::mem::take(&mut displays.entries), window, cx);
        }
        let outputs = &mut self.outputs;
        if let Some(data) = state.outputs.take() {
            if matches!(
                action,
                Action::Initialize | Action::RestoreWindow | Action::ResetSettings
            ) {
                outputs.form = Form::default();
                outputs.queued.clear();
            }
            outputs.replace(data, action == Action::SaveOutputs, window, cx);
        }
        if action == Action::SaveOutputs {
            let refresh = outputs.refresh_controls && outputs.queued.is_empty();
            if refresh || !reply.error.is_empty() {
                outputs.form.revert_controls();
            }
            if refresh {
                outputs.refresh_controls = false;
            }
        }
        // 离开时即使有命令在途，或尚未收到开启预览的回执，也要恢复真实内容。
        self.flush_outputs(cx);
    }

    pub(super) fn outputs(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let busy = self.show_busy();
        let state = &mut self.outputs;
        let (Some(overlay), Some(voice)) = (&state.data.overlay, &state.data.voice) else {
            return muted(tr(
                "尚未读取输出设置",
                "Output settings have not loaded yet.",
            ))
            .into_any_element();
        };
        let speech = self.page == Page::Voice;
        let (title, tab, labels): (_, _, &[&'static str]) = if speech {
            (
                tr("语音播报", "Speech"),
                state.voice_tab,
                &[tr("声音", "Voice"), tr("语音事件", "Voice events")],
            )
        } else {
            (
                tr("浮层", "Overlay"),
                state.overlay_tab,
                &[
                    tr("常规", "General"),
                    tr("位置与尺寸", "Position & size"),
                    tr("文字", "Typography"),
                    tr("配色与面板", "Colors & panel"),
                    tr("动效与隐藏", "Motion & hiding"),
                    tr("弹幕姬事件", "Overlay events"),
                ],
            )
        };
        let compact = window.viewport_size().width <= px(900.);
        let nav = subnav(
            if speech { "speech-nav" } else { "overlay-nav" },
            labels,
            tab,
            &self.section_focus,
            compact,
            cx,
            move |shell, index, _| {
                let state = &mut shell.outputs;
                let current = if speech {
                    &mut state.voice_tab
                } else {
                    &mut state.overlay_tab
                };
                if *current != index {
                    state.form.leave();
                    state.refresh_controls |=
                        matches!(shell.pending, Some((_, Action::SaveOutputs)));
                    *current = index;
                }
            },
        );
        let controls = if speech {
            toggle(
                "tts-enabled",
                tr("语音播报", "Speech"),
                voice.enabled,
                state.data.voice_locked,
                true,
                cx,
                |shell, value, cx| {
                    shell.change_outputs(cx, move |data| {
                        data.voice.as_mut().unwrap().enabled = value
                    });
                },
            )
        } else {
            div()
                .grid()
                .grid_cols(2)
                .gap(px(10.))
                .w_full()
                .child(toggle(
                    "overlay-enabled",
                    tr("桌面浮层", "Desktop overlay"),
                    overlay.enabled,
                    state.data.overlay_locked,
                    true,
                    cx,
                    |shell, value, cx| {
                        shell.change_overlay(cx, move |s| s.enabled = value);
                    },
                ))
                .child(toggle(
                    "overlay-preview",
                    tr("示例预览", "Sample preview"),
                    state.preview,
                    !overlay.enabled || busy,
                    true,
                    cx,
                    |shell, preview, cx| {
                        shell.submit(Command::PreviewOverlay(preview), cx);
                    },
                ))
        };
        let body = match (speech, tab) {
            (false, OVERLAY_EVENTS) | (true, VOICE_EVENTS) => state.events(speech, window, cx),
            (true, VOICE) => {
                let playable =
                    self.voice_job.is_none() && (voice.enabled || !state.data.voice_locked);
                state
                    .form
                    .voice(voice, self.voice_job.as_ref(), playable, window, cx)
            }
            (false, _) => state.form.overlay(tab, overlay, window, cx),
            _ => unreachable!(),
        };
        let panel = card(cx)
            .when(!compact, |el| el.flex_1())
            .p(px(20.))
            .child(heading(labels[tab]).text_size(px(16.)).line_height(px(24.)))
            .child(body);
        column()
            .w_full()
            .flex_none()
            .child(page_header(title, ""))
            .child(controls)
            .child(
                row()
                    .items_start()
                    .gap(px(18.))
                    .when(compact, |el| el.flex_col())
                    .child(nav)
                    .child(panel),
            )
            .into_any_element()
    }
}

fn section(title: &'static str, body: impl IntoElement) -> Div {
    column()
        .gap(px(12.))
        .child(heading(title).text_size(px(14.)))
        .child(body)
}

fn fields(window: &Window, events: bool) -> Div {
    // 与页面外框共用紧凑断点，按照字段最小宽度计算列数。
    let width = f32::from(window.viewport_size().width);
    let available = if width <= 900. {
        width - 28. - 42.
    } else {
        (width - 224.).min(1240.) - 48. - 270.
    };
    let (min, gap) = if events { (190., 8.) } else { (240., 18.) };
    div()
        .grid()
        .w_full()
        .grid_cols(((available + gap) / (min + gap)).max(1.) as u16)
        .gap_x(px(gap))
        .gap_y(px(if events { 8. } else { 14. }))
}

fn toggle(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    checked: bool,
    disabled: bool,
    tile: bool,
    cx: &Context<Shell>,
    change: impl Fn(&mut Shell, bool, &mut Context<Shell>) + Copy + 'static,
) -> Div {
    let label = label.into();
    let id = id.into();
    let track = Switch::new((id.clone(), "switch"))
        .accessibility_label(label.clone())
        .checked(checked)
        .disabled(disabled)
        .on_change(cx.listener(move |shell, v: &bool, _, cx| {
            cx.stop_propagation();
            change(shell, *v, cx);
        }));
    column().gap_0().justify_end().min_w_0().child(
        row()
            .id(id)
            .w_full()
            .gap_3()
            .justify_between()
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().background)
            .min_h(px(36.))
            .pl_3()
            .pr(px(10.))
            .py(px(6.))
            .rounded(px(7.))
            .when(tile, |row| {
                row.min_h(px(56.))
                    .pl_4()
                    .pr(px(14.))
                    .rounded(px(10.))
                    .shadow_sm()
            })
            .when_else(
                disabled,
                |row| row.opacity(0.6).cursor_not_allowed(),
                |row| {
                    row.cursor_pointer()
                        .hover(|row| row.border_color(cx.theme().input))
                        .on_click(cx.listener(move |shell, _, _, cx| change(shell, !checked, cx)))
                },
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(if tile { 14.5 } else { 13.5 }))
                    .child(label),
            )
            .child(track),
    )
}
