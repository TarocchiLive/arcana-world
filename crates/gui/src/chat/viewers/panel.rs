use super::*;

// 每组依次是入口标题、查看、添加、名单标题、确认添加、确认移除。
fn labels(group: ViewerGroup) -> [&'static str; 6] {
    match group {
        Admins => [
            crate::tr("房管", "Moderators"),
            crate::tr("查看房管列表", "View moderators"),
            crate::tr("任命指定用户为房管", "Appoint a moderator"),
            crate::tr("房管列表 · 选择取消任命", "Moderators · Choose to remove"),
            crate::tr("设为房管", "Set as moderator"),
            crate::tr("取消房管", "Remove moderator"),
        ],
        Blocks => [
            crate::tr("黑名单", "Blacklist"),
            crate::tr("查看黑名单", "View blacklist"),
            crate::tr("拉黑指定用户", "Block a user"),
            crate::tr("直播间黑名单 · 选择移除", "Blacklist · Choose to remove"),
            crate::tr("加入黑名单", "Add to blacklist"),
            crate::tr("移出黑名单", "Remove from blacklist"),
        ],
        Mutes => [
            crate::tr("禁言", "Mute"),
            crate::tr("查看禁言名单", "View muted users"),
            crate::tr("禁言指定用户", "Mute a user"),
            crate::tr("禁言名单 · 选择解除禁言", "Muted users · Choose to unmute"),
            crate::tr("禁言", "Mute"),
            crate::tr("解除禁言", "Unmute"),
        ],
        Audience | Fleet => unreachable!(),
    }
}

