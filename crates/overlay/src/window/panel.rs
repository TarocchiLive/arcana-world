mod drag;
mod reflow;

use super::Resources;
use crate::{
    config::{Color, Config},
    platform::{Screen, policy::WindowPolicy},
    render::{
        avatar::Image,
        drawing::{self, Message, Rect},
        layout::Layout,
        snapshot,
    },
};
use anyhow::{Context as _, Result};
use gpui_kit::gpui::{
    Bounds, ContentMask, Context, Interactivity, IntoElement, Pixels, Point, Render, Window,
    canvas, div, point, prelude::*, px, size,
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
        self.resources
            .platform
            .borrow_mut()
            .apply(
                window,
                &self.screen,
                WindowPolicy::new(self.frame, cfg, self.unlocked(cfg)),
            )
            .with_context(|| format!("apply overlay window on {}", self.screen.id))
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

    fn unlocked(&self, cfg: &Config) -> bool {
        cfg.unlocked || self.resources.unlock.get().active()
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
        if !self.unlocked(&next) || next.unlock_id != self.cfg.unlock_id {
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
        snapshot::composite(
            bounds.size.width.into(),
            bounds.size.height.into(),
            self.scale,
            self.resources.fonts.as_ref(),
            |frame| {
                let visibility = self.visibility.value(self.presented);
                frame.opacity(visibility);
                drawing::background(frame, bounds, &self.cfg.style, self.unlocked(&self.cfg));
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
                drawing::background(window, bounds, &view.cfg.style, view.unlocked(&view.cfg));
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
        if !self.unlocked(&self.cfg) {
            return panel;
        }
        self.draggable(panel, cx)
    }
}
