mod editor;
mod panel;

use crate::{Action, Page, Shell, ui::*};
use arcana_bridge::{Area, Reply, State, Thumbnail, reply};
use editor::RoomEditor;
use gpui_kit::{
    component::{
        ActiveTheme, Disableable,
        button::{Button, ButtonVariants},
    },
    prelude::*,
    *,
};
use panel::OpenPanel;
use std::sync::Arc;

pub(super) struct Studio {
    editor: RoomEditor,
    panel: Option<OpenPanel>,
    thumbnail_id: u64,
    thumbnail: Option<Arc<RenderImage>>,
    decoding: Option<Task<()>>,
}

impl Studio {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Shell>) -> Self {
        Self {
            editor: RoomEditor::new(window, cx),
            panel: None,
            thumbnail_id: 0,
            thumbnail: None,
            decoding: None,
        }
    }

    pub(super) fn release_view(&mut self, cx: &mut App) {
        self.clear_thumbnail(cx);
    }

    fn clear_thumbnail(&mut self, cx: &mut App) {
        self.thumbnail_id = 0;
        self.decoding = None;
        if let Some(image) = self.thumbnail.take() {
            cx.drop_image(image, None);
        }
    }
}

fn area_name(area: &Area) -> String {
    if area.parent.is_empty() {
        area.name.clone()
    } else {
        format!("{} / {}", area.parent, area.name)
    }
}

impl Shell {
    // 缩略图和刷新回执分别到达，旧账号、旧封面或上一轮解码均不能覆盖新图。
    pub(super) fn apply_thumbnail(&mut self, thumbnail: Thumbnail, cx: &mut Context<Self>) {
        if self.studio.thumbnail_id != 0 && self.studio.thumbnail_id == thumbnail.id {
            self.decode_thumbnail(thumbnail.jpeg, cx);
        }
    }

    fn decode_thumbnail(&mut self, bytes: Vec<u8>, cx: &mut Context<Self>) {
        let renderer = cx.svg_renderer();
        let decode = cx.background_spawn(async move {
            Image::from_bytes(ImageFormat::Jpeg, bytes).to_image_data(renderer)
        });
        self.studio.decoding = Some(cx.spawn(async move |shell, cx| {
            let result = decode.await;
            let _ = shell.update(cx, |shell, cx| {
                shell.studio.decoding = None;
                if let Ok(image) = result {
                    if let Some(old) = shell.studio.thumbnail.replace(image) {
                        cx.drop_image(old, None);
                    }
                    cx.notify();
                }
            });
        }));
    }

    pub(super) fn apply_room(
        &mut self,
        action: Action,
        reply: &mut Reply,
        state: &mut State,
        changed_identity: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let new_room = self
            .studio
            .editor
            .room_id
            .zip(self.room.as_ref())
            .is_some_and(|(id, room)| id != room.id);
        if changed_identity || new_room || state.room_cleared {
            self.close_studio_panel(window, cx);
            self.studio.clear_thumbnail(cx);
            // 修改代理会重建客户端，同一账号重新查询房间时保留尚未提交的草稿。
            if new_room
                || (changed_identity
                    && !matches!(action, Action::SaveSettings | Action::ResetSettings))
            {
                self.studio.editor.clear_room(window, cx);
            }
        }
        if self.room.as_ref().is_some_and(|room| !room.has_cover) {
            self.studio.clear_thumbnail(cx);
        } else if action == Action::UploadCover
            && let Some(reply::Result::Image(bytes)) = &mut reply.result
        {
            let bytes = std::mem::take(bytes);
            self.studio.clear_thumbnail(cx);
            self.decode_thumbnail(bytes, cx);
        } else if state.thumbnail_id != 0 {
            self.studio.clear_thumbnail(cx);
            self.studio.thumbnail_id = state.thumbnail_id;
        }
        self.studio.editor.apply(
            self.room.as_ref(),
            action,
            !reply.error.is_empty(),
            state.blocklist.take(),
            window,
            cx,
        );
        self.apply_studio_panel(action, reply, window, cx);
    }