impl Viewers {
    fn action_label(&self) -> &'static str {
        labels(self.group)[if self.remove { 5 } else { 4 }]
    }

    fn title(&self) -> SharedString {
        match self.step {
            Step::Members if self.group == Audience => crate::tr("观众列表", "Viewers"),
            Step::Members => crate::tr("大航海", "Fleet"),
            Step::Profile => self.target.name.as_str(),
            Step::Management => labels(self.group)[0],
            Step::Search => labels(self.group)[2],
            Step::List => labels(self.group)[3],
            Step::Duration => crate::tr("选择禁言时长", "Choose mute duration"),
            Step::Hours => crate::tr(
                "禁言小时数（正整数）",
                "Mute duration in hours (whole numbers only)",
            ),
            Step::Confirm => self.action_label(),
        }
        .to_owned()
        .into()
    }

    fn choice(&self, label: &'static str) -> Button {
        button(label, label)
            .w_full()
            .h(px(40.))
            .justify_start()
            .disabled(self.busy.is_some())
    }

    fn management(&self, cx: &Context<Self>) -> Div {
        let options = labels(self.group);
        column()
            .gap_2()
            .child(
                self.choice(options[1])
                    .on_click(cx.listener(|view, _, window, cx| {
                        view.list = None;
                        view.scroll.scroll_to_item_strict(0, ScrollStrategy::Top);
                        view.goto(Step::List, window, cx);
                        view.load(cx);
                    })),
            )
            .child(
                self.choice(options[2])
                    .on_click(cx.listener(|view, _, window, cx| {
                        view.goto(Step::Search, window, cx);
                    })),
            )
    }

    fn duration(&self, cx: &Context<Self>) -> Div {
        column()
            .gap_2()
            .child(selectable_detail(format!(
                "{} · UID {}",
                self.target.name, self.target.uid
            )))
            .child(
                self.choice(crate::tr("自定义小时数", "Custom hours"))
                    .on_click(cx.listener(|view, _, window, cx| {
                        view.goto(Step::Hours, window, cx);
                    })),
            )
            .child(
                self.choice(crate::tr("永久禁言", "Mute permanently"))
                    .on_click(cx.listener(|view, _, window, cx| {
                        view.hours = -1;
                        view.goto(Step::Confirm, window, cx);
                    })),
            )
    }

    fn identity(&self, profile: bool, cx: &App) -> Div {
        let mut info = column()
            .flex_1()
            .min_w_0()
            .gap_1()
            .child(
                selectable(self.target.name.clone())
                    .text_size(px(15.))
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .child(selectable_detail(format!("UID {}", self.target.uid)));
        if profile {
            info = info.child(muted(if self.target.medal.is_empty() {
                crate::tr("粉丝牌：—", "Fan medal: —").to_owned()
            } else {
                self.target.medal.clone()
            }));
        } else {
            info = info.child(selectable_detail(tr_format!(
                "直播间：{}",
                "Room: {}",
                self.room_id
            )));
        }
        row()
            .gap_4()
            .child(
                div()
                    .size(px(76.))
                    .flex_none()
                    .rounded_full()
                    .bg(surface2(cx))
                    .flex()
                    .items_center()
                    .justify_center()
                    .when_some(self.avatar.as_ref(), |el, avatar| {
                        el.child(
                            img(avatar.clone())
                                .size_full()
                                .rounded_full()
                                .object_fit(ObjectFit::Cover),
                        )
                    })
                    .when(self.avatar.is_none(), |el| {
                        el.child(heading(
                            self.target.name.chars().next().unwrap_or('?').to_string(),
                        ))
                    }),
            )
            .child(info)
            .when(profile, |el| {
                let uid = self.target.uid;
                el.child(
                    button("chat-open-home", crate::tr("打开主页", "Open homepage"))
                        .ghost()
                        .text_color(cx.theme().primary)
                        .on_click(move |_, _, cx| {
                            cx.open_url(&format!("https://space.bilibili.com/{uid}"))
                        }),
                )
            })
    }

    fn profile(&self, cx: &Context<Self>) -> Div {
        column()
            .child(self.identity(true, cx))
            .child(
                row()
                    .flex_wrap()
                    .gap_2()
                    .children([Mutes, Blocks, Admins].into_iter().map(|group| {
                        let label = labels(group)[4];
                        button(label, label).disabled(self.busy.is_some()).on_click(
                            cx.listener(move |view, _, window, cx| {
                                view.begin_add(group, window, cx)
                            }),
                        )
                    })),
            )
    }

    fn confirmation(&self, cx: &Context<Self>) -> Div {
        column().gap_3().child(self.identity(false, cx))
            .when(!self.remove && self.group == Blocks, |el| {
                el.child(div().text_color(cx.theme().danger)
                    .child(crate::tr("拉黑将解除与该用户的关系，并限制发言、投喂等互动。", "Blocking ends your relationship with this user and restricts chat, gifts and other interactions.")))
            })
            .when(!self.remove && self.group == Mutes, |el| {
                el.child(if self.hours == -1 { crate::tr("永久禁言", "Mute permanently").to_owned() } else { tr_format!("禁言时长：{} 小时", "Mute for {} hours", self.hours) })
            })
            .when(self.busy != Some(Action::SearchViewers) && self.decoding.is_none(), |el| {
                el.child(muted(if self.avatar.is_some() {
                    crate::tr("请核对头像与用户信息后确认。", "Check the avatar and user details before confirming.")
                } else {
                    crate::tr("头像不可用，请核对名称和 UID 后确认。", "Avatar unavailable. Check the name and UID before confirming.")
                }))
            })
    }

    fn footer(&self, cx: &Context<Self>) -> Div {
        let footer = row().w_full().justify_end();
        if self.step == Step::Confirm {
            return footer
                .child(
                    button("chat-cancel-action", crate::tr("取消", "Cancel"))
                        .ghost()
                        .track_focus(&self.cancel)
                        .disabled(self.busy == Some(Action::Moderate))
                        .on_click(cx.listener(|view, _, window, cx| view.dismiss(window, cx))),
                )
                .child(
                    button("chat-confirm-action", self.action_label())
                        .primary()
                        .disabled(self.busy.is_some() || self.decoding.is_some())
                        .on_click(cx.listener(|view, _, _, cx| view.confirm(cx))),
                );
        }
        footer
            .when(
                matches!(
                    self.step,
                    Step::List | Step::Search | Step::Duration | Step::Hours
                ),
                |el| {
                    el.child(
                        button("chat-back", crate::tr("返回", "Back"))
                            .ghost()
                            .disabled(self.busy.is_some())
                            .on_click(cx.listener(|view, _, window, cx| view.back(window, cx))),
                    )
                },
            )
            .child(
                button("chat-close", crate::tr("关闭", "Close"))
                    .on_click(cx.listener(|view, _, window, cx| view.dismiss(window, cx))),
            )
            .when(matches!(self.step, Step::Search | Step::Hours), |el| {
                el.child(
                    button(
                        "chat-submit-form",
                        if self.step == Step::Search {
                            crate::tr("查找", "Find")
                        } else {
                            crate::tr("下一步", "Next")
                        },
                    )
                    .primary()
                    .disabled(self.busy.is_some())
                    .on_click(cx.listener(|view, _, window, cx| view.submit_form(window, cx))),
                )
            })
    }

    fn listing(&self, window: &Window, cx: &Context<Self>) -> Div {
        let members = self.step == Step::Members;
        let loading = self.busy.is_some();
        let count = self.list.as_ref().map_or(0, |list| list.entries.len());
        let total = self.list.as_ref().map_or(0, |list| list.total);
        let mut status = tr_format!("共 {total} 人", "{total} total");
        if members {
            status.push_str(crate::tr(" · 前 20 名", " · Top 20"));
        }
        if loading {
            status.push_str(crate::tr(" · 正在加载…", " · Loading…"));
        }
        if self.list.is_some() && !self.error.is_empty() {
            status.push_str(crate::tr(" · 显示上次数据", " · Showing previous results"));
        }
        let mut body = column().gap_3().child(
            row().justify_between().child(muted(status)).child(
                button("chat-refresh-list", crate::tr("刷新", "Refresh"))
                    .compact()
                    .disabled(loading)
                    .on_click(cx.listener(|view, _, _, cx| view.load(cx))),
            ),
        );
        if count == 0 {
            return body.child(muted(if loading {
                crate::tr("正在加载…", "Loading…")
            } else if self.list.is_none() {
                crate::tr(
                    "尚未加载数据，请刷新重试。",
                    "No data loaded. Refresh to try again.",
                )
            } else if members {
                crate::tr("暂无观众", "No viewers to display")
            } else {
                crate::tr(
                    "没有匹配用户或名单为空",
                    "No matching users or the list is empty",
                )
            }));
        }
        let size = window.viewport_size();
        // 名单在弹窗内独立滚动，为标题、刷新和关闭操作留出高度。
        let max_height = (size.height * 0.58)
            .min(px(560.))
            .min((size.height - px(208.)).max(px(64.)));
        if members {
            let Some(list) = &self.list else {
                unreachable!()
            };
            let stacked = size.width < px(800.) || size.height < crate::chat::SHORT_HEIGHT;
            let rows = column()
                .gap_0()
                .max_h(if stacked {
                    max_height
                } else {
                    max_height - px(40.)
                })
                .children(list.entries.iter().enumerate().map(|(index, viewer)| {
                    let name = if viewer.name.is_empty() {
                        crate::tr("神秘用户", "Mystery user")
                    } else {
                        &viewer.name
                    };
                    let uid = if viewer.mystery || viewer.uid <= 0 {
                        crate::tr("神秘用户", "Mystery user").to_owned()
                    } else {
                        viewer.uid.to_string()
                    };
                    if stacked {
                        return member_summary(viewer, name, &uid, cx).id(("viewer-row", index));
                    }
                    member_row(
                        [
                            &viewer.rank.to_string(),
                            name,
                            &viewer.role,
                            &viewer.score,
                            &uid,
                            &viewer.medal,
                        ],
                        false,
                        cx,
                    )
                    .id(("viewer-row", index))
                }))
                .overflow_y_scrollbar();
            body = body.child(
                column()
                    .gap_0()
                    .border_1()
                    .border_color(cx.theme().border)
                    .rounded(px(8.))
                    .overflow_hidden()
                    .when(!stacked, |el| {
                        el.child(member_row(
                            [
                                crate::tr("排名", "Rank"),
                                crate::tr("观众", "Audience"),
                                crate::tr("大航海", "Fleet"),
                                crate::tr("贡献", "Contribution"),
                                "UID",
                                crate::tr("粉丝牌", "Medal"),
                            ],
                            true,
                            cx,
                        ))
                    })
                    .child(rows),
            );
        } else {
            let view = cx.entity();
            let list = uniform_list("chat-management-users", count, move |range, _, cx| {
                let state = view.read(cx);
                let entries = &state.list.as_ref().expect("正在显示管理名单").entries;
                range
                    .map(|index| {
                        let viewer = &entries[index];
                        let view = view.clone();
                        Button::new(("chat-user", index))
                            .w_full()
                            .h(px(40.))
                            .justify_start()
                            .disabled(loading || viewer.mystery || viewer.uid <= 0)
                            .label(format!("{} · UID {}", viewer.name, viewer.uid))
                            .on_click(move |_, window, cx| {
                                view.update(cx, |view, cx| view.begin_remove(index, window, cx));
                            })
                    })
                    .collect()
            })
            .track_scroll(&self.scroll)
            .size_full();
            body = body.child(
                div()
                    .id("chat-management-scroll")
                    .w_full()
                    .h(max_height.min(px(count as f32 * 40.)))
                    .child(list)
                    .vertical_scrollbar(&self.scroll),
            );
        }
        body
    }
}

