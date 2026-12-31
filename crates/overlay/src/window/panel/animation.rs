use super::{Config, Motion, Panel, Phase, Position, Row, Transition};
use crate::config::Appearance;
use gpui_kit::gpui::Context;
use std::time::{Duration, Instant};

const FADE_MS: i64 = 400;

fn smoothstep(t: f32) -> f32 {
    t * t * (3. - 2. * t)
}

// Transition 描述窗口收到的更新，Plan 描述这次排版实际执行的动效。
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Plan {
    Instant,
    Intro,
    Scroll,
    Replace,
}

// 从下往上，新增行必须在保留行之前，保留行必须维持旧顺序。
#[derive(Default)]
pub(super) struct ScrollOrder {
    first_shared: Option<usize>,
    crossing: bool,
}

impl ScrollOrder {
    pub(super) fn record(&mut self, old: Option<usize>) {
        if let Some(first) = self.first_shared {
            self.crossing |= old.is_none_or(|index| index >= first);
        }
        self.first_shared = old;
    }

    fn crosses(&self, previous: &[Row]) -> bool {
        // 已退场的行不属于上一份快照，不能用过期下标判断撤回或重排。
        self.crossing
            || self.first_shared.is_some_and(|first| {
                previous
                    .iter()
                    .any(|r| r.phase != Phase::Leave && r.index > first)
            })
    }
}

impl Panel {
    // 只为最早到期的可见消息设一次闹钟。整窗隐藏时跳过渐隐帧，仅到期清理布局。
    pub(super) fn animate_expiry(&mut self, visibility: f32, cx: &Context<Self>) -> bool {
        let Some(end) = self.next_expiry_ms else {
            self.expiry_wake = None;
            return false;
        };
        let wake = if visibility > 0. { end - FADE_MS } else { end };
        if wake <= self.presented_ms {
            self.expiry_wake = None;
            return true;
        }
        // 沿用较早的闹钟，滚动时不为每条消息排队创建后台定时器。
        if self.expiry_wake.as_ref().is_none_or(|(at, _)| *at > wake) {
            let task = cx.spawn(async move |panel, cx| {
                // 系统可将定时器推迟约一成时长，长等待会错过整段渐隐。提前醒来校准，
                // 只在剩余时间很短时等到终点。
                loop {
                    let left = wake - jiff::Timestamp::now().as_millisecond();
                    if left <= 0 {
                        break;
                    }
                    let delay = if left > 100 { left * 9 / 10 } else { left };
                    cx.background_executor()
                        .timer(Duration::from_millis(delay as u64))
                        .await;
                }
                let _ = panel.update(cx, |panel, cx| {
                    panel.expiry_wake = None;
                    cx.notify();
                });
            });
            self.expiry_wake = Some((wake, task));
        }
        false
    }

    pub(super) fn animation_plan(&self, prev: Option<&Config>, same_size: bool) -> Plan {
        let cfg = &self.cfg;
        let q = &cfg.style.elegant;
        if cfg.entry_duration_ms() == 0 || cfg.text.is_empty() {
            return Plan::Instant;
        }
        if matches!(self.transition, Transition::Opening | Transition::Intro) {
            return Plan::Intro;
        }
        if self.transition != Transition::Scroll
            || !same_size
            || prev.is_none_or(|p| cfg.same_messages(p))
        {
            return Plan::Instant;
        }
        if q.animation_distance == 0. || cfg.feed().is_empty() {
            Plan::Replace
        } else {
            Plan::Scroll
        }
    }

