mod areas;
mod cover;

use crate::{Action, Shell, ui::*};
use arcana_bridge::{Reply, Request, RoomChanges, Stream};
use areas::{AreaPicker, Selected};
use cover::Crop;
use gpui_kit::{
    component::{
        ActiveTheme, Disableable, WindowExt,
        button::ButtonVariants,
        dialog::DialogId,
        input::{Input, InputState},
        scroll::ScrollableElement,
    },
    prelude::*,
    *,
};
use std::{sync::Arc, time::Duration};

pub(super) struct OpenPanel {
    id: DialogId,
    view: Entity<Panel>,
    expiry: Option<Task<()>>,
    poll: Option<Task<()>>,
}

enum Content {
    Login { scanned: bool, copy_pending: bool },
    Account(String),
    Verification(String),
    Cover(Box<Crop>),
    Delay(Entity<InputState>, SharedString),
    CurrentCover,
    Stream { stream: Stream, revealed: bool },
    Areas(Entity<AreaPicker>),
    Closed,
}

struct Panel {
    shell: WeakEntity<Shell>,
    operation_id: u64,
    content: Content,
    image: Option<Arc<RenderImage>>,
    decoding: Option<Task<()>>,
    busy: bool,
    dismiss: bool,
    error: SharedString,
    feedback: &'static str,
}

impl Content {
    fn cancel_action(&self) -> Option<Action> {
        match self {
            Self::Login { .. } | Self::Account(_) => Some(Action::CancelLogin),
            Self::Cover(_) => Some(Action::CancelCover),
            _ => None,
        }
    }
}

impl Panel {
    fn clear_image(&mut self, cx: &mut App) {
        self.decoding = None;
        if let Some(image) = self.image.take() {
            cx.drop_image(image, None);
        }
    }

    // 不把扫码链接或封面放进全局图片缓存，解码也不占用窗口线程。
    fn decode(&mut self, bytes: Vec<u8>, cx: &mut Context<Self>) {
        let renderer = cx.svg_renderer();
        let format = if matches!(self.content, Content::Cover(_) | Content::CurrentCover) {
            ImageFormat::Jpeg
        } else {
            ImageFormat::Png
        };
        let decode =
            cx.background_spawn(
                async move { Image::from_bytes(format, bytes).to_image_data(renderer) },
            );
        self.decoding = Some(cx.spawn(async move |panel, cx| {
            let result = decode.await;
            let _ = panel.update(cx, |panel, cx| {
                match result {
                    Ok(image) => {
                        if let Some(old) = panel.image.replace(image) {
                            cx.drop_image(old, None);
                        }
                    }
                    Err(_) => {
                        if let Some(old) = panel.image.take() {
                            cx.drop_image(old, None);
                        }
                        panel.error = crate::tr(
                            "无法显示图片，请关闭后重试",
                            "Cannot display image. Close and try again.",
                        )
                        .into();
                    }
                }
                panel.decoding = None;
                cx.notify();
            });
        }));
    }

    fn picture(&self, width: f32, height: f32) -> Div {
        let mut view = column()
            .w(px(width))
            .h(px(height))
            .items_center()
            .justify_center();
        if let Some(image) = &self.image {
            view = view.child(
                img(image.clone())
                    .size_full()
                    .object_fit(ObjectFit::Contain),
            );
        } else if self.error.is_empty() {
            view = view.child(muted(crate::tr("正在加载图片…", "Loading image…")));
        }
        view
    }

    fn stream_field(&self, label: &'static str, key: bool, cx: &Context<Self>) -> Div {
        let Content::Stream { stream, revealed } = &self.content else {
            unreachable!()
        };
        let value = if key { &stream.key } else { &stream.address };
        let display = if *revealed {
            value.clone()
        } else {
            "••••••••".into()
        };
        column()
            .gap_1()
            .child(row().justify_between().child(heading(label)).child(
                button(label, crate::tr("复制", "Copy")).on_click(cx.listener(
                    move |panel, _, _, cx| {
                        if let Content::Stream { stream, .. } = &panel.content {
                            let value = if key { &stream.key } else { &stream.address };
                            cx.write_to_clipboard(ClipboardItem::new_string(value.clone()));
                            panel.feedback = crate::tr(
                                "已复制，使用后请清理剪贴板。",
                                "Copied. Clear the clipboard after use.",
                            );
                            cx.notify();
                        }
                    },
                )),
            ))
            .child(
                div()
                    .w_full()
                    .whitespace_nowrap()
                    .text_sm()
                    .child(display)
                    .overflow_x_scrollbar(),
            )
    }

