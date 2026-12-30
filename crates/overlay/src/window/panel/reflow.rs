use super::{Missing, Motion, Panel, Phase, Position, Row, Transition};
use crate::{
    config::{Color, Style},
    render::{
        avatar::Images,
        layout::{self, Entry, Layout, Treatment},
    },
};
use arcana_bridge::overlay_message::Event;
use gpui_kit::gpui::{App, Window};
use std::time::Instant;

// 起点、终点都留足行高，使用同一缓动曲线时中途也不会穿插。
fn scroll(rows: &mut [Row], leaving: &mut [Row], style: &Style, height: f32) {
    let q = &style.elegant;
    // 复用时交换取行打乱了顺序。把最先出屏的放到队尾，每帧只需检查队尾。
    leaving.sort_unstable_by(|a, b| b.from.y.total_cmp(&a.from.y));
    let entering = rows.iter().take_while(|r| r.phase == Phase::Enter).count();
    let (new, kept) = rows.split_at_mut(entering);
    // 顶部消息可能在上一次滚动时只移出去了一部分，不能把它推回裁剪线内。
    let mut floor = leaving.first().map_or(f32::NEG_INFINITY, |row| {
        row.from.y + row.layout.height + q.message_spacing
    });
    // 最新行改用较大的历史字号时，向下给它腾地方，不能把顶部尚可见的行挤走。
    // 上一批还没进屏的行从裁剪边界接起，连续打断也不会累积屏外队列。
    for row in kept.iter_mut().rev() {
        row.from.y = row.from.y.min(height).max(floor);
        floor = row.from.y + row.layout.height + q.message_spacing;
    }
    let push = new.last().map_or(0., |first| {
        q.animation_distance.max(floor.max(height) - first.to.y)
    });
    for row in new {
        row.from.y = row.to.y + push;
    }
    // 退场行跟紧下方第一条保留消息。即使整批旧消息都放不下，也只移动新消息推开的距离。
    let shift = kept.last().map_or(push, |row| row.from.y - row.to.y);
    for row in leaving {
        let y = row.from.y - shift;
        // 条数先于高度达到上限时，旧行仍在框内，随整列移动淡出，不为赶到上沿单独加速。
        row.to = Position {
            y,
            alpha: if y + row.layout.height > 0. {
                0.
            } else {
                row.from.alpha
            },
        };
    }
}

// 仅重测本次命中新表情或物品图标的行，保留当前动画的起点。
struct Typesetter<'a> {
    style: &'a Style,
    width: f32,
    images: &'a mut Images,
    window: &'a mut Window,
    cx: &'a mut App,
}

impl Typesetter<'_> {
    fn measure(&mut self, entry: Entry<'_>, latest: bool, height: f32) -> Option<(Layout, u64)> {
        let mut missing = 0;
        let layout = layout::measure(
            self.window.text_system(),
            self.style,
            entry,
            latest,
            self.width,
            height,
            |url| {
                let image = self.images.get(url, self.cx);
                if image.is_none()
                    && let Some(i) = entry.assets().position(|key| key == url)
                {
                    missing |= 1 << i;
                }
                image
            },
        )?;
        Some((layout, missing))
    }

    fn build(&mut self, index: usize, entry: Entry<'_>, layout: Layout, inline: u64) -> Row {
        let author = entry.author.filter(|_| layout.avatar_size > 0.);
        let avatar = author.and_then(|a| self.images.get(&a.avatar_url, self.cx));
        let missing = Missing {
            inline,
            avatar: avatar.is_none() && author.is_some_and(|a| !a.avatar_url.is_empty()),
        };
        let palette = [0x4879ab, 0x308a77, 0x9c63ae, 0xba6252, 0x6572b9, 0x8b7530];
        let slot = author.map_or(0, |a| {
            a.username
                .bytes()
                .fold(0, |n, b| (n + b as usize) % palette.len())
        });
        let position = Position { y: 0., alpha: 0. };
        Row {
            index,
            layout,
            avatar,
            fallback: Color(palette[slot]),
            role: entry.role,
            latest: false,
            missing,
            from: position,
            to: position,
            phase: Phase::Enter,
        }
    }

    fn refresh(&mut self, row: &mut Row, entry: Entry<'_>, latest: bool) {
        if row.missing.avatar
            && let Some(author) = entry.author
            && let Some(source) = self.images.get(&author.avatar_url, self.cx)
        {
            row.avatar = Some(source);
            row.missing.avatar = false;
        }
        if row.missing.inline == 0 {
            return;
        }
        let ready = entry.assets().enumerate().any(|(i, key)| {
            row.missing.inline & (1 << i) != 0 && self.images.get(key, self.cx).is_some()
        });
        if ready && let Some((layout, missing)) = self.measure(entry, latest, row.layout.height) {
            row.layout = layout;
            row.missing.inline = missing;
        }
    }
}

