use super::*;
use gpui_kit::component::{
    IndexPath, Sizable,
    color_picker::{ColorPickerState, ColorSelect},
    input::{Input, InputContentType, InputEvent, InputState, MaskPattern, NumberInput},
    select::{SearchableVec, Select, SelectEvent, SelectItem, SelectState},
    slider::{Slider, SliderEvent, SliderState},
};
use std::{cell::Cell, collections::HashMap, rc::Rc};

// 只为当前分类创建编辑器。单项回执更新已保存值，不替换仍在编辑的其他输入框。
#[derive(Default)]
pub(super) struct Form {
    selects: HashMap<&'static str, Dropdown>,
    numbers: HashMap<&'static str, Number>,
    colors: HashMap<usize, Control<ColorPickerState>>,
    volume: Option<Control<SliderState>>,
    texts: HashMap<TextKey, Control<InputState>>,
    saving: Option<(TextKey, SharedString)>,
}

type Dropdown = Control<SelectState<SearchableVec<Choice>>>;

struct Control<T> {
    state: Entity<T>,
    _subscription: Subscription,
}

struct Number {
    input: Control<InputState>,
    committed: Rc<Cell<f64>>,
}

// 下拉框使用原列表的索引，搜索过滤后的行号不能作为配置值。
#[derive(Clone)]
struct Choice {
    index: usize,
    title: SharedString,
    id: SharedString,
}