fn member_summary(viewer: &Viewer, name: &str, uid: &str, cx: &App) -> Div {
    let mut detail = String::new();
    for (label, value) in [
        (crate::tr("大航海", "Fleet"), &viewer.role),
        (crate::tr("贡献", "Contribution"), &viewer.score),
        (crate::tr("粉丝牌", "Medal"), &viewer.medal),
    ] {
        if value.is_empty() {
            continue;
        }
        if !detail.is_empty() {
            detail.push_str(" · ");
        }
        detail.push_str(label);
        detail.push_str(": ");
        detail.push_str(value);
    }
    column()
        .flex_none()
        .w_full()
        .gap_0()
        .px_2()
        .py_1()
        .border_b_1()
        .border_color(cx.theme().border)
        .child(selectable(format!("#{}  {name} · UID {uid}", viewer.rank)))
        .when(!detail.is_empty(), |el| el.child(muted(detail)))
}

fn member_row(cells: [&str; 6], header: bool, cx: &App) -> Div {
    row()
        .w_full()
        .flex_none()
        .items_start()
        .gap_0()
        .text_size(px(13.))
        .border_b_1()
        .border_color(cx.theme().border)
        .when_else(
            header,
            |el| {
                el.bg(surface2(cx))
                    .text_color(cx.theme().muted_foreground)
                    .font_weight(FontWeight::SEMIBOLD)
            },
            |el| el.hover(|s| s.bg(surface2(cx))),
        )
        .children(cells.into_iter().enumerate().map(|(i, text)| {
            div()
                .py(px(9.))
                .px(px(10.))
                .min_w_0()
                .when_else(
                    i == 0,
                    |el| {
                        el.flex_none()
                            .w(px(56.))
                            .text_color(cx.theme().muted_foreground)
                    },
                    |el| el.flex_1(),
                )
                .when(i == 1, |el| el.font_weight(FontWeight::SEMIBOLD))
                .when_else(
                    !header && matches!(i, 1 | 4),
                    |el| el.child(selectable(text.to_owned()).id(("viewer-cell", i))),
                    |el| el.child(text.to_owned()),
                )
        }))
}

