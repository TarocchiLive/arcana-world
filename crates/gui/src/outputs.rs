mod overlay;
mod voice;

use crate::{Action, Page, Shell, ui::*};
use gpui_kit::{
    assets::IconName as I,
    component::{
        ActiveTheme,
        button::ButtonVariants,
        checkbox::Checkbox,
        input::{InputEvent, InputState, MaskPattern, NumberInput},
        slider::{Slider, SliderState},
        switch::Switch,
    },
    prelude::*,
    *,
};
use overlay::Overlay;
use voice::Voice;

const EVENTS: [&str; 23] = [
    "弹幕",
    "礼物",
    "醒目留言",
    "大航海",
    "进入直播间",
    "关注",
    "点赞",
    "大航海购买通知",
    "大航海房间通知",
    "互动玩法礼物",
    "互动玩法大航海",
    "开播",
    "下播",
    "直播间信息变更",
    "直播被切断",
    "直播警告",
    "用户禁言",
    "开启禁言规则",
    "关闭禁言规则",
    "任命房管",
    "撤销房管",
    "弹幕撤回",
    "醒目留言删除",
];

pub(super) struct Outputs {
    tab: usize,
    overlay_enabled: bool,
    pub(super) displays: std::collections::HashSet<DisplayId>,
    voice_enabled: bool,
    overlay: Option<Overlay>,
    voice: Option<Voice>,
    channel: usize,
    events: [[bool; EVENTS.len()]; 2],
}

impl Outputs {
    pub(super) fn new(_: &mut Window, _: &mut Context<Shell>) -> Self {
        Self {
            tab: 0,
            overlay_enabled: false,
            displays: Default::default(),
            voice_enabled: false,
            overlay: None,
            voice: None,
            channel: 0,
            events: [[true; EVENTS.len()]; 2],
        }
    }

    fn events(&self, cx: &mut Context<Shell>) -> Div {
        let channel = self.channel;
        let selected = &self.events[channel];
        let count = selected.iter().filter(|v| **v).count();
        let all = Checkbox::new("outputs-all-events")
            .label("全选")
            .checked(count == EVENTS.len())
            .indeterminate(count > 0 && count < EVENTS.len())
            .on_change(cx.listener(move |shell, checked: &bool, _, cx| {
                shell.outputs.events[channel].fill(*checked);
                cx.notify();
            }));
        let channels = tabs(
            "outputs-events",
            &["浮层显示", "语音播报"],
            channel,
            cx,
            |shell, index, _| shell.outputs.channel = index,
        );
        let mut panel = card(cx)
            .child(
                row()
                    .child(channels)
                    .child(div().flex_1())
                    .child(badge(format!("已选 {count} / {}", EVENTS.len())))
                    .child(all),
            )
            .child(muted(if count == 0 {
                "未选择事件，此通道不会输出直播间消息。"
            } else {
                "两个通道独立选择，关闭通道不会清除已选事件。"
            }));
        for (label, range) in [
            ("观众互动", 0..11),
            ("直播状态", 11..16),
            ("房间管理", 16..EVENTS.len()),
        ] {
            panel = panel
                .child(heading(label).text_color(cx.theme().primary))
                .child(grid(4).children(range.map(|index| {
                    Checkbox::new(("outputs-event", channel * EVENTS.len() + index))
                        .label(EVENTS[index])
                        .checked(selected[index])
                        .on_change(cx.listener(move |shell, checked: &bool, _, cx| {
                            shell.outputs.events[channel][index] = *checked;
                            cx.notify();
                        }))
                })));
        }
        panel
    }
}