impl Panel {
    pub(super) fn rebuild(&mut self, window: &mut Window, cx: &mut App, now: Instant) {
        let prev = self.previous.take();
        let cfg = &self.cfg;
        let q = &cfg.style.elegant;
        let scale = window.scale_factor();
        let same_size = scale == self.scale
            && prev
                .as_ref()
                .is_some_and(|p| p.width == cfg.width && p.height == cfg.height);
        let reuse = same_size
            && prev.as_ref().is_some_and(|p| {
                let old = &p.style.elegant;
                p.style.font == cfg.style.font
                    && p.style.padding == cfg.style.padding
                    && old.history_scale == q.history_scale
                    && old.latest_scale == q.latest_scale
                    && old.line_spacing == q.line_spacing
                    && old.message_spacing == q.message_spacing
                    && old.max_lines == q.max_lines
                    && old.alignment == q.alignment
            });
        let intro = matches!(self.transition, Transition::Opening | Transition::Intro);
        let animate = !cfg.reduced_motion
            && q.animation_enabled
            && q.animation_duration_ms > 0
            && !cfg.text.is_empty()
            && (intro
                || (self.transition == Transition::Scroll
                    && same_size
                    && prev.as_ref().is_some_and(|p| !cfg.same_messages(p))));
        self.scale = scale;
        let (_, _, width, height) = self.content();
        let before = prev
            .as_deref()
            .filter(|_| !intro)
            .map(layout::entries)
            .unwrap_or_default();
        let entries = layout::entries(cfg);
        let prefix = before
            .iter()
            .zip(&entries)
            .take_while(|(a, b)| a == b && matches!(a.event, None | Some(Event::Status(_))))
            .count();
        let overlap = layout::overlap(&before[prefix..], &entries[prefix..]);
        let mut images = self.resources.images.borrow_mut();
        self.generation = images.generation();
        let mut typesetter = Typesetter {
            style: &cfg.style,
            width,
            images: &mut images,
            window,
            cx,
        };
        let mut previous = std::mem::take(&mut self.rows);
        if !previous.is_empty() && !entries.is_empty() {
            self.rows.reserve(previous.len() + 1);
        }
        let progress = self.animation.time(now);
        let mut y = height;
        let mut shared = false;
        let mut middle = false;
        let mut first_shared = usize::MAX;
        for (index, &entry) in entries.iter().enumerate().rev().take(q.max_messages) {
            let latest = index + 1 == entries.len();
            let gap = if latest { 0. } else { q.message_spacing };
            if y <= gap || width <= 0. {
                break;
            }
            // 真实事件按房间内序号匹配，正文、发言者或表情变化仍须重新排版。
            // 固定状态区就地复用；没有序号的演示只承接完整快照的重合部分。
            let old_index = if index < prefix {
                Some(index)
            } else if entry.identity.is_some() {
                before.iter().position(|old| old.identity == entry.identity)
            } else if index - prefix < overlap {
                Some(before.len() - overlap + index - prefix)
            } else {
                None
            };
            let slot = old_index.and_then(|old_index| {
                previous
                    .iter()
                    .position(|r| r.phase != Phase::Leave && r.index == old_index)
            });
            // 先试排再取走旧行。图片替代回退文字或字号缩小后，只占用实际行高。
            let old = slot.map(|i| &mut previous[i]);
            let (measured, block, card) = if let Some(r) = old.filter(|r| {
                reuse
                    && before[r.index] == entry
                    && (r.latest == latest || q.latest_scale == q.history_scale)
            }) {
                typesetter.refresh(r, entry, latest);
                (None, r.layout.height, r.layout.is_card())
            } else {
                let Some((layout, missing)) = typesetter.measure(entry, latest, height - gap)
                else {
                    break;
                };
                let block = layout.height;
                let card = layout.is_card();
                (Some((layout, missing)), block, card)
            };
            // 追加时允许旧消息跨多次滚动自然出界，双行消息不会因只剩一行空间而提前离场。
            let clipped = block + gap > y + 0.01;
            if clipped
                && (card
                    || !animate
                    || q.animation_distance == 0.
                    || slot.is_none()
                    || index < prefix)
            {
                break;
            }
            y -= block + gap;
            let old = slot.map(|i| previous.swap_remove(i));
            let from = old.as_ref().map(|r| r.position(progress, self.replace));
            let mut row = if let Some((layout, missing)) = measured {
                typesetter.build(index, entry, layout, missing)
            } else {
                old.unwrap()
            };
            row.latest = latest;
            row.index = index;
            row.to = Position {
                y,
                alpha: cfg.style.text_alpha
                    * if latest { 1. } else { q.history_alpha }
                    * if matches!(row.layout.treatment, Treatment::Interaction) {
                        0.76
                    } else {
                        1.
                    }
                    * if clipped { (block + y) / block } else { 1. },
            };
            row.phase = if from.is_some() {
                Phase::Stay
            } else {
                Phase::Enter
            };
            if let Some(i) = old_index.filter(|_| from.is_some()) {
                middle |= i >= first_shared;
                first_shared = first_shared.min(i);
                shared |= index >= prefix;
            } else if shared {
                middle = true;
            }
            row.from = from.unwrap_or(Position {
                y: y + q.animation_distance,
                alpha: 0.,
            });
            // 最新行改为较大的历史字号时，旧位置可能已容不下新卡，直接从新位置淡入。
            if card && row.from.y + block > height + 0.01 {
                row.from = Position { y, alpha: 0. };
            }
            if intro && matches!(entry.event, None | Some(Event::Status(_))) {
                row.phase = Phase::Stay;
                row.from = row.to;
            }
            self.rows.push(row);
        }
        let distance = q.animation_distance;
        let was_replace = self.replace;
        let keep_old = !intro
            && animate
            && prev
                .as_ref()
                .is_some_and(|p| p.feed().is_empty() == cfg.feed().is_empty());
        // 条数为一或新行很高时，承接的旧消息可能全部在窗口外。真实弹幕即使
        // 表情资料有变，也按序号判断是否追加；整批换新仍走替换动效。
        let appended = !shared
            && entries.len() > prefix + overlap
            && (overlap > 0
                || (prefix > 0 && prefix == before.len())
                || before.last().is_some_and(|old| {
                    old.identity.is_some()
                        && entries[..entries.len() - 1]
                            .iter()
                            .any(|entry| entry.identity == old.identity)
                }));
        // 被打断的退场行不再属于上一份快照，不能拿过期下标判断插入或替换。
        let crossing = middle
            || (was_replace && progress < 0.4)
            || previous
                .iter()
                .any(|r| r.phase != Phase::Leave && r.index > first_shared);
        // 进出边界的卡片整张淡入淡出，留在面板内的卡片仍跟随普通消息滚动。
        let card_transition = keep_old
            && (previous.iter().any(|r| r.layout.is_card())
                || self.rows.iter().any(|r| {
                    r.layout.is_card() && (r.phase == Phase::Enter || r.from.alpha == 0.)
                }));
        self.replace = keep_old
            && ((!shared && !appended && !previous.is_empty())
                || crossing
                || card_transition
                || distance == 0.);
        let active = self.rows.len();
        if keep_old {
            for mut row in previous {
                let current = row.position(progress, was_replace);
                // 包括上一批尚未越过裁剪线的退场行。只承接可见部分，数量受窗口高度限制。
                if current
                    .visible_y(scale, row.layout.height, height)
                    .is_none()
                {
                    continue;
                }
                row.phase = Phase::Leave;
                row.from = current;
                self.rows.push(row);
            }
        }
        let (rows, leaving) = self.rows.split_at_mut(active);
        if self.replace {
            // 中段插入、局部替换及零距离模式先退后入，不让两份正文穿插。
            for row in rows {
                if row.phase == Phase::Stay && (row.from.y != row.to.y || row.from.alpha == 0.) {
                    row.phase = Phase::Relocate;
                } else if crossing || row.layout.is_card() {
                    row.from.y = row.to.y;
                }
            }
            for row in leaving {
                row.to = Position {
                    y: row.from.y
                        - if crossing || row.layout.is_card() {
                            0.
                        } else {
                            distance
                        },
                    alpha: 0.,
                };
            }
        } else if animate && intro {
            // 首条没有上一行可推动，用自身高度补足起始位移，零距离仍只淡入。
            let mut push = distance;
            if let Some(last) = rows.iter().take_while(|r| r.phase == Phase::Enter).last() {
                push += (last.layout.line_height * 0.65).min(distance * 1.5);
            }
            for row in rows {
                if row.phase == Phase::Enter {
                    if row.layout.is_card() {
                        push = 0.;
                    }
                    row.from.y = row.to.y + push;
                } else {
                    // 首屏中的状态/无名行不动，位于它上方的发言不能滑入其文字区域。
                    push = 0.;
                }
            }
        } else if animate {
            scroll(rows, leaving, &cfg.style, height);
        }
        self.animation = Motion {
            start: now,
            duration: if animate
                && (!intro || self.rows.iter().any(|row| row.phase == Phase::Enter))
            {
                q.animation_duration_ms as f32 / 1000.
            } else {
                0.
            },
            from: 0.,
            to: 1.,
        };
    }

    pub(super) fn refresh_images(&mut self, window: &mut Window, cx: &mut App) {
        let mut images = self.resources.images.borrow_mut();
        if images.generation() == self.generation {
            return;
        }
        self.generation = images.generation();
        if !self
            .rows
            .iter()
            .any(|r| r.phase != Phase::Leave && (r.missing.avatar || r.missing.inline != 0))
        {
            return;
        }
        let entries = layout::entries(&self.cfg);
        let mut typesetter = Typesetter {
            style: &self.cfg.style,
            width: self.content().2,
            images: &mut images,
            window,
            cx,
        };
        // 行按从下到上排列。图片就绪后若少折了一行，把上方消息一起挪回，底边保持不动。
        let mut freed = 0.;
        for row in &mut self.rows {
            if row.phase == Phase::Leave {
                if freed > 0. {
                    row.to.y += freed;
                    row.to.alpha = 0.;
                }
                continue;
            }
            let height = row.layout.height;
            typesetter.refresh(row, entries[row.index], row.latest);
            freed += height - row.layout.height;
            row.to.y += freed;
        }
    }
}