    fn send(&mut self, mut request: Request, cx: &mut Context<Self>) {
        if self.busy || matches!(self.content, Content::Closed) {
            return;
        }
        request.operation_id = self.operation_id;
        self.busy = self
            .shell
            .update(cx, |shell, cx| shell.submit(request, cx))
            .unwrap_or(false);
        if self.busy {
            self.error = SharedString::default();
            self.feedback = "";
        }
        cx.notify();
    }

    fn confirm(&mut self, cx: &mut Context<Self>) {
        let mut request = Request::default();
        let action = match &self.content {
            Content::Account(_) => Action::ConfirmLogin,
            Content::Cover(crop) if crop.review => Action::UploadCover,
            Content::Cover(_) if self.operation_id == 0 => return self.pick_cover(cx),
            Content::Delay(input, _) => {
                let value = input.read(cx).value();
                let seconds = if value.is_empty() {
                    "0"
                } else {
                    value.as_str()
                };
                let Ok(delay) = seconds.parse::<i32>() else {
                    self.error = crate::tr(
                        "直播延时须为非负整数，单位为秒",
                        "Enter the delay in whole seconds, zero or more.",
                    )
                    .into();
                    cx.notify();
                    return;
                };
                request.room = Some(RoomChanges {
                    delay: Some(delay),
                    ..Default::default()
                });
                Action::SaveRoom
            }
            _ => return,
        };
        request.action = action as i32;
        self.send(request, cx);
    }

    fn copy_link(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        match &self.content {
            Content::Login { .. } => {
                let polling = self
                    .shell
                    .read_with(cx, |shell, _| {
                        matches!(shell.pending, Some((_, Action::PollLogin)))
                    })
                    .unwrap_or(false);
                if polling {
                    if let Content::Login { copy_pending, .. } = &mut self.content {
                        *copy_pending = true;
                    }
                } else {
                    self.send(
                        Request {
                            action: Action::LoginLink as i32,
                            ..Default::default()
                        },
                        cx,
                    );
                }
            }
            Content::Verification(link) => {
                cx.write_to_clipboard(ClipboardItem::new_string(link.clone()));
                self.feedback = crate::tr(
                    "已复制验证链接，请勿分享，使用后请清理剪贴板。",
                    "Verification link copied. Keep it private and clear the clipboard after use.",
                );
                cx.notify();
            }
            _ => {}
        }
    }

