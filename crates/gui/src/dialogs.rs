use crate::{Action, Shell, ui::*};
use gpui_kit::{
    assets::IconName as I,
    component::{
        ActiveTheme, WindowExt, button::ButtonVariants, checkbox::Checkbox, input::Input,
        scroll::ScrollableElement,
    },
    prelude::*,
    *,
};

impl Shell {
    // 弹窗只收集本地草稿；确认后提交操作类型，不把输入值传给预览后端。
    pub(super) fn open_action(
        &mut self,
        action: Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if window.has_active_dialog(cx) {
            return;
        }
        let shell = cx.entity();
        let body = match action {
            Action::StartLive => {
                window.open_alert_dialog(cx, move |dialog, _, _| {
                    let shell = shell.clone();
                    dialog.centered().confirm().title("开始直播？")
                        .description("请先登录、选择直播分区并检查 OBS。当前为界面预览，确认后不会开播或推流。")
                        .cancel_text("取消").ok_text("确认开播")
                        .on_ok(move |_, _, cx| {
                            shell.update(cx, |shell, cx| shell.request(action, cx));
                            true
                        })
                });
                return;
            }
            Action::AddModerator | Action::Block | Action::Mute => {
                let message = format!(
                    "请先核对昵称和 UID。预览模式未查询观众身份，确认后不会执行「{}」。",
                    action.label()
                );
                window.open_alert_dialog(cx, move |dialog, _, _| {
                    let shell = shell.clone();
                    dialog
                        .confirm()
                        .centered()
                        .title(action.label())
                        .description(message.clone())
                        .cancel_text("取消")
                        .ok_text("确认操作")
                        .on_ok(move |_, _, cx| {
                            shell.update(cx, |shell, cx| shell.request(action, cx));
                            true
                        })
                });
                return;
            }
            Action::Category => Panel::Category(input("搜索分区名称", window, cx)),
            Action::ChooseDisplays => {
                Panel::Displays(cx.new(|cx| DisplayPicker::new(&self.outputs.displays, cx)))
            }
            Action::Cover => Panel::Cover,
            Action::StreamInfo => Panel::StreamInfo,
            Action::Login => Panel::Login,
            _ => return self.request(action, cx),
        };
        window.open_dialog(cx, move |dialog, _, cx| {
            let shell = shell.clone();
            let (content, confirm) = body.content(cx);
            let picker = match &body {
                Panel::Displays(picker) => Some(picker.clone()),
                _ => None,
            };
            dialog
                .centered()
                .width(px(470.))
                .title(action.label())
                .child(content)
                .footer(
                    row()
                        .justify_end()
                        .child(
                            button("dismiss-action", "取消")
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(button("confirm-action", confirm).primary().on_click(
                            move |_, window, cx| {
                                window.close_dialog(cx);
                                shell.update(cx, |shell, cx| {
                                    if let Some(picker) = &picker {
                                        shell
                                            .outputs
                                            .displays
                                            .clone_from(&picker.read(cx).selected);
                                        shell.notice("已更新本次预览的显示器选择", cx);
                                    } else {
                                        shell.request(action, cx);
                                    }
                                });
                            },
                        )),
                )
        });
    }
}

impl Panel {
    fn content(&self, cx: &App) -> (Div, &'static str) {
        match self {
            Panel::Login => (
                column()
                    .items_center()
                    .child(
                        icon(I::ScanLine)
                            .size(px(80.))
                            .text_color(cx.theme().primary),
                    )
                    .child(heading("使用哔哩哔哩手机客户端扫码"))
                    .child(muted("预览模式不会生成登录码或读取账号。")),
                "获取二维码",
            ),
            Panel::Category(search) => (
                column()
                    .child(Input::new(search).prefix(icon(I::Search)).cleanable(true))
                    .child(heading("最近使用"))
                    .child(muted("暂无最近使用的分区"))
                    .child(heading("全部分区"))
                    .child(muted("登录后从直播间获取可用分区。")),
                "刷新分区",
            ),
            Panel::Cover => (
                column()
                    .child(
                        column()
                            .h(px(194.))
                            .items_center()
                            .justify_center()
                            .rounded_lg()
                            .bg(cx.theme().muted)
                            .child(icon(I::ImageUp).size(px(38.)))
                            .child(heading("尚未选择封面"))
                            .child(muted("选图后可裁剪并预览")),
                    )
                    .child(muted("预览模式不读取本地图片，也不会上传。")),
                "选择图片",
            ),
            Panel::StreamInfo => (
                column()
                    .child(setting("推流地址", "", badge("未获取")))
                    .child(setting("推流密钥", "", icon(I::Lock)))
                    .child(muted("推流信息仅供本人使用，请避免截屏或分享。")),
                "获取推流信息",
            ),
            Panel::Displays(picker) => (column().child(picker.clone()), "应用选择"),
        }
    }
}

enum Panel {
    Category(Entity<gpui_kit::component::input::InputState>),
    Cover,
    StreamInfo,
    Login,
    Displays(Entity<DisplayPicker>),
}

struct DisplayPicker {
    selected: std::collections::HashSet<DisplayId>,
    _changes: Subscription,
}

impl DisplayPicker {
    fn new(selection: &std::collections::HashSet<DisplayId>, cx: &mut Context<Self>) -> Self {
        let view = cx.weak_entity();
        let changes = cx.observe_displays(move |_, cx| {
            if let Some(picker) = view.upgrade() {
                picker.update(cx, |picker, cx| {
                    picker.remove_disconnected(cx);
                    cx.notify();
                });
            }
        });
        let mut picker = Self {
            selected: selection.clone(),
            _changes: changes,
        };
        picker.remove_disconnected(cx);
        picker
    }

    fn remove_disconnected(&mut self, cx: &App) {
        self.selected.retain(|id| cx.find_display(*id).is_some());
    }
}

impl Render for DisplayPicker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let displays = cx.displays();
        let primary = cx.primary_display().map(|display| display.id());
        let mut list = column().gap_3();
        if displays.is_empty() {
            return list.child(muted("未检测到显示器"));
        }
        for (index, display) in displays.into_iter().enumerate() {
            let id = display.id();
            let size = display.bounds().size;
            let main = primary == Some(id);
            let title = format!(
                "显示器 {}    {} × {}{}",
                index + 1,
                f32::from(size.width),
                f32::from(size.height),
                if main { " · 主显示器" } else { "" }
            );
            list = list.child(
                row().child(icon(I::Monitor)).child(
                    Checkbox::new(("display", index))
                        .label(title)
                        .checked(self.selected.contains(&id))
                        .on_change(cx.listener(move |this, checked: &bool, _, cx| {
                            if *checked {
                                this.selected.insert(id);
                            } else {
                                this.selected.remove(&id);
                            }
                            cx.notify();
                        })),
                ),
            );
        }
        column()
            .child(div().max_h(px(216.)).child(list).overflow_y_scrollbar())
            .child(muted("未选择时使用主显示器。预览不会启动浮层。"))
    }
}