impl Shell {
    pub(super) fn outputs(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let state = &mut self.outputs;
        let nav = tabs(
            "outputs-tabs",
            &["弹幕浮层", "语音播报", "事件选择"],
            state.tab,
            cx,
            |shell, tab, _| {
                let state = &mut shell.outputs;
                if tab == 2 && state.tab != 2 {
                    state.channel = state.tab;
                }
                state.tab = tab;
            },
        );
        let controls = row()
            .child(nav)
            .child(div().flex_1())
            .child(toggle("启用浮层", state.overlay_enabled, cx, |s, v| {
                s.overlay_enabled = v
            }))
            .child(toggle("启用播报", state.voice_enabled, cx, |s, v| {
                s.voice_enabled = v
            }))
            .child(
                button("outputs-guide", "指南")
                    .ghost()
                    .icon(I::BookOpen)
                    .on_click(cx.listener(|shell, _, _, cx| shell.navigate(Page::Guide, cx))),
            );
        // 首次进入对应分类时再创建编辑器，切换分类保留各自的草稿。
        let panel = match state.tab {
            0 => state
                .overlay
                .get_or_insert_with(|| Overlay::new(window, cx))
                .view(&self.artwork, cx),
            1 => state
                .voice
                .get_or_insert_with(|| Voice::new(window, cx))
                .view(window, cx),
            _ => state.events(cx),
        };
        column()
            .w_full()
            .flex_none()
            .child(controls)
            .child(panel)
            .into_any_element()
    }
}

fn grid(cols: u16) -> Div {
    div().grid().grid_cols(cols).gap(px(14.)).w_full()
}

fn toggle(
    label: &'static str,
    checked: bool,
    cx: &Context<Shell>,
    change: impl Fn(&mut Outputs, bool) + 'static,
) -> Switch {
    Switch::new(label)
        .label(label)
        .checked(checked)
        .on_change(cx.listener(move |shell, v: &bool, _, cx| {
            change(&mut shell.outputs, *v);
            cx.notify();
        }))
}

struct Number {
    label: &'static str,
    state: Entity<InputState>,
    value: std::rc::Rc<std::cell::Cell<f32>>,
    _subscription: Subscription,
}

impl Number {
    fn new(
        label: &'static str,
        initial: i32,
        min: i32,
        max: i32,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) -> Self {
        let state = cx.new(|cx| {
            InputState::new(window, cx)
                .mask_pattern(MaskPattern::Number {
                    separator: None,
                    fraction: Some(0),
                })
                .min(min as f64)
                .max(max as f64)
                .default_value(initial.to_string())
        });
        // 输入负号、清空或暂时越界时保留上一个有效值，避免预览跳动。
        let value = std::rc::Rc::new(std::cell::Cell::new(initial as f32));
        let current = value.clone();
        let subscription = cx.subscribe_in(
            &state,
            window,
            move |_, state, event: &InputEvent, window, cx| {
                if !matches!(event, InputEvent::Change | InputEvent::Blur) {
                    return;
                }
                let number = state
                    .read(cx)
                    .text()
                    .as_str()
                    .and_then(|s| s.parse::<i32>().ok());
                if let Some(n) = number.filter(|n| (min..=max).contains(n)) {
                    if current.replace(n as f32) != n as f32 {
                        cx.notify();
                    }
                } else if matches!(event, InputEvent::Blur) {
                    state.update(cx, |s, cx| {
                        s.set_value(current.get().to_string(), window, cx)
                    });
                }
            },
        );
        Self {
            label,
            state,
            value,
            _subscription: subscription,
        }
    }

    fn get(&self) -> f32 {
        self.value.get()
    }

    fn field(&self) -> Div {
        field(
            self.label,
            NumberInput::new(&self.state)
                .accessibility_label(self.label)
                .w_full(),
        )
    }
}

struct Percent {
    state: Entity<SliderState>,
    _subscription: Subscription,
}

impl Percent {
    fn new(initial: f32, cx: &mut Context<Shell>) -> Self {
        let state = cx.new(|_| SliderState::new().default_value(initial));
        let subscription = cx.observe(&state, |_, _, cx| cx.notify());
        Self {
            state,
            _subscription: subscription,
        }
    }

    fn fraction(&self, cx: &App) -> f32 {
        self.state.read(cx).value().start() / 100.
    }

    fn field(&self, label: &'static str, cx: &App) -> Div {
        field(
            label,
            row()
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .px_2()
                        .child(Slider::new(&self.state).accessibility_label(label).w_full()),
                )
                .child(
                    muted(format!("{:.0}%", self.state.read(cx).value().start()))
                        .w(px(42.))
                        .text_right(),
                ),
        )
    }
}
