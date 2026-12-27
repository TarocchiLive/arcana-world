use crate::{
    avatar::{Image, Images},
    capture,
    config::{Color, Config, Style},
    controller::Resources,
    drawing::{self, Message, Rect},
    layout::{self, Entry, Layout},
    platform::Screen,
};
use anyhow::Result;
use gpui_kit::gpui::{
    App, Bounds, ContentMask, Context, CursorStyle, Interactivity, IntoElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Render, Window, canvas, div,
    point, prelude::*, px, size,
};
use std::{rc::Rc, time::Instant};

#[derive(Clone, Copy)]
struct Motion {
    start: Instant,
    duration: f32,
    from: f32,
    to: f32,
}

impl Motion {
    fn time(self, now: Instant) -> f32 {
        if self.duration <= 0. {
            return 1.;
        }
        (now.saturating_duration_since(self.start).as_secs_f32() / self.duration).min(1.)
    }

    fn value(self, now: Instant) -> f32 {
        let t = self.time(now);
        if t >= 1. {
            return self.to;
        }
        let progress = if self.to == 0. {
            (1. - (std::f32::consts::PI * t).cos()) / 2.
        } else {
            1. - (1. - t).powi(3)
        };
        self.from + (self.to - self.from) * progress
    }

    fn settled(now: Instant) -> Self {
        Self {
            start: now,
            duration: 0.,
            from: 1.,
            to: 1.,
        }
    }
}

#[derive(Clone, Copy)]
struct Position {
    y: f32,
    alpha: f32,
}

impl Position {
    fn visible_y(self, scale: f32, height: f32, clip: f32) -> Option<f32> {
        // 只对齐最终位置。判定退场与绘制共用同一条像素边界。
        let y = (self.y * scale).round() / scale;
        (self.alpha > 0. && y < clip && y + height > 0.).then_some(y)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Transition {
    Instant,
    Opening,
    Intro,
    Scroll,
}

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Stay,
    Enter,
    Leave,
    Relocate,
}

// 异步资源就绪时只更新受影响的行，退场行保留自己的布局和图片引用。
#[derive(Default)]
struct Missing {
    avatar: bool,
    emotes: u64,
}

struct Row {
    index: usize,
    layout: Layout,
    avatar: Option<Image>,
    fallback: Color,
    role: u8,
    latest: bool,
    missing: Missing,
    from: Position,
    to: Position,
    phase: Phase,
}

impl Row {
    fn position(&self, time: f32, replace: bool) -> Position {
        // 空间不足时先让旧行退场，再从同一区域淡入新行，禁止叠印两份正文。
        let leaving = self.phase == Phase::Leave || (self.phase == Phase::Relocate && time < 0.4);
        let t = if !replace || self.phase == Phase::Stay {
            time
        } else if leaving {
            (time / 0.4).min(1.)
        } else {
            ((time - 0.4) / 0.6).clamp(0., 1.)
        };
        // 入场先显字、后到位。所有行用相同的平滑位移曲线，避免相邻消息相撞。
        let slide = t * t * (3. - 2. * t);
        let opacity = if self.phase == Phase::Enter {
            1. - (1. - t).powi(3)
        } else {
            slide
        };
        if self.phase == Phase::Relocate {
            return if leaving {
                Position {
                    y: self.from.y,
                    alpha: self.from.alpha * (1. - opacity),
                }
            } else {
                Position {
                    y: self.to.y,
                    alpha: self.to.alpha * opacity,
                }
            };
        }
        Position {
            y: self.from.y + (self.to.y - self.from.y) * slide,
            alpha: self.from.alpha + (self.to.alpha - self.from.alpha) * opacity,
        }
    }

    fn message(&self) -> Message<'_> {
        Message {
            layout: &self.layout,
            avatar: self.avatar.as_ref(),
            role: self.role,
            latest: self.latest,
            fallback: self.fallback,
        }
    }
}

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