impl SelectItem for Choice {
    type Value = usize;
    fn title(&self) -> SharedString {
        self.title.clone()
    }
    fn value(&self) -> &usize {
        &self.index
    }
    fn matches(&self, query: &str) -> bool {
        // 音色和语言名使用中文及 ASCII 标识；普通搜索无需为每个候选分配三个字符串。
        if query.is_empty() {
            return true;
        }
        if !query.is_ascii() {
            let query = query.to_lowercase();
            return self.title.to_lowercase().contains(&query)
                || self.id.to_lowercase().contains(&query);
        }
        [&self.title, &self.id].into_iter().any(|value| {
            value
                .as_bytes()
                .windows(query.len())
                .any(|part| part.eq_ignore_ascii_case(query.as_bytes()))
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum TextKey {
    Font,
    Param(usize),
    Secret,
}

impl TextKey {
    fn value(self, data: &api::Outputs) -> &str {
        match self {
            Self::Font => &data.overlay.as_ref().unwrap().font,
            Self::Param(index) => &voice::current(data.voice.as_ref().unwrap()).fields[index].value,
            Self::Secret => "",
        }
    }

    fn submit(self, shell: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) {
        let state = &shell.outputs.form.texts[&self].state;
        let value = state.read(cx).value();
        if value.as_ref() == self.value(&shell.outputs.data) {
            return;
        }
        let mut req = Request {
            action: Action::SaveOutputs as i32,
            ..Default::default()
        };
        if self == Self::Secret {
            let key = value.trim();
            if key.is_empty() {
                shell.notice(
                    tr(
                        "密钥不能为空。请使用清空按钮删除密钥。",
                        "Enter a key, or use Clear to delete it.",
                    ),
                    cx,
                );
                return;
            }
            req.action = Action::SaveVoiceKey as i32;
            req.provider = shell.outputs.data.voice.as_ref().unwrap().provider.clone();
            req.secret = key.to_owned();
        } else {
            let mut data = shell.outputs.draft();
            match self {
                Self::Font => data.overlay.as_mut().unwrap().font = value.to_string(),
                Self::Param(index) => {
                    let provider = voice::current(shell.outputs.data.voice.as_ref().unwrap());
                    voice::set_param(
                        &mut data,
                        provider.id.clone(),
                        provider.fields[index].id.clone(),
                        value.to_string(),
                    );
                }
                Self::Secret => unreachable!(),
            }
            req.outputs = Some(data);
        }
        if shell.submit(req, cx) {
            if self == Self::Secret {
                // 密钥仅存在于输入框和单次请求中，不把它存入待确认的普通文本。
                self.restore(shell, window, cx);
            } else {
                shell.outputs.form.saving = Some((self, value));
            }
        }
    }

    fn restore(self, shell: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) {
        let form = &shell.outputs.form;
        let saved = self.value(&shell.outputs.data);
        form.texts[&self]
            .state
            .update(cx, |s, cx| s.set_value(saved.to_owned(), window, cx));
        cx.notify();
    }
}

impl Form {
    // 离页后只保留普通文本草稿。选项、调色板和数值控件可从已保存的状态重建。
    pub(super) fn leave(&mut self) {
        self.texts.remove(&TextKey::Secret);
        self.clear_controls();
    }

    pub(super) fn forget_provider(&mut self) {
        self.texts.retain(|key, _| *key == TextKey::Font);
        self.selects.remove("backend");
        self.selects.remove("voice");
    }

    pub(super) fn refresh_offsets(&mut self, saved: &api::Overlay) {
        for (label, value) in [
            (overlay::horizontal_offset(), saved.x),
            (overlay::vertical_offset(), saved.y),
        ] {
            if self
                .numbers
                .get(label)
                .is_some_and(|field| field.committed.get() != value)
            {
                self.numbers.remove(label);
            }
        }
    }

    pub(super) fn revert_controls(&mut self) {
        self.saving = None;
        self.clear_controls();
    }

    fn clear_controls(&mut self) {
        self.selects.clear();
        self.numbers.clear();
        self.colors.clear();
        self.volume = None;
    }

    pub(super) fn accept_text(
        &mut self,
        previous: &api::Outputs,
        fresh: &api::Outputs,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) {
        let sent = self.saving.take();
        for (&key, editor) in &self.texts {
            if key == TextKey::Secret {
                continue;
            }
            let old = key.value(previous);
            let saved = key.value(fresh);
            let submitted = sent.as_ref().filter(|(field, _)| *field == key);
            if old == saved && submitted.is_none() {
                continue;
            }
            // 保存时切出又切回的控件可能仍显示旧值；等待期间的新输入则不能被回执覆盖。
            let shown = editor.state.read(cx).value();
            if shown.as_str() != saved
                && (shown.as_str() == old || submitted.is_some_and(|(_, value)| *value == shown))
            {
                editor
                    .state
                    .update(cx, |s, cx| s.set_value(saved.to_owned(), window, cx));
            }
        }
    }

    pub(super) fn text(
        &mut self,
        key: TextKey,
        label: &str,
        initial: &str,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) -> Div {
        let secret = key == TextKey::Secret;
        let control = self.texts.entry(key).or_insert_with(|| {
            let state = cx.new(|cx| {
                let input = InputState::new(window, cx).default_value(initial.to_owned());
                match key {
                    TextKey::Font => input.validate(|s, _| s.len() <= 256 && !s.contains('\0')),
                    TextKey::Secret => input
                        .masked(true)
                        .placeholder(tr("输入新值以替换", "Enter a new value to replace")),
                    TextKey::Param(_) => input,
                }
            });
            let subscription = cx.subscribe_in(
                &state,
                window,
                move |shell, _, event: &InputEvent, window, cx| match event {
                    InputEvent::Change => cx.notify(),
                    InputEvent::PressEnter { .. } => key.submit(shell, window, cx),
                    _ => {}
                },
            );
            Control {
                state,
                _subscription: subscription,
            }
        });
        let input = &control.state;
        let dirty = input.read(cx).text() != initial;
        let line = row()
            .gap(px(6.))
            .min_w_0()
            .child(
                div().flex_1().min_w_0().child(
                    Input::new(input)
                        .aria_label(label.to_owned())
                        .h(px(36.))
                        .w_full()
                        .when(secret, |input| {
                            input.content_type(InputContentType::Password)
                        })
                        .when(dirty, |input| {
                            input.border_color(cx.theme().primary).bg(accent_soft(cx))
                        }),
                ),
            )
            .when(dirty, |line| {
                line.child(
                    Button::new(("output-undo", input.entity_id()))
                        .label(tr("撤销", "Undo"))
                        .ghost()
                        .small()
                        .on_click(cx.listener(move |shell, _, window, cx| {
                            key.restore(shell, window, cx);
                            shell.outputs.form.texts[&key]
                                .state
                                .update(cx, |input, cx| input.focus(window, cx));
                        })),
                )
                .child(
                    Button::new(("output-save", input.entity_id()))
                        .label(tr("保存", "Save"))
                        .primary()
                        .small()
                        .on_click(
                            cx.listener(move |shell, _, window, cx| key.submit(shell, window, cx)),
                        ),
                )
            })
            .when(secret, |line| {
                line.child(
                    Button::new("outputs-key-clear")
                        .label(tr("清空", "Clear"))
                        .ghost()
                        .small()
                        .on_click(cx.listener(move |shell, _, window, cx| {
                            key.restore(shell, window, cx);
                            voice::clear_key(shell, window, cx);
                        })),
                )
            })
            .capture_key_down(cx.listener(move |shell, event: &KeyDownEvent, window, cx| {
                if dirty && event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    key.restore(shell, window, cx);
                }
            }));
        labeled(label, line)
    }

    pub(super) fn select(
        &mut self,
        (id, label, searchable): (&'static str, &str, bool),
        selected: usize,
        options: impl FnOnce() -> Vec<(SharedString, SharedString)>,
        window: &mut Window,
        cx: &mut Context<Shell>,
        change: impl Fn(&mut Shell, usize, &mut Context<Shell>) + 'static,
    ) -> Div {
        let control = self.selects.entry(id).or_insert_with(|| {
            let choices = options()
                .into_iter()
                .enumerate()
                .map(|(index, (id, title))| Choice { index, title, id })
                .collect::<Vec<_>>();
            let state = cx.new(|cx| {
                SelectState::new(
                    SearchableVec::new(choices),
                    Some(IndexPath::new(selected)),
                    window,
                    cx,
                )
                .searchable(searchable)
            });
            let subscription = cx.subscribe(
                &state,
                move |shell, _, event: &SelectEvent<SearchableVec<Choice>>, cx| {
                    if let SelectEvent::Confirm(Some(index)) = event {
                        change(shell, *index, cx);
                    }
                },
            );
            Control {
                state,
                _subscription: subscription,
            }
        });
        labeled(
            label,
            Select::new(&control.state)
                .w_full()
                .h(px(36.))
                .accessibility_label(SharedString::new(label))
                .search_placeholder(tr(
                    "按音色名、语言或 ID 搜索",
                    "Search by name, language or ID",
                )),
        )
    }

    pub(super) fn number(
        &mut self,
        label: &'static str,
        initial: f64,
        (min, max, integer): (f64, f64, bool),
        window: &mut Window,
        cx: &mut Context<Shell>,
        change: impl Fn(&mut api::Overlay, f64) + Copy + 'static,
    ) -> Div {
        let number = self.numbers.entry(label).or_insert_with(|| {
            let committed = Rc::new(Cell::new(initial));
            let current = committed.clone();
            let state = cx.new(|cx| {
                InputState::new(window, cx)
                    .mask_pattern(MaskPattern::Number {
                        separator: None,
                        fraction: integer.then_some(0),
                    })
                    .min(min)
                    .max(max)
                    .step(if max <= 2. { 0.01 } else { 1. })
                    .default_value(initial.to_string())
            });
            let subscription = cx.subscribe_in(
                &state,
                window,
                move |shell, state, event: &InputEvent, window, cx| {
                    if !matches!(event, InputEvent::Blur | InputEvent::PressEnter { .. }) {
                        return;
                    }
                    let value = state.read(cx).value().parse::<f64>().ok();
                    if let Some(n) =
                        value.filter(|n| (min..=max).contains(n) && (!integer || n.fract() == 0.))
                    {
                        if current.replace(n) != n {
                            shell.change_overlay(cx, move |overlay| change(overlay, n));
                        }
                    } else {
                        state.update(cx, |s, cx| {
                            s.set_value(current.get().to_string(), window, cx)
                        });
                    }
                },
            );
            Number {
                input: Control {
                    state,
                    _subscription: subscription,
                },
                committed,
            }
        });
        let state = number.input.state.clone();
        let last = number.committed.clone();
        field(
            label,
            NumberInput::new(&state)
                .accessibility_label(label)
                .stepper(false)
                .w_full()
                .h(px(36.)),
        )
        .capture_key_down(move |event, window, cx| {
            if event.keystroke.key == "escape" {
                cx.stop_propagation();
                state.update(cx, |s, cx| s.set_value(last.get().to_string(), window, cx));
            }
        })
    }

    pub(super) fn color(
        &mut self,
        index: usize,
        label: &'static str,
        value: &str,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) -> Div {
        let control = self.colors.entry(index).or_insert_with(|| {
            let state = cx.new(|cx| {
                ColorPickerState::new(window, cx).default_value(Rgba::try_from(value).unwrap())
            });
            // 调色板点击和十六进制回车会直接关闭菜单；拖动色条时等菜单关闭再保存。
            let mut open = false;
            let subscription = cx.observe(&state, move |shell, picker, cx| {
                let picker = picker.read(cx);
                if !std::mem::replace(&mut open, picker.is_open()) || open {
                    return;
                }
                let Some(color) = picker.value() else { return };
                let color = Rgba::from(color);
                let [r, g, b] = [color.r, color.g, color.b].map(|c| (c * 255.).round() as u8);
                let hex = format!("#{r:02X}{g:02X}{b:02X}");
                if shell.outputs.data.overlay.as_ref().unwrap().colors[index] != hex {
                    shell.change_overlay(cx, move |s| s.colors[index] = hex);
                }
            });
            Control {
                state,
                _subscription: subscription,
            }
        });
        field(
            label,
            ColorSelect::new(&control.state)
                .accessibility_label(label)
                .h(px(36.))
                .w_full(),
        )
    }

    pub(super) fn volume(&mut self, volume: i32, cx: &mut Context<Shell>) -> Div {
        let control = self.volume.get_or_insert_with(|| {
            let state = cx.new(|_| SliderState::new().step(1.).default_value(volume as f32));
            let subscription = cx.subscribe(&state, |shell, _, event: &SliderEvent, cx| {
                if let SliderEvent::Release(value) = event {
                    let volume = value.start().round() as i32;
                    shell.change_outputs(cx, move |data| {
                        data.voice.as_mut().unwrap().volume = volume
                    });
                }
                cx.notify();
            });
            Control {
                state,
                _subscription: subscription,
            }
        });
        let label = tr("TTS 音量（0–100）", "TTS volume (0–100)");
        field(
            label,
            row()
                .h(px(24.))
                .child(
                    div().min_w_0().flex_1().px_1().child(
                        Slider::new(&control.state)
                            .accessibility_label(label)
                            .w_full(),
                    ),
                )
                .child(muted(format!("{:.0}", control.state.read(cx).value().start())).w(px(24.))),
        )
    }
}

fn labeled(label: &str, control: impl IntoElement) -> Div {
    column()
        .gap(px(6.))
        .min_w_0()
        .child(
            div()
                .text_size(px(13.))
                .font_weight(FontWeight::MEDIUM)
                .child(SharedString::new(label)),
        )
        .child(control)
}