    fn studio_action(
        &self,
        id: &'static str,
        label: &'static str,
        action: Action,
        cx: &Context<Self>,
    ) -> Button {
        button(id, label).disabled(self.show_busy()).on_click(
            cx.listener(move |shell, _, window, cx| shell.open_action(action, window, cx)),
        )
    }

    fn room_summary(&self, narrow: bool, cx: &Context<Self>) -> Div {
        let Some(room) = &self.room else {
            let signed_in = self.identity.verified;
            return row()
                .self_flex_start()
                .max_w_full()
                .flex_wrap()
                .gap(px(14.))
                .p(px(14.))
                .rounded(px(10.))
                .border_1()
                .border_dashed()
                .border_color(cx.theme().border)
                .child(muted(if signed_in {
                    crate::tr(
                        "尚未载入直播间，刷新后即可编辑。",
                        "Room not loaded yet. Refresh to load it.",
                    )
                } else {
                    crate::tr(
                        "登录账号后载入直播间，再连接 OBS。",
                        "Sign in to load your room, then connect OBS.",
                    )
                }))
                .child(if signed_in {
                    self.studio_action(
                        "load-empty-room",
                        crate::tr("刷新房间", "Refresh room"),
                        Action::RefreshRoom,
                        cx,
                    )
                } else {
                    button("studio-accounts", crate::tr("前往账号", "Go to Accounts"))
                        .on_click(cx.listener(|shell, _, _, cx| shell.navigate(Page::Accounts, cx)))
                });
        };
        let width = if narrow { 112. } else { 176. };
        let cover = div()
            .id("room-cover")
            .flex_none()
            .relative()
            .w(px(width))
            .h(px(width * 0.75))
            .rounded(px(7.))
            .overflow_hidden()
            .flex()
            .items_center()
            .justify_center()
            .bg(surface2(cx))
            .child(match &self.studio.thumbnail {
                Some(image) => img(image.clone())
                    .size_full()
                    .object_fit(ObjectFit::Cover)
                    .into_any_element(),
                None => muted(crate::tr("暂无封面", "No cover"))
                    .text_size(px(12.))
                    .into_any_element(),
            })
            .when(room.live, |frame| {
                frame.child(
                    div()
                        .absolute()
                        .top_2()
                        .left_2()
                        .px(px(7.))
                        .py(px(2.))
                        .rounded(px(5.))
                        .bg(rgb(0xd23e5b))
                        .text_color(rgb(0xffffff))
                        .font_weight(FontWeight::BOLD)
                        .text_size(px(11.))
                        .child(crate::tr("直播中", "LIVE")),
                )
            })
            .when(room.has_cover, |frame| {
                frame
                    .cursor_pointer()
                    .focusable()
                    .tab_stop(true)
                    .on_key_down(cx.listener(|shell, event: &KeyDownEvent, window, cx| {
                        if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                            cx.stop_propagation();
                            shell.open_action(Action::ViewCover, window, cx);
                        }
                    }))
                    .on_click(cx.listener(|shell, _, window, cx| {
                        shell.open_action(Action::ViewCover, window, cx)
                    }))
            });
        let room_id = room.id;
        let meta = |label: &'static str, value: String| {
            row()
                .text_size(px(13.))
                .child(muted(label).flex_none().w(px(58.5)))
                .child(
                    selectable(value)
                        .id((ElementId::from("room-meta"), label))
                        .flex_1()
                        .min_w_0(),
                )
        };
        row()
            .items_start()
            .gap(px(if narrow { 12. } else { 16. }))
            .child(cover)
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .gap(px(10.))
                    .child(
                        selectable(if room.title.is_empty() {
                            crate::tr("未设置标题", "Untitled room").into()
                        } else {
                            room.title.clone()
                        })
                        .selectable(!room.title.is_empty())
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(18.)),
                    )
                    .child(
                        column()
                            .gap_1()
                            .child(
                                meta(crate::tr("房间号", "Room"), room_id.to_string()).child(
                                    Button::new("open-room")
                                        .link()
                                        .flex_none()
                                        .h(px(22.))
                                        .p_0()
                                        .text_size(px(13.))
                                        .label(crate::tr("打开直播间 ↗", "Open live room ↗"))
                                        .on_click(move |_, _, cx| {
                                            crate::open_link(
                                                cx,
                                                &format!("https://live.bilibili.com/{room_id}"),
                                            )
                                        }),
                                ),
                            )
                            .child(meta(
                                crate::tr("分区", "Category"),
                                room.area
                                    .as_ref()
                                    .filter(|area| area.id > 0)
                                    .map(area_name)
                                    .unwrap_or_else(|| crate::tr("未设置", "Not set").into()),
                            )),
                    )
                    .when(!room.cover_status.is_empty(), |el| {
                        el.child(muted(tr_format!("封面{}", "Cover: {}", room.cover_status)))
                    }),
            )
    }

    fn room_card(&self, narrow: bool, cx: &Context<Self>) -> Div {
        let disabled = self.show_busy() || self.room.is_none();
        let tool = |b: Button| {
            b.flex_1()
                .min_w_0()
                .h(px(44.))
                .px(px(6.))
                .bg(surface2(cx))
                .text_size(px(13.))
        };
        let first = row()
            .gap_2()
            .flex_1()
            .min_w_0()
            .child(tool(
                self.studio_action(
                    "room-area",
                    crate::tr("分区", "Category"),
                    Action::Category,
                    cx,
                )
                .disabled(disabled),
            ))
            .child(tool(
                self.studio_action(
                    "room-change-cover",
                    crate::tr("封面", "Cover"),
                    Action::Cover,
                    cx,
                )
                .disabled(disabled),
            ));
        let second = row()
            .gap_2()
            .flex_1()
            .min_w_0()
            .child(tool(
                button("room-delay", crate::tr("延迟", "Delay"))
                    .disabled(disabled)
                    .on_click(cx.listener(|shell, _, window, cx| shell.open_delay(window, cx))),
            ))
            .child(tool(
                self.studio_action(
                    "room-stream",
                    crate::tr("推流信息", "Stream key"),
                    Action::StreamInfo,
                    cx,
                )
                .disabled(
                    disabled || !self.room.as_ref().is_some_and(|room| room.stream_available),
                ),
            ));
        let tools = if narrow {
            column()
                .gap_2()
                .child(first.flex_none())
                .child(second.flex_none())
        } else {
            row().gap_2().child(first).child(second)
        };
        let body = column()
            .gap(px(18.))
            .child(self.room_summary(narrow, cx))
            .child(tools)
            .child(self.room_fields(cx));
        panel(
            crate::tr("直播间", "Live room"),
            Some(help_button("room", cx)),
            body,
            cx,
        )
    }

    fn readiness(&self, cx: &Context<Self>) -> Div {
        let uid = &self.identity.active_uid;
        let signed_in = self.identity.verified;
        let account = self
            .identity
            .accounts
            .iter()
            .find(|account| account.uid == *uid);
        let area = self
            .room
            .as_ref()
            .and_then(|room| room.area.as_ref())
            .filter(|area| area.id > 0);
        let items: [(&str, SharedString, bool, Option<Button>); 5] = [
            (
                crate::tr("账号", "Accounts"),
                if signed_in {
                    account
                        .filter(|a| !a.name.is_empty())
                        .map_or_else(|| uid.clone(), |a| format!("{} · {}", a.name, uid))
                        .into()
                } else {
                    crate::tr("未登录", "Not signed in").into()
                },
                signed_in,
                (!signed_in).then(|| {
                    button("ready-login", crate::tr("登录", "Sign in"))
                        .on_click(cx.listener(|shell, _, _, cx| shell.navigate(Page::Accounts, cx)))
                }),
            ),
            (
                crate::tr("直播间", "Live room"),
                self.room.as_ref().map_or_else(
                    || crate::tr("未载入", "Not loaded").into(),
                    |room| tr_format!("房间 {}", "Room {}", room.id).into(),
                ),
                self.room.is_some(),
                (signed_in && self.room.is_none()).then(|| {
                    self.studio_action(
                        "ready-load",
                        crate::tr("载入", "Load"),
                        Action::RefreshRoom,
                        cx,
                    )
                }),
            ),
            (
                crate::tr("分区", "Category"),
                area.map_or_else(
                    || crate::tr("开播前必须设置", "Required before going live").into(),
                    |a| area_name(a).into(),
                ),
                area.is_some(),
                (self.room.is_some() && area.is_none()).then(|| {
                    self.studio_action(
                        "ready-area",
                        crate::tr("选择", "Choose"),
                        Action::Category,
                        cx,
                    )
                }),
            ),
            (
                "OBS",
                if self.obs.connected {
                    crate::tr("已连接", "Connected")
                } else {
                    crate::tr("未连接，推流前需要连接", "Required for streaming")
                }
                .into(),
                self.obs.connected,
                (!self.obs.connected).then(|| {
                    self.studio_action(
                        "ready-obs",
                        crate::tr("连接", "Connection"),
                        Action::ConnectObs,
                        cx,
                    )
                }),
            ),
            (
                crate::tr("弹幕", "Chat"),
                if self.chat.connected {
                    crate::tr("接收中", "Receiving")
                } else {
                    crate::tr("未连接", "Not connected")
                }
                .into(),
                self.chat.connected,
                None,
            ),
        ];
        let list = column()
            .gap_0()
            .my(px(-6.))
            .children(
                items
                    .into_iter()
                    .enumerate()
                    .map(|(i, (label, detail, done, fix))| {
                        let color: Hsla = if done {
                            rgb(0x19805f).into()
                        } else if i < 4 {
                            rgb(0xb17208).into()
                        } else {
                            cx.theme().border
                        };
                        row()
                            .min_h(px(52.))
                            .py(px(6.))
                            .gap_3()
                            .when(i > 0, |el| el.border_t_1().border_color(cx.theme().border))
                            .child(
                                div()
                                    .flex_none()
                                    .size(px(10.))
                                    .rounded_full()
                                    .border_2()
                                    .border_color(color)
                                    .when(done, |el| el.bg(color)),
                            )
                            .child(
                                column()
                                    .flex_1()
                                    .min_w_0()
                                    .gap_0()
                                    .child(heading(label).text_size(px(13.5)))
                                    .child(
                                        selectable_detail(detail)
                                            .id(("ready-value", i))
                                            .selectable(done && i < 3)
                                            .text_size(px(12.5))
                                            .truncate(),
                                    ),
                            )
                            .when_some(fix, |el, button| {
                                el.child(button.h(px(30.)).text_size(px(13.)))
                            })
                    }),
            );
        panel(crate::tr("开播准备", "Ready to go live"), None, list, cx)
    }

    pub(super) fn studio(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let width = window.viewport_size().width;
        let main = column()
            .min_w_0()
            .gap(px(18.))
            .child(self.room_card(width <= px(560.), cx))
            .child(self.blocklist_card(cx));
        let side = column()
            .min_w_0()
            .gap(px(18.))
            .child(self.readiness(cx))
            .child(self.studio_obs(cx));
        let grid = if width <= px(1100.) {
            column().child(main).child(side)
        } else {
            row()
                .items_start()
                .child(main.flex_1().flex_grow(1.35))
                .child(side.flex_1().min_w(px(320.)))
        };
        column()
            .w_full()
            .gap(px(18.))
            .child(
                page_header(
                    crate::tr("直播台", "Studio"),
                    crate::tr(
                        "准备直播间与 OBS；任何页面都可在顶栏开播或停播。",
                        "Prepare the room and OBS. Go live from the top bar on any page.",
                    ),
                )
                .child(
                    self.studio_action(
                        "refresh-studio",
                        crate::tr("刷新房间", "Refresh room"),
                        Action::RefreshRoom,
                        cx,
                    )
                    .disabled(self.show_busy() || self.identity.active_uid.is_empty()),
                ),
            )
            .child(grid.gap(px(18.)).w_full().flex_none())
            .into_any_element()
    }
}
