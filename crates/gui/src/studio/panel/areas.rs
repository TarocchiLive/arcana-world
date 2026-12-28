use crate::{Shell, studio::area_name, ui::*};
use arcana_bridge::Area;
use gpui_kit::{
    assets::IconName as I,
    component::{
        button::{Button, ButtonVariants},
        input::{Input, InputEvent, InputState},
    },
    prelude::*,
    *,
};

pub(super) struct Selected(pub(super) i64);

#[derive(Clone, Copy)]
enum Item {
    Group(usize),
    Area(usize),
}

struct Entry {
    id: i64,
    label: SharedString,
    group: usize,
    recent: bool,
}

pub(super) struct AreaPicker {
    search: Entity<InputState>,
    areas: Vec<Entry>,
    groups: Vec<SharedString>,
    visible: Vec<Item>,
    scroll: UniformListScrollHandle,
    current: Option<i64>,
    group: Option<usize>,
}

impl EventEmitter<Selected> for AreaPicker {}

impl AreaPicker {
    pub(super) fn new(
        areas: Vec<Area>,
        current: Option<i64>,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) -> Entity<Self> {
        let search = input(crate::tr("搜索分区", "Search categories"), window, cx);
        let mut groups: Vec<SharedString> = vec![];
        let areas = areas
            .into_iter()
            .map(|area| {
                let group = groups
                    .iter()
                    .position(|name| name.as_ref() == area.parent)
                    .unwrap_or_else(|| {
                        groups.push(area.parent.clone().into());
                        groups.len() - 1
                    });
                Entry {
                    id: area.id,
                    label: area_name(&area).into(),
                    group,
                    recent: area.recent,
                }
            })
            .collect();
        cx.new(|cx| {
            cx.subscribe(
                &search,
                |picker: &mut Self, input, event: &InputEvent, cx| match event {
                    InputEvent::Change => {
                        picker.group = None;
                        picker.filter(input.read(cx).value().trim());
                        cx.notify();
                    }
                    InputEvent::PressEnter { .. } if picker.visible.len() == 1 => {
                        picker.choose(picker.visible[0], cx);
                    }
                    _ => {}
                },
            )
            .detach();
            let mut picker = Self {
                search,
                areas,
                groups,
                visible: vec![],
                scroll: UniformListScrollHandle::new(),
                current,
                group: None,
            };
            picker.filter("");
            picker
        })
    }

    fn filter(&mut self, query: &str) {
        self.visible.clear();
        let root = self.group.is_none() && query.is_empty();
        for (index, area) in self.areas.iter().enumerate() {
            let matches = if root {
                area.recent || self.groups[area.group].is_empty()
            } else if let Some(group) = self.group {
                group == area.group
            } else {
                area.label
                    .as_bytes()
                    .windows(query.len())
                    .any(|part| part.eq_ignore_ascii_case(query.as_bytes()))
            };
            if matches {
                self.visible.push(Item::Area(index));
            }
        }
        if root {
            self.visible.extend(
                self.groups
                    .iter()
                    .enumerate()
                    .filter_map(|(i, name)| (!name.is_empty()).then_some(Item::Group(i))),
            );
        }
        self.scroll.scroll_to_item_strict(0, ScrollStrategy::Top);
    }

    fn choose(&mut self, item: Item, cx: &mut Context<Self>) {
        match item {
            Item::Group(group) => {
                self.group = Some(group);
                self.filter("");
                cx.notify();
            }
            Item::Area(index) => cx.emit(Selected(self.areas[index].id)),
        }
    }
}

impl Render for AreaPicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let picker = cx.entity();
        let mut body = column().gap_2().w_full().child(
            Input::new(&self.search)
                .aria_label(crate::tr("搜索直播分区", "Search categories"))
                .prefix(icon(I::Search))
                .cleanable(true),
        );
        if self.visible.is_empty() {
            return body.child(muted(if self.areas.is_empty() {
                crate::tr("没有可用分区", "No categories available")
            } else {
                crate::tr("没有匹配的分区", "No matching categories")
            }));
        }
        let current = self.areas.iter().find(|area| Some(area.id) == self.current);
        body = body.child(
            row()
                .when_some(self.group, |el, group| {
                    el.child(
                        button("areas-back", crate::tr("返回", "Back"))
                            .ghost()
                            .on_click(cx.listener(|picker, _, _, cx| {
                                picker.group = None;
                                picker.filter("");
                                cx.notify();
                            })),
                    )
                    .child(heading(self.groups[group].clone()))
                })
                .when_some(current, |el, area| {
                    el.child(muted(tr_format!(
                        "当前分区 · {}",
                        "Current category · {}",
                        area.label
                    )))
                }),
        );
        let root = self.group.is_none() && self.search.read(cx).text() == "";
        body.child(
            uniform_list("areas", self.visible.len(), move |range, _, cx| {
                let state = picker.read(cx);
                range
                    .map(|index| {
                        let item = state.visible[index];
                        let (label, selected) = match item {
                            Item::Group(i) => (format!("{}  ›", state.groups[i]).into(), false),
                            Item::Area(i) => {
                                let area = &state.areas[i];
                                let label = if root && area.recent {
                                    SharedString::from(tr_format!(
                                        "最近使用 · {}",
                                        "Recent · {}",
                                        area.label
                                    ))
                                } else {
                                    area.label.clone()
                                };
                                (label, Some(area.id) == state.current)
                            }
                        };
                        let picker = picker.clone();
                        Button::new(("area", index))
                            .label(label)
                            .w_full()
                            .h(px(38.))
                            .justify_start()
                            .when_else(selected, |b| b.primary(), |b| b.ghost())
                            .on_click(move |_, _, cx| {
                                picker.update(cx, |picker, cx| picker.choose(item, cx))
                            })
                    })
                    .collect()
            })
            .track_scroll(&self.scroll)
            .w_full()
            .h((window.viewport_size().height * 0.5).min(px(390.))),
        )
    }
}