// 仅重测本次真正命中新表情的行，保留当前动画的起点。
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
                    && let Some(i) = entry.emotes.iter().position(|e| e.url == url)
                {
                    missing |= 1 << i;
                }
                image
            },
        )?;
        Some((layout, missing))
    }

    fn build(&mut self, index: usize, entry: Entry<'_>, layout: Layout, emotes: u64) -> Row {
        let author = entry.author.filter(|_| layout.avatar_size > 0.);
        let avatar = author.and_then(|a| self.images.get(&a.avatar_url, self.cx));
        let missing = Missing {
            emotes,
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
        if row.missing.emotes == 0 {
            return;
        }
        let ready = entry.emotes.iter().enumerate().any(|(i, e)| {
            row.missing.emotes & (1 << i) != 0 && self.images.get(&e.url, self.cx).is_some()
        });
        if ready && let Some((layout, missing)) = self.measure(entry, latest, row.layout.height) {
            row.layout = layout;
            row.missing.emotes = missing;
        }
    }
}

pub struct Panel {
    pub frame: Bounds<Pixels>,
    screen: Screen,
    resources: Resources,
    cfg: Rc<Config>,
    previous: Option<Rc<Config>>,
    drag: Option<Point<Pixels>>,
    rows: Vec<Row>,
    scale: f32,
    animation: Motion,
    visibility: Motion,
    transition: Transition,
    replace: bool,
    generation: u64,
    presented: Instant,
}

impl Panel {
    pub fn new(
        resources: Resources,
        screen: Screen,
        frame: Bounds<Pixels>,
        cfg: Rc<Config>,
        startup: bool,
    ) -> Self {
        let now = Instant::now();
        let transition = if startup
            && cfg
                .chat_messages
                .iter()
                .any(|m| !m.author.username.is_empty() || !m.author.avatar_url.is_empty())
        {
            Transition::Opening
        } else {
            Transition::Instant
        };
        Self {
            frame,
            screen,
            resources,
            cfg,
            previous: None,
            drag: None,
            rows: Vec::new(),
            scale: 0.,
            animation: Motion::settled(now),
            visibility: Motion::settled(now),
            transition,
            replace: false,
            generation: 0,
            presented: now,
        }
    }

    pub fn apply(&self, window: &mut Window, cfg: &Config) -> Result<()> {
        self.resources.platform.borrow_mut().apply(
            window,
            &self.screen,
            self.frame,
            !cfg.unlocked,
            cfg.style.elegant.show_in_taskbar,
        )
    }

    pub fn prepare(&self, window: &mut Window) {
        if let Err(error) = self.apply(window, &self.cfg) {
            self.resources.error.set(Some(error));
        }
    }

    fn origin(&self) -> Point<Pixels> {
        #[cfg(target_os = "linux")]
        return self
            .resources
            .platform
            .borrow()
            .content_origin(&self.screen, self.frame);
        #[cfg(not(target_os = "linux"))]
        Point::default()
    }

    fn start_drag(&mut self, event: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.drag = Some(event.position - self.origin());
        cx.notify();
    }

    fn drag(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(anchor) = self.drag else { return };
        if !event.dragging() {
            self.drag = None;
            return;
        }
        let pointer = self.frame.origin + event.position - self.origin();
        #[cfg(target_os = "linux")]
        let pointer = match self
            .resources
            .platform
            .borrow()
            .drag_pointer(&self.screen, pointer)
        {
            Ok(position) => position,
            Err(error) => {
                self.resources.error.set(Some(error));
                return;
            }
        };
        let desired = pointer - anchor;
        let bounds = self.screen.bounds;
        let right = bounds.right() - self.frame.size.width;
        let bottom = bounds.bottom() - self.frame.size.height;
        let origin = point(
            desired.x.round().clamp(bounds.left(), right),
            desired.y.round().clamp(bounds.top(), bottom),
        );
        if origin != self.frame.origin {
            self.frame.origin = origin;
            self.prepare(window);
            cx.notify();
        }
    }

    fn stop_drag(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.drag = None;
        cx.notify();
    }

    fn fade(&mut self, to: f32) {
        let start = Instant::now();
        let from = self.visibility.value(start);
        let duration = if self.cfg.reduced_motion {
            0.
        } else if to > from {
            0.3
        } else {
            0.8
        };
        self.visibility = Motion {
            start,
            from,
            to,
            duration: duration * (to - from).abs(),
        };
    }

    pub fn placed(&mut self, now: Instant, cx: &mut Context<Self>) {
        if self.transition == Transition::Opening {
            self.transition = Transition::Intro;
            if self.animation.duration > 0. {
                self.animation.start = now;
                cx.notify();
            }
        }
    }

