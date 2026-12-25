use super::*;
use gpui_kit::component::Colorize;
use std::time::Duration;

// 色号对应配色面板。预览只使用样例，不读取直播间内容。
const STATUS: (&str, usize) = ("Arcana World  ·  房间状态示例", 0);
const MESSAGES: [(&str, usize); 5] = [
    ("舰长  ·  晚上好！", 2),
    ("提督  ·  直播加油！", 3),
    ("总督  ·  感谢陪伴！", 4),
    ("醒目留言  ·  祝今天直播顺利！", 5),
    ("观众：欢迎来到直播间，一起看看今天的精彩内容吧！", 0),
];

fn offset(anchor: usize, room: f32, delta: f32) -> f32 {
    let room = room.max(0.);
    match anchor {
        0 => delta,
        1 => room / 2. + delta,
        _ => room - delta,
    }
    .clamp(0., room)
}

impl Overlay {
    fn color(&self, index: usize, cx: &App) -> Hsla {
        self.colors[index]
            .read(cx)
            .displayed_color()
            .unwrap_or_else(|| rgb(PALETTE[index].1).into())
    }

    pub(super) fn sample(&self, artwork: &Arc<Image>, cx: &App) -> Div {
        let width = self.width.get();
        let height = self.height.get();
        let anchor = self.anchor;
        let (x, y) = (self.x.get(), self.y.get());
        let panel = self.panel(cx);
        let hide = self.tab == 3 && self.idle_hide && !cx.reduce_motion();
        let wait = self.timeout.get() as u64;
        let replay = self.replay;
        div()
            .relative()
            .w_full()
            .h(px(228.))
            .flex_none()
            .rounded(px(10.))
            .overflow_hidden()
            .bg(linear_gradient(
                115.,
                linear_color_stop(rgb(0x292945), 0.),
                linear_color_stop(rgb(0x7466a1), 1.),
            ))
            .child(
                img(artwork.clone())
                    .absolute()
                    .w(px(324.))
                    .h(px(459.))
                    .right(px(8.))
                    .top(px(-36.))
                    .opacity(0.78),
            )
            .child(
                div().absolute().inset_0().p(px(12.)).child(
                    canvas(
                        move |bounds, window, cx| {
                            // 按预览区的实际尺寸约束坐标，避免窗口缩放后浮层移出画面。
                            let left = offset(anchor % 3, f32::from(bounds.size.width) - width, x);
                            let top = offset(anchor / 3, f32::from(bounds.size.height) - height, y);
                            let panel = panel
                                .w(px(width).min(bounds.size.width))
                                .h(px(height).min(bounds.size.height));
                            let mut panel = if hide {
                                // 等待期间只安排一次唤醒，无需持续重绘。
                                panel
                                    .with_animations(
                                        ("outputs-idle", replay),
                                        vec![
                                            Animation::new(Duration::from_secs(wait)).with_steps(1),
                                            Animation::new(Duration::from_millis(250)),
                                        ],
                                        |panel, phase, t| {
                                            if phase == 0 {
                                                panel
                                            } else {
                                                panel.opacity(1. - t)
                                            }
                                        },
                                    )
                                    .into_any_element()
                            } else {
                                panel.into_any_element()
                            };
                            panel.prepaint_as_root(
                                bounds.origin + point(px(left), px(top)),
                                bounds.size.into(),
                                window,
                                cx,
                            );
                            panel
                        },
                        |_, mut panel, window, cx| panel.paint(window, cx),
                    )
                    .size_full(),
                ),
            )
            .child(div().absolute().top_2().right_2().child(badge("本地示例")))
    }