    fn qr(&self, cx: &Context<Self>) -> Div {
        let mut body = column().gap(px(14.))
            .child(row().justify_center().child(div().p(px(14.)).rounded(px(9.)).bg(rgb(0xffffff))
                .border_1().border_color(cx.theme().border).child(self.picture(204., 204.))))
            .child(muted(crate::tr("使用哔哩哔哩手机客户端扫码；二维码不可用时，复制链接在手机浏览器中打开验证。", "Scan with the Bilibili app. If the QR code is unavailable, copy the link and open it in your phone’s browser.")))
            .child(row().child(button("copy-verification", crate::tr("复制验证链接", "Copy verification link")).compact().disabled(self.busy)
                .on_click(cx.listener(Self::copy_link))));
        match &self.content {
            Content::Login { scanned: true, .. } => {
                body = body.child(heading(crate::tr(
                    "已扫码，请在手机上确认登录",
                    "Scanned. Confirm sign-in on your phone.",
                )))
            }
            Content::Verification(_) => {
                body = body.child(muted(crate::tr(
                    "完成验证后，请关闭此窗口并重新确认开播。不会自动开播。",
                    "After verification, close this dialog and confirm Go live again.",
                )))
            }
            _ => {}
        }
        body
    }
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut submit = None;
        let mut close = crate::tr("关闭", "Close");
        let body = match &self.content {
            Content::Login { .. } | Content::Verification(_) => self.qr(cx),
            Content::Account(name) => {
                submit = Some(crate::tr("保存并登录", "Save and sign in"));
                close = crate::tr("取消", "Cancel");
                column().child(name.clone())
                    .child(muted(crate::tr("确认后保存账号并切换到该账号。切换可能结束当前直播和 OBS 推流。", "Save this account and switch to it. Switching may stop the current broadcast and OBS stream.")))
            }
            Content::CurrentCover => column().items_center().child(self.picture(440., 330.)),
            Content::Cover(crop) => {
                if crop.review {
                    submit = Some(crate::tr("上传封面", "Upload cover"));
                    close = crate::tr("返回裁剪", "Back to crop");
                }
                self.cover_body(crop, window, cx)
            }
            Content::Delay(input, hint) => {
                submit = Some(crate::tr("应用", "Apply"));
                column().child(muted(hint.clone()))
                    .child(Input::new(input).aria_label(hint.clone()).disabled(self.busy))
            }
            Content::Stream { stream, revealed } => column()
                .child(muted(tr_format!("协议 · {}", "Protocol · {}", stream.protocol)))
                .child(self.stream_field(crate::tr("服务器地址", "Server"), false, cx))
                .when(!stream.key.is_empty(), |el| el.child(self.stream_field(crate::tr("推流码", "Stream key"), true, cx)))
                .child(muted(crate::tr("推流信息仅供本人使用。请勿截屏、分享或在直播画面中展示，复制后请清理剪贴板。", "Keep stream credentials private. Do not share screenshots or show them on stream. Clear your clipboard after copying.")))
                .child(button("reveal-stream", if *revealed { crate::tr("隐藏推流信息", "Hide stream key") } else { crate::tr("显示推流信息", "Show stream key") })
                    .on_click(cx.listener(|panel, _, _, cx| {
                        if let Content::Stream { revealed, .. } = &mut panel.content {
                            *revealed = !*revealed;
                            cx.notify();
                        }
                    }))),
            Content::Areas(picker) => column().relative().child(picker.clone()).when(self.busy, |body| {
                body.child(div().absolute().inset_0().occlude().cursor(CursorStyle::OperationNotAllowed))
            }),
            Content::Closed => return div(),
        };
        let shell = self.shell.clone();
        column()
            .gap_0()
            .w_full()
            .flex_none()
            .child(
                body.w_full()
                    .p(px(20.))
                    .gap(px(14.))
                    .when(!self.error.is_empty(), |el| {
                        el.child(selectable(self.error.clone()).text_color(cx.theme().danger))
                    })
                    .when(!self.feedback.is_empty(), |el| {
                        el.child(muted(self.feedback))
                    }),
            )
            .child(
                row()
                    .w_full()
                    .justify_end()
                    .gap_2()
                    .px_4()
                    .py_3()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .bg(surface2(cx))
                    .child(
                        button(
                            "dismiss-studio",
                            if self.busy {
                                crate::tr("取消提交", "Cancel")
                            } else {
                                close
                            },
                        )
                        .ghost()
                        .on_click(move |_, window, cx| {
                            let _ =
                                shell.update(cx, |shell, cx| shell.cancel_studio_panel(window, cx));
                        }),
                    )
                    .when_some(submit, |el, label| {
                        el.child(
                            button(
                                "confirm-studio",
                                if self.busy {
                                    crate::tr("提交中…", "Submitting…")
                                } else {
                                    label
                                },
                            )
                            .primary()
                            .disabled(self.busy)
                            .on_click(cx.listener(|panel, _, _, cx| panel.confirm(cx))),
                        )
                    }),
            )
    }
}

impl Shell {
    pub(crate) fn open_cover(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.room.is_none() {
            return;
        }
        let crop = Crop::new(cx);
        self.show_panel(
            crate::tr("直播封面", "Live cover"),
            Content::Cover(Box::new(crop)),
            0,
            None,
            window,
            cx,
        );
    }