    pub(super) fn start_animation(
        &mut self,
        mut plan: Plan,
        order: ScrollOrder,
        previous: Vec<Row>,
        progress: f32,
        now: Instant,
    ) {
        // 中间撤回、插入或重排时不能让正文相互穿过，也不应重播被撤回的内容。
        if (plan == Plan::Scroll && order.crosses(&previous))
            || (plan == Plan::Intro && !self.rows.iter().any(|r| r.phase == Phase::Enter))
        {
            plan = Plan::Instant;
        }
        let height = self.content().3;
        let q = &self.cfg.style.elegant;
        let active = self.rows.len();
        if matches!(plan, Plan::Scroll | Plan::Replace) {
            for mut row in previous {
                let current = row.position(progress, self.plan);
                if current
                    .visible_y(self.scale, row.layout.height, height)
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
        match plan {
            Plan::Instant => {}
            Plan::Intro => intro(rows, q.animation_distance),
            Plan::Scroll => scroll(rows, leaving, q, height),
            Plan::Replace => replace(rows, leaving),
        }
        self.plan = plan;
        self.animation = Motion {
            start: now,
            duration: if plan == Plan::Instant {
                0.
            } else {
                self.cfg.entry_duration_ms() as f32 / 1000.
            },
            from: 0.,
            to: 1.,
        };
    }
}

fn intro(rows: &mut [Row], distance: f32) {
    // 首条没有上一行可推动，用自身高度补足起始位移，零距离仍只淡入。
    let mut push = distance;
    if let Some(last) = rows.iter().take_while(|r| r.phase == Phase::Enter).last() {
        push += (last.layout.line_height * 0.65).min(distance * 1.5);
    }
    for row in rows {
        if row.phase == Phase::Enter {
            row.from.y = row.to.y + push;
        } else {
            // 首屏中的状态行不动，位于它上方的发言不能滑入其文字区域。
            push = 0.;
        }
    }
}

fn replace(rows: &mut [Row], leaving: &mut [Row]) {
    for row in rows {
        if row.phase == Phase::Stay && row.from.y != row.to.y {
            row.phase = Phase::Relocate;
        }
    }
    for row in leaving {
        row.to = Position {
            y: row.from.y,
            alpha: 0.,
        };
    }
}

// 起点、终点都留足行高，使用同一缓动曲线时中途也不会穿插。
fn scroll(rows: &mut [Row], leaving: &mut [Row], q: &Appearance, height: f32) {
    // 复用时交换取行打乱了顺序。把最先出屏的放到队尾，每帧只需检查队尾。
    leaving.sort_unstable_by(|a, b| b.from.y.total_cmp(&a.from.y));
    let entering = rows.iter().take_while(|r| r.phase == Phase::Enter).count();
    let (new, kept) = rows.split_at_mut(entering);
    let mut floor = leaving.first().map_or(f32::NEG_INFINITY, |row| {
        row.from.y + row.layout.height + q.message_spacing
    });
    // 历史字号变大时向下腾位置。上一批没进屏的行从裁剪边界接起，避免累积屏外队列。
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
    // 先达到条数上限时，至少把最靠下的退场行移出窗口。只裁剪，不淡出。
    let shift = kept.last().map_or(push, |row| row.from.y - row.to.y);
    let shift = leaving
        .first()
        .map_or(shift, |row| shift.max(row.from.y + row.layout.height));
    for row in leaving {
        row.to = Position {
            y: row.from.y - shift,
            alpha: row.from.alpha,
        };
    }
}

impl Row {
    pub(super) fn lifetime_alpha(&self, now_ms: i64) -> f32 {
        let Some(end) = self.expires_at_ms else {
            return 1.;
        };
        let remaining = end - now_ms;
        if remaining >= FADE_MS {
            return 1.;
        }
        smoothstep(remaining.max(0) as f32 / FADE_MS as f32)
    }

    pub(super) fn position(&self, time: f32, plan: Plan) -> Position {
        if time >= 1. {
            return self.to;
        }
        let mut from = self.from;
        let mut to = self.to;
        let mut t = time;
        if plan == Plan::Replace && self.phase != Phase::Stay {
            // 先在旧位置淡出，完全透明后才切换位置。未移动的行不参与换页。
            const OUT: f32 = 0.4;
            if self.phase == Phase::Leave || (self.phase == Phase::Relocate && time < OUT) {
                to = Position {
                    y: from.y,
                    alpha: 0.,
                };
                t = (time / OUT).min(1.);
            } else {
                from = Position { y: to.y, alpha: 0. };
                t = ((time - OUT) / (1. - OUT)).max(0.);
            }
        }
        let slide = smoothstep(t);
        let opacity = if self.phase == Phase::Enter {
            1. - (1. - t).powi(3)
        } else {
            slide
        };
        Position {
            y: from.y + (to.y - from.y) * slide,
            alpha: from.alpha + (to.alpha - from.alpha) * opacity,
        }
    }
}