    fn progress(&self, now: Instant) -> f32 {
        if self.transition == Transition::Opening && self.animation.duration > 0. {
            0.
        } else {
            self.animation.time(now)
        }
    }

    pub fn hide(&mut self, cx: &mut Context<Self>) {
        self.fade(0.);
        cx.notify();
    }

    pub fn change(&mut self, next: Rc<Config>, animate: bool, cx: &mut Context<Self>) {
        if !next.unlocked {
            self.drag = None;
        }
        let old = std::mem::replace(&mut self.cfg, next);
        // 切入示例必须立刻丢弃真实历史，只有新行执行入场。关闭预览和
        // 重新配置仍直接切换，不让上一房间的消息作为退场行重新出现。
        let entering_preview = old.chat_messages.iter().any(|m| m.sequence != 0)
            && self.cfg.chat_messages.iter().all(|m| m.sequence == 0);
        self.transition = if !self.cfg.chat_messages.is_empty()
            && (old.chat_messages.is_empty() || entering_preview)
        {
            Transition::Intro
        } else if !animate {
            Transition::Instant
        } else if self.previous.is_some() || self.transition == Transition::Opening {
            // 同一帧收到多个快照时，沿用首个待呈现快照的过渡类型，不抢跑首屏动画。
            self.transition
        } else {
            Transition::Scroll
        };
        self.previous.get_or_insert(old);
        if self.visibility.to != 1. {
            self.fade(1.);
        }
        if self.cfg.reduced_motion {
            self.visibility.duration = 0.;
        }
        cx.notify();
    }

    fn content(&self) -> (f32, f32, f32, f32) {
        let p = &self.cfg.style.padding;
        let width = self.frame.size.width.as_f32();
        let height = self.frame.size.height.as_f32();
        (
            p.left.min(width),
            p.top.min(height),
            (width - p.left - p.right).max(0.),
            (height - p.top - p.bottom).max(0.),
        )
    }

