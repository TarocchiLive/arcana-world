use super::*;
use form::TextKey;
use gpui_kit::component::WindowExt;

const CONTENT: [&str; 3] = ["danmaku", "status", "combined"];
const ALIGN: [&str; 3] = ["left", "center", "right"];

pub(super) fn horizontal_offset() -> &'static str {
    tr("水平偏移（逻辑点）", "Horizontal offset (points)")
}

pub(super) fn vertical_offset() -> &'static str {
    tr("垂直偏移（逻辑点）", "Vertical offset (points)")
}

impl Form {
    pub(super) fn overlay(
        &mut self,
        tab: usize,
        s: &api::Overlay,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) -> Div {
        macro_rules! number {
            ($zh:literal, $en:literal, $key:ident, $min:expr, $max:expr) => {
                self.number(
                    tr($zh, $en),
                    s.$key,
                    ($min, $max, false),
                    window,
                    cx,
                    |s, n| s.$key = n,
                )
            };
        }
        macro_rules! integer {
            ($zh:literal, $en:literal, $key:ident, $min:expr, $max:expr) => {
                self.number(
                    tr($zh, $en),
                    f64::from(s.$key),
                    ($min, $max, true),
                    window,
                    cx,
                    |s, n| s.$key = n as i32,
                )
            };
        }
        macro_rules! switch {
            ($zh:literal, $en:literal, $key:ident) => {
                toggle(
                    stringify!($key),
                    tr($zh, $en),
                    s.$key,
                    false,
                    false,
                    cx,
                    |shell, value, cx| {
                        shell.change_overlay(cx, move |s| s.$key = value);
                    },
                )
            };
        }
        match tab {
            GENERAL => {
                let mut grid = fields(window, false)
                    .child(self.select(
                        ("style", tr("浮层样式", "Overlay style"), false),
                        usize::from(s.elegant),
                        || {
                            choices([
                                tr("原生浮层", "Native overlay"),
                                tr("精美浮层", "Elegant overlay"),
                            ])
                        },
                        window,
                        cx,
                        |shell, index, cx| {
                            shell.change_overlay(cx, move |s| s.elegant = index == 1)
                        },
                    ))
                    .child(self.select(
                        ("content", tr("内容模式", "Content mode"), false),
                        CONTENT.iter().position(|&id| id == s.content).unwrap(),
                        || {
                            choices([
                                tr("实时弹幕", "Live danmaku"),
                                tr("房间状态", "Room status"),
                                tr("状态与弹幕", "Status and danmaku"),
                            ])
                        },
                        window,
                        cx,
                        |shell, index, cx| {
                            shell.change_overlay(cx, move |s| s.content = CONTENT[index].into())
                        },
                    ));
                if s.elegant {
                    grid = grid.child(integer!(
                        "可见消息数（1..100）",
                        "Visible messages (1..100)",
                        max_messages,
                        1.,
                        100.
                    ));
                    #[cfg(target_os = "macos")]
                    {
                        grid = grid.child(switch!("在 Dock 中显示", "Show in Dock", taskbar));
                    }
                    #[cfg(target_os = "windows")]
                    {
                        grid = grid.child(switch!("在任务栏中显示", "Show in taskbar", taskbar));
                    }
                }
                column().child(grid).child(
                    row()
                        .flex_wrap()
                        .child(
                            button("outputs-displays", tr("选择显示器", "Choose displays"))
                                .on_click(cx.listener(|shell, _, _, cx| shell.choose_displays(cx))),
                        )
                        .child(
                            button("outputs-restore", tr("恢复默认值", "Restore defaults"))
                                .ghost()
                                .on_click(
                                    cx.listener(|_, _, window, cx| restore_dialog(window, cx)),
                                ),
                        ),
                )
            }
            POSITION => {
                let grid = fields(window, false)
                    .child(self.select(
                        ("anchor", tr("屏幕锚点", "Screen anchor"), false),
                        s.anchor as usize,
                        || {
                            choices([
                                tr("左上", "Top left"),
                                tr("上方居中", "Top center"),
                                tr("右上", "Top right"),
                                tr("左侧居中", "Center left"),
                                tr("居中", "Center"),
                                tr("右侧居中", "Center right"),
                                tr("左下", "Bottom left"),
                                tr("下方居中", "Bottom center"),
                                tr("右下", "Bottom right"),
                            ])
                        },
                        window,
                        cx,
                        |shell, index, cx| {
                            shell.change_overlay(cx, move |s| s.anchor = index as i32)
                        },
                    ))
                    .child(self.number(
                        horizontal_offset(),
                        s.x,
                        (-32768., 32768., false),
                        window,
                        cx,
                        |s, x| s.x = x,
                    ))
                    .child(self.number(
                        vertical_offset(),
                        s.y,
                        (-32768., 32768., false),
                        window,
                        cx,
                        |s, y| s.y = y,
                    ))
                    .child(number!(
                        "宽度（逻辑点）",
                        "Width (points)",
                        width,
                        1.,
                        32768.
                    ))
                    .child(number!(
                        "高度（逻辑点）",
                        "Height (points)",
                        height,
                        1.,
                        32768.
                    ));
                let mut padding = fields(window, false);
                for (index, label) in [
                    tr("上边距", "Top padding"),
                    tr("右边距", "Right padding"),
                    tr("下边距", "Bottom padding"),
                    tr("左边距", "Left padding"),
                ]
                .into_iter()
                .enumerate()
                {
                    padding = padding.child(self.number(
                        label,
                        s.padding[index],
                        (0., 32768., false),
                        window,
                        cx,
                        move |s, n| s.padding[index] = n,
                    ));
                }
                column()
                    .child(grid)
                    .when(s.elegant, |body| {
                        body.child(
                            row().child(
                                button("unlock-overlay", tr("解锁浮层", "Unlock overlay"))
                                    .disabled(
                                        !s.enabled
                                            || (s.explicit_displays && s.displays.is_empty()),
                                    )
                                    .on_click(cx.listener(|shell, _, _, cx| {
                                        shell.request(Command::UnlockOverlay, cx)
                                    })),
                            ),
                        )
                    })
                    .child(section(tr("内边距", "Padding"), padding))
            }
            TYPOGRAPHY => {
                let font = fields(window, false)
                    .child(self.text(
                        TextKey::Font,
                        tr(
                            "字体（留空使用系统默认）",
                            "Font family (blank: system default)",
                        ),
                        &s.font,
                        window,
                        cx,
                    ))
                    .child(number!(
                        "字号（逻辑点）",
                        "Font size (points)",
                        size,
                        1.,
                        32768.
                    ))
                    .child(integer!(
                        "字重（100–900）",
                        "Font weight (100–900)",
                        weight,
                        100.,
                        900.
                    ))
                    .child(switch!("斜体", "Italic", italic))
                    .child(switch!("文字描边", "Text outline", outline));
                let mut body = column().child(section(tr("字体", "Font"), font));
                if s.elegant {
                    let layout = fields(window, false)
                        .child(self.select(
                            ("align", tr("文字对齐", "Text alignment"), false),
                            ALIGN.iter().position(|&id| id == s.align).unwrap(),
                            || {
                                choices([
                                    tr("左对齐", "Align left"),
                                    tr("居中对齐", "Align center"),
                                    tr("右对齐", "Align right"),
                                ])
                            },
                            window,
                            cx,
                            |shell, index, cx| {
                                shell.change_overlay(cx, move |s| s.align = ALIGN[index].into())
                            },
                        ))
                        .child(number!(
                            "行间距（0..32 逻辑点）",
                            "Line spacing (0..32 points)",
                            line_gap,
                            0.,
                            32.
                        ))
                        .child(number!(
                            "消息间距（0..64 逻辑点）",
                            "Message spacing (0..64 points)",
                            message_gap,
                            0.,
                            64.
                        ))
                        .child(integer!(
                            "单条最多行数（1..12，超出省略）",
                            "Lines per message (1..12, ellipsis)",
                            max_lines,
                            1.,
                            12.
                        ))
                        .child(number!(
                            "历史文字缩放（0.5..1.5）",
                            "History text scale (0.5..1.5)",
                            history_scale,
                            0.5,
                            1.5
                        ))
                        .child(number!(
                            "最新文字缩放（0.5..2）",
                            "Latest text scale (0.5..2)",
                            latest_scale,
                            0.5,
                            2.
                        ));
                    body = body.child(section(tr("排版", "Layout"), layout));
                }
                body
            }
            COLORS => {
                let mut text = fields(window, false);
                for (index, label) in [
                    (0, tr("文字颜色", "Text color")),
                    (2, tr("舰长颜色", "Captain color")),
                    (3, tr("提督颜色", "Admiral color")),
                    (4, tr("总督颜色", "Governor color")),
                    (5, tr("醒目留言颜色", "Super Chat color")),
                ] {
                    text = text.child(self.color(index, label, &s.colors[index], window, cx));
                }
                text = text.child(number!(
                    "文字不透明度（0–1）",
                    "Text opacity (0–1)",
                    text_alpha,
                    0.,
                    1.
                ));
                let mut panel = fields(window, false)
                    .child(self.color(
                        1,
                        tr("背景颜色", "Background color"),
                        &s.colors[1],
                        window,
                        cx,
                    ))
                    .child(number!(
                        "背景不透明度（0–1）",
                        "Background opacity (0–1)",
                        background_alpha,
                        0.,
                        1.
                    ));
                if s.elegant {
                    text = text
                        .child(number!(
                            "历史文字不透明度倍率（0..1）",
                            "History opacity multiplier (0..1)",
                            history_alpha,
                            0.,
                            1.
                        ))
                        .child(switch!("最新文字渐变", "Latest text gradient", gradient));
                    // 面板边框和解锁标记也使用渐变色，关闭文字渐变后仍需可编辑。
                    for (index, label) in [
                        (6, tr("渐变起始色（#RRGGBB）", "Gradient start (#RRGGBB)")),
                        (7, tr("渐变结束色（#RRGGBB）", "Gradient end (#RRGGBB)")),
                    ] {
                        text = text.child(self.color(index, label, &s.colors[index], window, cx));
                    }
                    panel = panel
                        .child(number!(
                            "圆角半径（0..64 逻辑点）",
                            "Corner radius (0..64 points)",
                            radius,
                            0.,
                            64.
                        ))
                        .child(number!(
                            "阴影强度（0..1）",
                            "Shadow strength (0..1)",
                            shadow,
                            0.,
                            1.
                        ))
                        .child(number!(
                            "边框不透明度（0..1）",
                            "Border opacity (0..1)",
                            border,
                            0.,
                            1.
                        ));
                }
                column()
                    .child(section(tr("文字颜色", "Text colors"), text))
                    .child(section(tr("面板", "Panel"), panel))
            }
            MOTION => {
                let mut expiry = fields(window, false).child(switch!(
                    "弹幕逐条渐隐",
                    "Fade out each message",
                    message_expiry_enabled
                ));
                if s.message_expiry_enabled {
                    expiry = expiry.child(integer!(
                        "单条显示时长（1..600 秒）",
                        "Message lifetime (1..600 seconds)",
                        message_lifetime_seconds,
                        1.,
                        600.
                    ));
                }
                let mut body = column().child(expiry);
                if s.elegant {
                    let border = cx.theme().border;
                    let divided = || {
                        fields(window, false)
                            .pt(px(18.))
                            .border_t_1()
                            .border_color(border)
                    };
                    let (mut animation, mut hiding) = (divided(), divided());
                    animation =
                        animation.child(switch!("新消息动画", "Animate new messages", animate));
                    if s.animate {
                        animation = animation
                            .child(integer!(
                                "动画时长（0..2000 毫秒）",
                                "Animation duration (0..2000 ms)",
                                duration,
                                0.,
                                2000.
                            ))
                            .child(number!(
                                "动画距离（0..128 逻辑点）",
                                "Animation distance (0..128 points)",
                                distance,
                                0.,
                                128.
                            ));
                    }
                    hiding = hiding.child(switch!(
                        "无新消息时自动隐藏",
                        "Hide when no new messages",
                        idle_hide
                    ));
                    if s.idle_hide {
                        hiding = hiding.child(integer!(
                            "自动隐藏等待（1..600 秒）",
                            "Hide after (1..600 seconds)",
                            timeout,
                            1.,
                            600.
                        ));
                    }
                    body = body.child(animation).child(hiding);
                }
                body
            }
            _ => unreachable!(),
        }
    }
}