    pub(super) fn open_delay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(room) = &self.room else { return };
        let hint = if room.delay_hint.is_empty() {
            crate::tr(
                "留空或输入 0 关闭延时",
                "Leave blank or enter 0 to turn off the delay.",
            )
            .into()
        } else {
            room.delay_hint.clone().into()
        };
        let value = room
            .delay
            .map(|delay| delay.to_string())
            .unwrap_or_default();
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(value)
                .placeholder(crate::tr("输入延时秒数", "Enter seconds"))
                .validate(|value, _| value.bytes().all(|c| c.is_ascii_digit()))
        });
        self.show_panel(
            crate::tr("直播延时（秒）", "Stream delay (seconds)"),
            Content::Delay(input, hint),
            0,
            None,
            window,
            cx,
        );
    }

    fn show_panel(
        &mut self,
        title: &'static str,
        content: Content,
        operation_id: u64,
        image: Option<Vec<u8>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if window.has_active_dialog(cx) {
            if let Some(action) = content.cancel_action().filter(|_| operation_id != 0) {
                self.submit(
                    Request {
                        action: action as i32,
                        operation_id,
                        ..Default::default()
                    },
                    cx,
                );
            }
            return;
        }
        let width = match &content {
            Content::Cover(_) => 800.,
            Content::Areas(_) => 640.,
            _ => 520.,
        };
        let shell = cx.weak_entity();
        let view = cx.new(|cx| {
            let mut panel = Panel {
                shell: shell.clone(),
                operation_id,
                content,
                image: None,
                decoding: None,
                busy: false,
                dismiss: false,
                error: SharedString::default(),
                feedback: "",
            };
            if let Some(bytes) = image {
                panel.decode(bytes, cx);
            }
            if let Content::Areas(picker) = &panel.content {
                cx.subscribe(picker, |panel, _, selected: &Selected, cx| {
                    panel.send(
                        Request {
                            action: Action::SetArea as i32,
                            area_id: selected.0,
                            ..Default::default()
                        },
                        cx,
                    );
                })
                .detach();
            }
            if let Content::Cover(crop) = &panel.content {
                crop.subscribe(window, cx);
            }
            panel
        });
        let panel = view.clone();
        let id = window.open_dialog(cx, move |dialog, _, cx| {
            let shell = shell.clone();
            let confirm = panel.clone();
            let title = match &panel.read(cx).content {
                Content::Account(_) => crate::tr("保存并登录", "Save and sign in"),
                Content::Cover(crop) if crop.review => crate::tr("确认封面", "Confirm cover"),
                _ => title,
            };
            dialog
                .entrance(gpui_kit::component::dialog::DialogEntrance::Fade)
                .centered()
                .p_0()
                .gap_0()
                .rounded(px(14.))
                .overflow_hidden()
                .title(
                    div()
                        .w_full()
                        .px(px(22.))
                        .py(px(14.))
                        .border_b_1()
                        .border_color(cx.theme().border)
                        .child(heading(title)),
                )
                .width(px(width))
                .child(panel.clone())
                .on_ok(move |_, _, cx| {
                    confirm.update(cx, |panel, cx| panel.confirm(cx));
                    false
                })
                .on_cancel(move |_, _, cx| {
                    shell
                        .update(cx, |shell, cx| shell.request_panel_cancel(cx))
                        .unwrap_or(true)
                })
        });
        self.studio.panel = Some(OpenPanel {
            id,
            view,
            expiry: None,
            poll: None,
        });
    }

    fn release_panel(&mut self, cancel: bool, cx: &mut Context<Self>) -> Option<DialogId> {
        let panel = self.studio.panel.take()?;
        let request = panel.view.update(cx, |panel, cx| {
            let cancel_action = panel
                .content
                .cancel_action()
                .filter(|_| panel.operation_id != 0);
            panel.clear_image(cx);
            panel.content = Content::Closed;
            cx.notify();
            cancel_action.map(|action| Request {
                action: action as i32,
                operation_id: panel.operation_id,
                ..Default::default()
            })
        });
        if cancel && let Some(request) = request {
            self.submit(request, cx);
        }
        Some(panel.id)
    }

    // 提交可能已在平台生效。先取消在途操作，等真实回执决定能否关闭或重试。
    fn request_panel_cancel(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(open) = &self.studio.panel else {
            return true;
        };
        if open.view.read(cx).busy {
            let changing_cover = matches!(
                self.pending,
                Some((_, Action::Cover | Action::ReframeCover))
            );
            if changing_cover || matches!(self.pending, Some((_, Action::LoginLink))) {
                // 取景回执可能已经更换操作编号，等回执再释放最新原图。
                open.view.update(cx, |panel, _| panel.dismiss = true);
                if changing_cover {
                    self.request(Action::Cancel, cx);
                }
                return false;
            }
            self.request(Action::Cancel, cx);
            return false;
        }
        if matches!(&open.view.read(cx).content, Content::Cover(crop) if crop.review) {
            open.view.update(cx, |panel, cx| {
                if let Content::Cover(crop) = &mut panel.content {
                    crop.review = false;
                    cx.notify();
                }
            });
            return false;
        }
        self.release_panel(true, cx);
        true
    }

    fn cancel_studio_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.studio.panel.as_ref().map(|panel| panel.id) else {
            return;
        };
        if self.request_panel_cancel(cx) {
            window.close_dialog_by_id(id, cx);
        }
    }

    pub(super) fn close_studio_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.release_panel(false, cx) {
            window.close_dialog_by_id(id, cx);
        }
    }

    fn expire_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(panel) = &mut self.studio.panel else {
            return;
        };
        let timeout = cx.background_executor().timer(Duration::from_secs(180));
        panel.expiry = Some(cx.spawn_in(window, async move |shell, cx| {
            timeout.await;
            let _ = shell.update_in(cx, |shell, window, cx| {
                shell.cancel_studio_panel(window, cx);
                shell.notice(
                    crate::tr(
                        "验证已过期，请重新发起操作",
                        "Verification expired. Try again.",
                    ),
                    cx,
                );
            });
        }));
    }

    fn schedule_poll(&mut self, cx: &mut Context<Self>) {
        let Some(panel) = &mut self.studio.panel else {
            return;
        };
        let operation_id = panel.view.read(cx).operation_id;
        let timer = cx.background_executor().timer(Duration::from_secs(2));
        panel.poll = Some(cx.spawn(async move |shell, cx| {
            timer.await;
            let _ = shell.update(cx, |shell, cx| {
                shell.submit(
                    Request {
                        action: Action::PollLogin as i32,
                        operation_id,
                        ..Default::default()
                    },
                    cx,
                );
            });
        }));
    }

    pub(super) fn apply_studio_panel(
        &mut self,
        action: Action,
        reply: &mut Reply,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ok = reply.error.is_empty();
        let operation_id = reply.operation_id;
        match action {
            Action::Login if ok => {
                let Some(login) = reply.login.take() else {
                    return;
                };
                self.show_panel(
                    crate::tr("扫码验证", "Scan to verify"),
                    Content::Login {
                        scanned: login.scanned,
                        copy_pending: false,
                    },
                    operation_id,
                    Some(login.qr_png),
                    window,
                    cx,
                );
                self.expire_panel(window, cx);
                if login.polling {
                    self.schedule_poll(cx);
                }
            }
            Action::LoginLink => {
                let Some(open) = &self.studio.panel else {
                    return;
                };
                let dismiss = open.view.update(cx, |panel, cx| {
                    panel.busy = false;
                    panel.error = reply.error.clone().into();
                    if ok && !panel.dismiss && panel.operation_id == operation_id
                        && let Some(login) = reply.login.take().filter(|login| !login.url.is_empty())
                    {
                        cx.write_to_clipboard(ClipboardItem::new_string(login.url));
                        panel.feedback = crate::tr("已复制验证链接，请勿分享，使用后请清理剪贴板。", "Verification link copied. Keep it private and clear the clipboard after use.");
                    }
                    cx.notify();
                    panel.dismiss
                });
                if dismiss {
                    self.cancel_studio_panel(window, cx);
                } else {
                    self.schedule_poll(cx);
                }
            }
            Action::PollLogin | Action::ConfirmLogin => {
                let Some(open) = &mut self.studio.panel else {
                    return;
                };
                let Some(login) = reply
                    .login
                    .take()
                    .filter(|_| operation_id == open.view.read(cx).operation_id)
                else {
                    return self.close_studio_panel(window, cx);
                };
                if !login.pending_name.is_empty() {
                    open.poll = None;
                    open.view.update(cx, |panel, cx| {
                        panel.clear_image(cx);
                        panel.content = Content::Account(login.pending_name);
                        panel.feedback = "";
                        panel.error = reply.error.clone().into();
                        panel.busy = false;
                        cx.notify();
                    });
                    if action == Action::PollLogin {
                        self.expire_panel(window, cx);
                    }
                } else if ok && login.polling {
                    let copy = open.view.update(cx, |panel, cx| {
                        let Content::Login {
                            scanned,
                            copy_pending,
                        } = &mut panel.content
                        else {
                            return false;
                        };
                        if *scanned != login.scanned {
                            *scanned = login.scanned;
                            cx.notify();
                        }
                        std::mem::take(copy_pending)
                    });
                    if copy
                        && self.submit(
                            Request {
                                action: Action::LoginLink as i32,
                                operation_id,
                                ..Default::default()
                            },
                            cx,
                        )
                    {
                        if let Some(open) = &self.studio.panel {
                            open.view.update(cx, |panel, cx| {
                                panel.busy = true;
                                cx.notify();
                            });
                        }
                    } else {
                        self.schedule_poll(cx);
                    }
                } else {
                    self.close_studio_panel(window, cx);
                }
            }
            Action::StartLive => {
                if let Some(login) = reply.login.take().filter(|login| login.verification) {
                    self.show_panel(
                        crate::tr("扫码验证", "Scan to verify"),
                        Content::Verification(login.url),
                        operation_id,
                        Some(login.qr_png),
                        window,
                        cx,
                    );
                    self.expire_panel(window, cx);
                }
            }
            Action::ViewCover if ok => {
                self.show_panel(
                    crate::tr("当前直播封面", "Current live cover"),
                    Content::CurrentCover,
                    0,
                    Some(std::mem::take(&mut reply.cover_jpeg)),
                    window,
                    cx,
                );
            }
            Action::Cover | Action::ReframeCover => {
                if let Some(open) = &self.studio.panel {
                    let dismiss = open.view.update(cx, |panel, cx| {
                        panel.apply_cover(reply, window, cx);
                        panel.dismiss
                    });
                    if dismiss {
                        self.cancel_studio_panel(window, cx);
                    }
                }
            }
            Action::StreamInfo if ok => {
                if let Some(stream) = reply.stream.take() {
                    self.show_panel(
                        crate::tr("推流信息", "Stream key"),
                        Content::Stream {
                            stream,
                            revealed: false,
                        },
                        0,
                        None,
                        window,
                        cx,
                    );
                }
            }
            Action::Category if ok => {
                let current = self
                    .room
                    .as_ref()
                    .and_then(|room| room.area.as_ref())
                    .map(|area| area.id);
                let picker = AreaPicker::new(std::mem::take(&mut reply.areas), current, window, cx);
                self.show_panel(
                    crate::tr("选择直播分区", "Choose category"),
                    Content::Areas(picker),
                    0,
                    None,
                    window,
                    cx,
                );
            }
            Action::SetArea | Action::UploadCover | Action::SaveRoom => {
                let Some(open) = &self.studio.panel else {
                    return;
                };
                if ok
                    || (action == Action::SetArea && !reply.notice.is_empty())
                    || (action == Action::UploadCover
                        && operation_id != open.view.read(cx).operation_id)
                {
                    self.close_studio_panel(window, cx);
                } else {
                    open.view.update(cx, |panel, cx| {
                        panel.busy = false;
                        panel.error = reply.error.clone().into();
                        cx.notify();
                    });
                }
            }
            _ => {}
        }
    }
}