    fn rebuild(&mut self, window: &mut Window, cx: &mut App, now: Instant) {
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
            .take_while(|(a, b)| a == b && a.identity.is_none() && a.author.is_none())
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
            let (measured, block) = if let Some(r) = old.filter(|r| {
                reuse
                    && before[r.index] == entry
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
            // 追加时允许旧消息跨多次滚动自然出界，双行消息不会因只剩一行空间而提前离场。
            let clipped = block + gap > y + 0.01;
            if clipped
                && (!animate || q.animation_distance == 0. || slot.is_none() || index < prefix)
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
            if intro && entry.author.is_none() {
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
                .is_some_and(|p| p.chat_messages.is_empty() == cfg.chat_messages.is_empty());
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
        self.replace = keep_old
            && ((!shared && !appended && !previous.is_empty()) || crossing || distance == 0.);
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
                } else if crossing {
                    row.from.y = row.to.y;
                }
            }
            for row in leaving {
                row.to = Position {
                    y: row.from.y - if crossing { 0. } else { distance },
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

    fn refresh_images(&mut self, window: &mut Window, cx: &mut App) {
        let mut images = self.resources.images.borrow_mut();
        if images.generation() == self.generation {
            return;
        }
        self.generation = images.generation();
        if !self
            .rows
            .iter()
            .any(|r| r.phase != Phase::Leave && (r.missing.avatar || r.missing.emotes != 0))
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

    fn clip(&self) -> Rect {
        let (x, y, w, h) = self.content();
        Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
    }

    // 复用已经排好的可见行，不为决定下一次刷新时间再排版。
    pub fn can_scroll(&self) -> bool {
        let first = self.cfg.chat_messages.first().map_or(0, |m| m.line);
        self.cfg.style.elegant.max_messages > 1
            && self
                .rows
                .iter()
                .filter(|r| r.phase != Phase::Leave && r.index >= first)
                .nth(1)
                .is_some()
    }

    pub fn presented(&self) -> bool {
        self.scale > 0. && self.previous.is_none()
    }

    fn placement(&self, row: &Row, progress: f32, clip: Rect) -> Option<(Rect, f32)> {
        let pos = row.position(progress, self.replace);
        let y = pos.visible_y(self.scale, row.layout.height, clip.size.height.as_f32())?;
        Some((
            Bounds::new(
                clip.origin + point(px(0.), px(y)),
                size(clip.size.width, px(row.layout.height)),
            ),
            pos.alpha,
        ))
    }

    pub(crate) fn capture(&self) -> Result<image::RgbaImage> {
        let bounds = Bounds::new(Point::default(), self.frame.size);
        capture::composite(
            bounds.size.width.into(),
            bounds.size.height.into(),
            self.scale,
            self.resources.fonts.as_ref(),
            |frame| {
                let visibility = self.visibility.value(self.presented);
                frame.opacity(visibility);
                drawing::background(frame, bounds, &self.cfg.style, self.cfg.unlocked);
                let clip = self.clip();
                frame.clip(clip);
                let progress = self.progress(self.presented);
                for row in &self.rows {
                    if let Some((target, alpha)) = self.placement(row, progress, clip) {
                        frame.opacity(visibility * alpha);
                        row.message()
                            .paint(frame, &self.cfg.style, target, self.scale);
                    }
                }
            },
        )
    }
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = Instant::now();
        if self.previous.is_some() || self.scale == 0. {
            self.rebuild(window, cx, now);
        } else {
            self.scale = window.scale_factor();
            self.refresh_images(window, cx);
            // 首次提交字形、图片时驱动可能阻塞数百毫秒。只对入场吸收长帧，
            // 正常滚动仍按实际时间追赶最新快照，避免刷屏时累积延迟。
            if self.transition == Transition::Intro && self.progress(self.presented) < 1. {
                let elapsed = now - self.presented.max(self.animation.start);
                self.animation.start +=
                    elapsed.saturating_sub(std::time::Duration::from_millis(50));
            }
        }
        self.presented = now;
        let t = self.progress(now);
        // 离开裁剪区域或完全透明的行不再占用布局和图片资源。
        while let Some(row) = self.rows.last().filter(|r| r.phase == Phase::Leave) {
            if self.placement(row, t, self.clip()).is_some() {
                break;
            }
            self.rows.pop();
        }
        if (t < 1. && self.transition != Transition::Opening) || self.visibility.time(now) < 1. {
            window.request_animation_frame();
        }
        let origin = self.origin();
        let entity = cx.entity();
        let visibility = self.visibility.value(now);
        let content = canvas(
            |_, _, _| (),
            move |bounds, (), window, cx| {
                if visibility <= 0. {
                    return;
                }
                let view = entity.read(cx);
                drawing::background(window, bounds, &view.cfg.style, view.cfg.unlocked);
                let clip = view.clip() + bounds.origin;
                // 只有带透明度的行需要作用域，图片、彩色字形和文字统一参与淡入淡出。
                let count = view.rows.len();
                let mut opacity = None;
                window.with_content_mask(Some(ContentMask { bounds: clip }), |window| {
                    for index in 0..count {
                        let view = entity.read(cx);
                        let row = &view.rows[index];
                        let Some((target, alpha)) = view.placement(row, t, clip) else {
                            continue;
                        };
                        if alpha >= 1. {
                            row.message()
                                .paint(window, &view.cfg.style, target, view.scale);
                        } else {
                            let opacity = opacity.get_or_insert_with(Interactivity::new);
                            opacity.base_style.opacity = Some(alpha);
                            opacity.paint(None, None, target, None, window, cx, |_, window, cx| {
                                let view = entity.read(cx);
                                view.rows[index].message().paint(
                                    window,
                                    &view.cfg.style,
                                    target,
                                    view.scale,
                                );
                            });
                        }
                    }
                });
            },
        )
        .size_full();
        let panel = div()
            .absolute()
            .left(origin.x)
            .top(origin.y)
            .w(self.frame.size.width)
            .h(self.frame.size.height)
            .opacity(visibility)
            .overflow_hidden()
            .child(content);
        if !self.cfg.unlocked {
            return panel;
        }
        // 原生拖动抓取会产生面板以外的移动事件，不能只监听悬停命中的位置。
        let move_panel = cx.listener(Self::drag);
        let pointer = canvas(
            |_, _, _| (),
            move |_, (), window, _| {
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase.capture() {
                        move_panel(event, window, cx);
                    }
                });
            },
        )
        .absolute()
        .size_full();
        panel
            .child(pointer)
            .cursor(if self.drag.is_some() {
                CursorStyle::ClosedHand
            } else {
                CursorStyle::OpenHand
            })
            .on_mouse_down(MouseButton::Left, cx.listener(Self::start_drag))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::stop_drag))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::stop_drag))
    }
}
