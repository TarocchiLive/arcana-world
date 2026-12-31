use super::{
    Missing, Panel, Phase, Position, Row,
    animation::{Plan, ScrollOrder},
};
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
            expires_at_ms: entry.expires_at_ms,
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
        // 仅到期时仍使用原快照的行号，不重播入场，也不中断其他行尚未走完的动画。
        let expiring = prev.is_none() && self.scale != 0.;
        let cfg = &self.cfg;
        let q = &cfg.style.elegant;
        let scale = window.scale_factor();
        let same_size = scale == self.scale
            && prev
                .as_ref()
                .is_none_or(|p| p.width == cfg.width && p.height == cfg.height);
        let reuse = same_size
            && prev.as_ref().is_none_or(|p| {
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
        let plan = if expiring {
            Plan::Instant
        } else {
            self.animation_plan(prev.as_deref(), same_size)
        };
        self.scale = scale;
        let (_, _, width, height) = self.content();
        let before = prev
            .as_deref()
            .filter(|_| plan != Plan::Intro)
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
        let progress = self.progress(now);
        let mut y = height;
        let mut order = ScrollOrder::default();
        // 退场行已有滚动或换页动画驱动，离屏后不应再为它们唤醒窗口。
        self.next_expiry_ms = None;
        for (index, &entry) in entries
            .iter()
            .enumerate()
            .rev()
            .filter(|(_, e)| e.expires_at_ms.is_none_or(|at| at > self.presented_ms))
            // 最后一条消息消失时，状态区下方的分隔空行不再占用可见名额。
            .skip_while(|(_, e)| {
                cfg.style.message_lifetime_seconds > 0 && e.event.is_none() && e.text.is_empty()
            })
            .take(q.max_messages)
        {
            let latest = self.rows.is_empty();
            let gap = if latest { 0. } else { q.message_spacing };
            if y <= gap || width <= 0. {
                break;
            }
            // 真实事件按房间内序号匹配，正文、发言者或表情变化仍须重新排版。
            // 固定状态区就地复用；没有序号的演示只承接完整快照的重合部分。
            let old_index = if expiring || index < prefix {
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
            let (measured, block) = if let Some(r) = old.filter(|r| {
                reuse
                    && (expiring || before[r.index] == entry)
                    && (r.latest == latest || q.latest_scale == q.history_scale)
            }) {
                typesetter.refresh(r, entry, latest);
                (None, r.layout.height)
            } else {
                let Some((layout, missing)) = typesetter.measure(entry, latest, height - gap)
                else {
                    break;
                };
                let block = layout.height;
                (Some((layout, missing)), block)
            };
            // 已显示的消息可以跨多次滚动越过上沿。裁剪只影响绘制，不改变行高和透明度。
            if block + gap > y + 0.01 && (plan != Plan::Scroll || slot.is_none() || index < prefix)
            {
                break;
            }
            y -= block + gap;
            // 原地换页遇到字号或正文变化时，保留原布局退场，避免旧位置提前换成新字形。
            let old = slot
                .filter(|_| plan != Plan::Replace || measured.is_none())
                .map(|i| previous.swap_remove(i));
            let motion = old.as_ref().map(|r| {
                if expiring {
                    (r.from, r.phase)
                } else {
                    (r.position(progress, self.plan), Phase::Stay)
                }
            });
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
                    },
            };
            if plan == Plan::Scroll {
                order.record(old_index.filter(|_| motion.is_some()));
            }
            (row.from, row.phase) = motion.unwrap_or_else(|| {
                if expiring
                    || (plan == Plan::Intro && matches!(entry.event, None | Some(Event::Status(_))))
                {
                    (row.to, Phase::Stay)
                } else {
                    (Position { y, alpha: 0. }, Phase::Enter)
                }
            });
            if let Some(end) = row.expires_at_ms {
                self.next_expiry_ms = Some(self.next_expiry_ms.map_or(end, |at| at.min(end)));
            }
            self.rows.push(row);
        }
        drop(images);
        if expiring {
            self.rows
                .extend(previous.into_iter().filter(|r| r.phase == Phase::Leave));
        } else {
            self.start_animation(plan, order, previous, progress, now);
        }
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
                break;
            }
            let height = row.layout.height;
            typesetter.refresh(row, entries[row.index], row.latest);
            freed += height - row.layout.height;
            row.to.y += freed;
        }
    }
}