impl Render for Viewers {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = match self.step {
            Step::Members | Step::List => self.listing(window, cx),
            Step::Management => self.management(cx),
            Step::Profile => self.profile(cx),
            Step::Duration => self.duration(cx),
            Step::Confirm => self.confirmation(cx),
            Step::Search => div().child(
                Input::new(&self.search)
                    .aria_label(crate::tr("用户名或 UID", "Name or UID"))
                    .cleanable(true)
                    .disabled(self.busy.is_some()),
            ),
            Step::Hours => div().child(
                Input::new(&self.duration)
                    .aria_label(crate::tr("禁言小时数", "Mute duration in hours")),
            ),
        };
        column()
            .w_full()
            .when(
                window.viewport_size().height < crate::chat::SHORT_HEIGHT,
                |el| el.gap_2(),
            )
            .child(heading(self.title()))
            .child(body)
            .when(
                self.busy == Some(Action::SearchViewers) && self.step == Step::Search,
                |el| el.child(muted(crate::tr("正在查找用户…", "Searching for user…"))),
            )
            .when(self.busy == Some(Action::Moderate), |el| {
                el.child(muted(crate::tr("正在提交…", "Submitting…")))
            })
            .when(!self.result.is_empty(), |el| {
                el.child(muted(self.result.clone()))
            })
            .when(!self.error.is_empty(), |el| {
                el.child(selectable(self.error.clone()).text_color(cx.theme().danger))
            })
            .child(self.footer(cx))
    }
}