fn choices<const N: usize>(labels: [&'static str; N]) -> Vec<(SharedString, SharedString)> {
    labels
        .into_iter()
        .map(|label| (SharedString::default(), label.into()))
        .collect()
}

fn restore_dialog(window: &mut Window, cx: &mut Context<Shell>) {
    let shell = cx.entity();
    window.open_alert_dialog(cx, move |dialog, _, _| {
        let shell = shell.clone();
        dialog
            .confirm()
            .entrance(gpui_kit::component::dialog::DialogEntrance::Fade)
            .centered()
            .title(tr(
                "恢复浮层默认外观？",
                "Restore the overlay's default appearance?",
            ))
            .description(tr(
                "位置、尺寸、显示器、字体等外观设置将被重置。",
                "Position, size, displays, font, and other appearance settings will be reset.",
            ))
            .cancel_text(tr("取消", "Cancel"))
            .ok_text(tr("恢复默认值", "Restore defaults"))
            .on_ok(move |_, _, cx| {
                shell.update(cx, |shell, cx| {
                    let mut defaults = shell.outputs.data.default_overlay.clone().unwrap();
                    shell.outputs.refresh_controls = true;
                    shell.change_overlay(cx, move |s| {
                        defaults.enabled = s.enabled;
                        defaults.content = std::mem::take(&mut s.content);
                        defaults.elegant = s.elegant;
                        if !s.elegant {
                            // 原生浮层未显示的精美浮层设置保持原样。
                            defaults.align = std::mem::take(&mut s.align);
                            defaults.history_scale = s.history_scale;
                            defaults.latest_scale = s.latest_scale;
                            defaults.line_gap = s.line_gap;
                            defaults.message_gap = s.message_gap;
                            defaults.max_messages = s.max_messages;
                            defaults.max_lines = s.max_lines;
                            defaults.history_alpha = s.history_alpha;
                            defaults.gradient = s.gradient;
                            defaults.colors[6..].clone_from_slice(&s.colors[6..]);
                            defaults.radius = s.radius;
                            defaults.border = s.border;
                            defaults.shadow = s.shadow;
                            defaults.animate = s.animate;
                            defaults.duration = s.duration;
                            defaults.distance = s.distance;
                            defaults.idle_hide = s.idle_hide;
                            defaults.timeout = s.timeout;
                            defaults.taskbar = s.taskbar;
                        }
                        *s = defaults;
                    });
                });
                true
            })
    });
}
