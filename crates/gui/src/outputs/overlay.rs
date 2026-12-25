mod preview;

use super::*;
use gpui_kit::component::{
    Sizable, WindowExt,
    button::Button,
    color_picker::{ColorPickerState, ColorSelect},
    input::Input,
};

const ANCHORS: [&str; 9] = [
    "左上", "上中", "右上", "左中", "居中", "右中", "左下", "下中", "右下",
];
const PALETTE: [(&str, u32); 8] = [
    ("文字", 0xffffff),
    ("背景", 0x181c24),
    ("舰长", 0xe88c8c),
    ("提督", 0xe88c8c),
    ("总督", 0xe88c8c),
    ("醒目留言", 0xe6c77a),
    ("渐变起始色", 0xff4fa3),
    ("渐变结束色", 0xff8fcb),
];

pub(super) struct Overlay {
    tab: usize,
    elegant: bool,
    preview: bool,
    content: usize,
    anchor: usize,
    width: Number,
    height: Number,
    x: Number,
    y: Number,
    padding: [Number; 4],
    font: Entity<InputState>,
    size: Number,
    weight: Number,
    italic: bool,
    outline: bool,
    colors: Option<[Entity<ColorPickerState>; PALETTE.len()]>,
    text_alpha: Percent,
    background_alpha: Percent,
    subscriptions: Vec<Subscription>,
    align: usize,
    history_scale: Number,
    latest_scale: Number,
    line_gap: Number,
    message_gap: Number,
    max_messages: Number,
    max_lines: Number,
    history_alpha: Percent,
    gradient: bool,
    radius: Number,
    border: Percent,
    shadow: Percent,
    animate: bool,
    duration: Number,
    distance: Number,
    idle_hide: bool,
    timeout: Number,
    replay: usize,
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    taskbar: bool,
}

impl Outputs {
    fn appearance(&mut self) -> &mut Overlay {
        self.overlay.as_mut().unwrap()
    }
}