    fn panel(&self, cx: &App) -> Div {
        let [top, right, bottom, left] = self.padding.each_ref().map(Number::get);
        let mut panel = div().relative().overflow_hidden().bg(self
            .color(1, cx)
            .opacity(self.background_alpha.fraction(cx)));
        if self.elegant {
            panel = panel
                .rounded(px(self.radius.get()))
                .border_1()
                .border_color(rgb(0xffffff).alpha(self.border.fraction(cx)))
                .shadow(vec![
                    BoxShadow::new(
                        px(0.),
                        px(4.),
                        rgb(0x0c081c).alpha(self.shadow.fraction(cx)).into(),
                    )
                    .blur_radius(px(16.)),
                ]);
        }
        let family = self.font.read(cx).value();
        let mut lines = column()
            .absolute()
            .top(px(top))
            .right(px(right))
            .bottom(px(bottom))
            .left(px(left))
            .overflow_hidden()
            .gap(px(if self.elegant {
                self.message_gap.get()
            } else {
                4.
            }))
            .font_weight(FontWeight(self.weight.get()))
            .when(!family.trim().is_empty(), |lines| lines.font_family(family))
            .when(self.italic, |lines| lines.italic())
            .text_align(match (self.elegant, self.align) {
                (true, 1) => TextAlign::Center,
                (true, 2) => TextAlign::Right,
                _ => TextAlign::Left,
            });
        if self.content != 0 {
            lines = lines.child(self.message(STATUS, self.content == 1, cx));
        }
        if self.content != 1 {
            let first = if self.tab == 3 {
                MESSAGES.len() - 1
            } else if self.elegant {
                MESSAGES
                    .len()
                    .saturating_sub(self.max_messages.get() as usize)
            } else {
                0
            };
            for (index, sample) in MESSAGES.into_iter().enumerate().skip(first) {
                lines = lines.child(self.message(sample, index + 1 == MESSAGES.len(), cx));
            }
        }
        panel.child(lines)
    }

    fn message(&self, (text, role): (&'static str, usize), latest: bool, cx: &App) -> AnyElement {
        let mut size = self.size.get();
        let mut alpha = self.text_alpha.fraction(cx);
        if self.elegant {
            size *= if latest {
                self.latest_scale.get()
            } else {
                self.history_scale.get()
            } / 100.;
            if !latest {
                alpha *= self.history_alpha.fraction(cx);
            }
        }
        // 字号大于预览区时仅裁剪样例，不影响输入值。
        let size = size.clamp(1., 228.);
        let gap = if self.elegant {
            self.line_gap.get()
        } else {
            2.
        };
        let color = self.color(role, cx);
        let mut line = div()
            .relative()
            .flex_none()
            .w_full()
            .line_height(px(size * 1.25 + gap))
            .text_size(px(size))
            .text_color(color)
            .when(self.elegant, |line| {
                line.line_clamp(self.max_lines.get() as usize)
            });
        if self.outline {
            // 四向偏移复用相同的换行和字体，实现细描边。
            for (dx, dy) in [(-1., 0.), (1., 0.), (0., -1.), (0., 1.)] {
                line = line.child(
                    div()
                        .absolute()
                        .left(px(dx))
                        .top(px(dy))
                        .w_full()
                        .text_color(rgb(0x12101d).alpha(color.a * 0.65))
                        .child(text),
                );
            }
        }
        line =
            if self.elegant && latest && self.gradient {
                let (start, end) = (self.color(6, cx), self.color(7, cx));
                let last = (text.chars().count() - 1) as f32;
                line.child(StyledText::new(text).with_highlights(
                    text.char_indices().enumerate().map(|(i, (at, c))| {
                        (
                            at..at + c.len_utf8(),
                            HighlightStyle {
                                color: Some(start.mix(end, i as f32 / last)),
                                ..Default::default()
                            },
                        )
                    }),
                ))
            } else {
                line.child(text)
            };
        if self.tab == 3 && latest && self.animate && self.duration.get() > 0. {
            let distance = self.distance.get();
            let duration = Duration::from_millis(self.duration.get() as u64);
            return line
                .with_animation(
                    ("outputs-enter", self.replay),
                    Animation::new(duration),
                    move |line, t| line.top(px(distance * (1. - t))).opacity(alpha * t),
                )
                .into_any_element();
        }
        line.opacity(alpha).into_any_element()
    }
}
