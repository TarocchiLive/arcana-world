mod displays;
mod form;
mod overlay;
mod voice;

use crate::{Action, Page, Shell, tr, ui::*};
use arcana_engine::{self as api, Request};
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

const LAYOUT: usize = 1;
const PADDING: usize = 2;
const TYPOGRAPHY: usize = 3;
const COLORS: usize = 4;
const OVERLAY_EVENTS: usize = 5;
const VOICE: usize = 7;
const PROVIDER: usize = 8;
const VOICE_EVENTS: usize = 9;

type Edit = Box<dyn FnOnce(&mut api::Outputs)>;

#[derive(Default)]
pub(super) struct Outputs {
    tab: usize,
    data: api::Outputs,
    form: Form,
    preview: bool,
    close_preview: bool,
    refresh_controls: bool,
    queued: VecDeque<Edit>,
}

impl Outputs {
    pub(super) fn new() -> Self {
        Self {
            tab: LAYOUT,
            ..Self::default()
        }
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

    fn events(&self, window: &Window, cx: &Context<Shell>) -> Div {
        let voice = self.tab == VOICE_EVENTS;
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
        if !self.submit(
            Request {
                action: Action::SaveOutputs as i32,
                outputs: Some(data),
                ..Default::default()
            },
            cx,
        ) {
            self.outputs.form.revert_controls();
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

    fn flush_outputs(&mut self, cx: &mut Context<Self>) {
        if self.pending.is_some() {
            return;
        }
        if self.outputs.close_preview {
            self.outputs.close_preview = false;
            if self.outputs.preview {
                self.request(Action::PreviewOverlay, cx);
                return;
            }
        }
        if let Some(edit) = self.outputs.queued.pop_front() {
            self.change_outputs(cx, edit);
        }
    }

    pub(super) fn apply_outputs(
        &mut self,
        action: Action,
        reply: &mut api::Reply,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(preview) = reply.overlay_preview {
            self.outputs.preview = preview;
        }
        if action == Action::ChooseDisplays && self.page == Page::Outputs && reply.error.is_empty()
        {
            self.pick_displays(std::mem::take(&mut reply.displays), window, cx);
        }
        let state = &mut self.outputs;
        if let Some(data) = reply.outputs.take() {
            if matches!(action, Action::Initialize | Action::ResetSettings) {
                state.form = Form::default();
                state.queued.clear();
            } else if state.tab == PROVIDER
                && state.data.voice.as_ref().map(|s| &s.provider)
                    != data.voice.as_ref().map(|s| &s.provider)
            {
                // 供应商回执可能晚于切入设置页；旧表单的字段下标和密钥不能跨供应商复用。
                state.form = Form::default();
            }
            if action == Action::SaveOutputs {
                state.form.accept_text(&state.data, &data, window, cx);
            }
            state.data = data;
        }
        if action == Action::SaveOutputs {
            let refresh = state.refresh_controls && state.queued.is_empty();
            if refresh || !reply.error.is_empty() {
                state.form.revert_controls();
            }
            if refresh {
                state.refresh_controls = false;
            }
        }
        // 离开时即使正在试听、安装模型，或尚未收到开启预览的回执，也要恢复真实内容。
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
        let labels = [
            tr("#浮层", "#Overlay"),
            tr("位置与尺寸", "Position & size"),
            tr("内边距", "Padding"),
            tr("文字", "Typography"),
            tr("配色", "Colors"),
            tr("弹幕姬事件", "Overlay events"),
            tr("#语音", "#Voice"),
            tr("声音", "Voice"),
            voice::settings_title(&voice.provider),
            tr("语音事件", "Voice events"),
        ];
        let compact = window.viewport_size().width <= px(900.);
        let nav = subnav(
            "outputs-nav",
            &labels,
            state.tab,
            &self.section_focus,
            compact,
            cx,
            |shell, tab, _| {
                if shell.outputs.tab != tab {
                    shell.outputs.form = Form::default();
                    shell.outputs.refresh_controls |=
                        matches!(shell.pending, Some((_, Action::SaveOutputs)));
                    shell.outputs.tab = tab;
                }
            },
        );
        let controls = div()
            .grid()
            .grid_cols(3)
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
                    shell.submit(
                        Request {
                            action: Action::PreviewOverlay as i32,
                            preview,
                            ..Default::default()
                        },
                        cx,
                    );
                },
            ))
            .child(toggle(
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
            ));
        let body = match state.tab {
            OVERLAY_EVENTS | VOICE_EVENTS => state.events(window, cx),
            VOICE => state
                .form
                .voice(voice, state.data.voice_locked && !voice.enabled, window, cx),
            PROVIDER => state.form.provider(
                voice,
                self.pending.map(|(_, action)| action),
                &self.status,
                window,
                cx,
            ),
            _ => state.form.overlay(state.tab, overlay, window, cx),
        };
        let panel = card(cx)
            .when(!compact, |el| el.flex_1())
            .p(px(20.))
            .child(
                heading(labels[state.tab])
                    .text_size(px(16.))
                    .line_height(px(24.)),
            )
            .child(body)
            .when(state.tab >= VOICE, |panel| {
                panel.child(muted(tr(
                    "试听在运行 Arcana World 的电脑上播放。",
                    "Voice preview plays on the computer running Arcana World.",
                )))
            });
        column().w_full().flex_none()
            .child(page_header(tr("输出", "Outputs"), tr(
                "浮层和语音在运行 Arcana World 的电脑上输出；示例预览在关闭或离开本页后恢复实际内容。",
                "Overlay and voice play on the computer running Arcana World. Preview shows samples there until you turn it off or leave this page.",
            )).child(button("outputs-guide", tr("输出指南", "Output guide")).ghost()
                .on_click(cx.listener(|shell, _, window, cx| {
                    window.blur(cx);
                    shell.open_help("outputs", cx);
                }))))
            .child(controls)
            .child(row().items_start().gap(px(18.)).when(compact, |el| el.flex_col()).child(nav).child(panel))
            .into_any_element()
    }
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