impl Overlay {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Shell>) -> Self {
        let font = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("系统默认字体")
                .validate(|s, _| s.len() <= 256 && !s.contains('\0'))
        });
        let font_subscription = cx.subscribe(&font, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        Self {
            tab: 0,
            elegant: false,
            preview: true,
            content: 0,
            anchor: 3,
            width: Number::new("宽度", 420, 1, 32768, window, cx),
            height: Number::new("高度", 180, 1, 32768, window, cx),
            x: Number::new("水平偏移", 0, -32768, 32768, window, cx),
            y: Number::new("垂直偏移", 0, -32768, 32768, window, cx),
            padding: [
                ("上边距", 12),
                ("右边距", 16),
                ("下边距", 12),
                ("左边距", 16),
            ]
            .map(|(name, v)| Number::new(name, v, 0, 32768, window, cx)),
            font,
            size: Number::new("字号", 16, 1, 32768, window, cx),
            weight: Number::new("字重", 500, 100, 900, window, cx),
            italic: false,
            outline: true,
            colors: None,
            text_alpha: Percent::new(100., cx),
            background_alpha: Percent::new(35., cx),
            subscriptions: vec![font_subscription],
            align: 0,
            history_scale: Number::new("历史文字（%）", 100, 50, 150, window, cx),
            latest_scale: Number::new("最新文字（%）", 100, 50, 200, window, cx),
            line_gap: Number::new("行间距", 3, 0, 32, window, cx),
            message_gap: Number::new("消息间距", 8, 0, 64, window, cx),
            max_messages: Number::new("可见消息数", 6, 1, 100, window, cx),
            max_lines: Number::new("每条最多行数", 4, 1, 12, window, cx),
            history_alpha: Percent::new(95., cx),
            gradient: false,
            radius: Number::new("圆角半径", 16, 0, 64, window, cx),
            border: Percent::new(18., cx),
            shadow: Percent::new(30., cx),
            animate: true,
            duration: Number::new("时长（毫秒）", 320, 0, 2000, window, cx),
            distance: Number::new("移动距离", 10, 0, 128, window, cx),
            idle_hide: false,
            timeout: Number::new("等待时间（秒）", 6, 1, 600, window, cx),
            replay: 0,
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            taskbar: false,
        }
    }

    pub(super) fn view(&mut self, window: &mut Window, cx: &mut Context<Shell>) -> Div {
        let styles = tabs(
            "outputs-style",
            &["原生浮层", "精美浮层"],
            usize::from(self.elegant),
            cx,
            |shell, index, _| {
                let state = shell.outputs.appearance();
                state.elegant = index == 1;
                if !state.elegant && state.tab == 3 {
                    state.tab = 0;
                }
            },
        );
        let labels: &'static [&str] = if self.elegant {
            &["布局", "文字", "配色", "动效"]
        } else {
            &["布局", "文字", "配色"]
        };
        let nav = tabs(
            "outputs-overlay-tabs",
            labels,
            self.tab,
            cx,
            |shell, index, _| shell.outputs.appearance().tab = index,
        );
        let panel = match self.tab {
            0 => self.layout(cx),
            1 => self.typography(cx),
            2 => self.palette(window, cx),
            _ => self.motion(cx),
        };
        card(cx)
            .child(row().child(styles).child(div().flex_1())
                .child(muted(format!("{} × {} · {}", self.width.get(), self.height.get(), ANCHORS[self.anchor])))
                .child(toggle("示例预览", self.preview, cx, |o, v| o.appearance().preview = v)))
            .when(self.preview, |card| card.child(self.sample(cx)))
            .child(row().justify_between().child(nav)
                .child(button("outputs-reset", "恢复默认外观").ghost().icon(I::RotateCcw)
                    .on_click(cx.listener(|_, _, window, cx| {
                        let shell = cx.entity();
                        window.open_alert_dialog(cx, move |dialog, _, _| {
                            let shell = shell.clone();
                            dialog.confirm().centered().title("恢复默认外观？")
                                .description("重置浮层的布局、文字、配色和动效，不更改事件选择和语音设置。")
                                .cancel_text("取消").ok_text("恢复默认")
                                .on_ok(move |_, window, cx| {
                                    shell.update(cx, |shell, cx| {
                                        let old = shell.outputs.appearance();
                                        *old = Self { preview: old.preview, content: old.content, ..Self::new(window, cx) };
                                        cx.notify();
                                    });
                                    true
                                })
                        });
                    }))))
            .child(panel)
    }

    fn layout(&self, cx: &mut Context<Shell>) -> Div {
        let content = tabs(
            "outputs-content",
            &["实时弹幕", "房间状态", "状态与弹幕"],
            self.content,
            cx,
            |shell, index, _| shell.outputs.appearance().content = index,
        );
        let positions = grid(3)
            .gap_1()
            .w(px(200.))
            .children(ANCHORS.into_iter().enumerate().map(|(i, name)| {
                Button::new(("outputs-anchor", i))
                    .label(name)
                    .small()
                    .when(i == self.anchor, |b| b.primary())
                    .on_click(cx.listener(move |shell, _, _, cx| {
                        shell.outputs.appearance().anchor = i;
                        cx.notify();
                    }))
            }));
        let panel = column()
            .child(row().child("显示内容").child(content).child(div().flex_1())
                .child(button("outputs-displays", "选择显示器").icon(I::Monitor)
                    .on_click(cx.listener(|shell, _, window, cx| shell.open_action(Action::ChooseDisplays, window, cx)))))
            .child(row().items_start().gap_5()
                .child(field("屏幕锚点", positions).flex_none())
                .child(grid(2).flex_1().min_w_0().child(self.width.field()).child(self.height.field())
                    .child(self.x.field()).child(self.y.field())))
            .child(grid(4).children(self.padding.iter().map(Number::field)))
            .child(muted("尺寸和间距以逻辑点为单位。靠边时，正偏移向屏幕内移动；居中时，正偏移向右或向下移动。"));
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let panel = panel.when(self.elegant, |panel| {
            panel.child(toggle(
                if cfg!(target_os = "macos") {
                    "在 Dock 中显示"
                } else {
                    "在任务栏中显示"
                },
                self.taskbar,
                cx,
                |o, v| o.appearance().taskbar = v,
            ))
        });
        panel
    }

    fn typography(&self, cx: &mut Context<Shell>) -> Div {
        column()
            .child(
                grid(3)
                    .child(field("字体", Input::new(&self.font).cleanable(true)))
                    .child(self.size.field())
                    .child(self.weight.field()),
            )
            .child(
                row()
                    .gap_5()
                    .child(toggle("斜体", self.italic, cx, |o, v| {
                        o.appearance().italic = v
                    }))
                    .child(toggle("文字描边", self.outline, cx, |o, v| {
                        o.appearance().outline = v
                    })),
            )
            .when(self.elegant, |panel| {
                panel
                    .child(setting(
                        "文字对齐",
                        "",
                        tabs(
                            "outputs-align",
                            &["左对齐", "居中", "右对齐"],
                            self.align,
                            cx,
                            |shell, index, _| shell.outputs.appearance().align = index,
                        ),
                    ))
                    .child(
                        grid(3)
                            .child(self.history_scale.field())
                            .child(self.latest_scale.field())
                            .child(self.history_alpha.field("历史文字不透明度", cx)),
                    )
                    .child(
                        grid(4)
                            .child(self.line_gap.field())
                            .child(self.message_gap.field())
                            .child(self.max_messages.field())
                            .child(self.max_lines.field()),
                    )
            })
    }

    fn palette(&mut self, window: &mut Window, cx: &mut Context<Shell>) -> Div {
        let colors = self.colors.get_or_insert_with(|| {
            self.subscriptions.reserve(PALETTE.len());
            PALETTE.map(|(_, hex)| {
                let state = cx.new(|cx| ColorPickerState::new(window, cx).default_value(rgb(hex)));
                self.subscriptions
                    .push(cx.observe(&state, |_, _, cx| cx.notify()));
                state
            })
        });
        let color = |i: usize| {
            field(
                PALETTE[i].0,
                ColorSelect::new(&colors[i])
                    .accessibility_label(PALETTE[i].0)
                    .w_full(),
            )
        };
        column()
            .child(
                grid(2)
                    .child(self.text_alpha.field("文字不透明度", cx))
                    .child(self.background_alpha.field("背景不透明度", cx)),
            )
            .child(grid(3).children((0..6).map(color)))
            .when(self.elegant, |panel| {
                panel
                    .child(
                        grid(3)
                            .child(self.radius.field())
                            .child(self.border.field("边框不透明度", cx))
                            .child(self.shadow.field("阴影强度", cx)),
                    )
                    .child(toggle("最新文字渐变", self.gradient, cx, |o, v| {
                        o.appearance().gradient = v
                    }))
                    .when(self.gradient, |panel| {
                        panel.child(grid(2).child(color(6)).child(color(7)))
                    })
            })
    }

    fn motion(&self, cx: &Context<Shell>) -> Div {
        column()
            .child(
                row()
                    .justify_between()
                    .child(toggle("新消息动画", self.animate, cx, |o, v| {
                        o.appearance().animate = v
                    }))
                    .child(button("outputs-replay", "重播示例").icon(I::Play).on_click(
                        cx.listener(|shell, _, _, cx| {
                            let state = shell.outputs.appearance();
                            state.preview = true;
                            state.replay = state.replay.wrapping_add(1);
                            cx.notify();
                        }),
                    )),
            )
            .when(self.animate, |panel| {
                panel.child(
                    grid(2)
                        .child(self.duration.field())
                        .child(self.distance.field()),
                )
            })
            .child(toggle(
                "无新消息时自动隐藏",
                self.idle_hide,
                cx,
                |o, v| o.appearance().idle_hide = v,
            ))
            .when(self.idle_hide, |panel| panel.child(self.timeout.field()))
            .child(muted(
                "重播示例可查看入场与自动隐藏效果；离开动效页后，示例保持可见。",
            ))
    }
}
