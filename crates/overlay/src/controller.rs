use crate::{
    Update,
    avatar::Images,
    capture::Capture,
    config::{Config, Message},
    panel::Panel,
    platform::{Platform, Screen},
};
use anyhow::{Result, ensure};
use async_channel::Receiver;
use futures_lite::future;
use gpui_kit::gpui::{
    AppContext, AsyncApp, PlatformTextSystem, WindowBackgroundAppearance, WindowBounds,
    WindowHandle, WindowOptions,
};
use serde::Serialize;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

#[derive(Clone)]
pub struct Resources {
    pub platform: Rc<RefCell<Platform>>,
    pub fonts: Arc<dyn PlatformTextSystem>,
    pub images: Rc<RefCell<Images>>,
    pub error: Rc<Cell<Option<anyhow::Error>>>,
}

#[derive(Serialize)]
struct Display<'a> {
    id: &'a str,
    name: &'a str,
    selected: bool,
}

// 合并模式的状态行不参与聊天滚动，标题或状态变化不能排在旧聊天后面。
fn header(cfg: &Config) -> &str {
    let Some(first) = cfg.chat_messages.first() else {
        return "";
    };
    if first.line < 2 || first.sequence == 0 {
        return "";
    }
    cfg.text
        .match_indices('\n')
        .nth(first.line - 1)
        .map(|(i, _)| &cfg.text[..=i])
        .filter(|head| head.ends_with("\n\n"))
        .unwrap_or_default()
}

fn history_changed(old: &Config, next: &Config) -> bool {
    let latest = |cfg: &Config| cfg.chat_messages.iter().rev().find_map(Message::identity);
    match (latest(old), latest(next)) {
        (Some((room, seq)), Some((next_room, next_seq))) => room != next_room || next_seq < seq,
        (None, None) => false,
        _ => true,
    }
}

fn immediate(old: &Config, next: &Config) -> bool {
    next.text.is_empty()
        || old.text.is_empty()
        || old.style != next.style
        || !old.same_geometry(next)
        || old.unlocked != next.unlocked
        || old.reduced_motion != next.reduced_motion
        || old.displays != next.displays
        || old.display_id != next.display_id
        || old.output != next.output
        || old.chat_messages.is_empty() != next.chat_messages.is_empty()
        || header(old) != header(next)
        || history_changed(old, next)
        || (old.chat_messages.is_empty() && !next.text_roles.is_empty())
}

// 单条追加只需让上次动画走完；多条一起替换时另留约一秒的清晰阅读时间。
// 用前一次实际展示作为硬期限，不能因新消息持续到达而一直推迟。
fn cadence(
    old: &Config,
    next: &Config,
    shown: Instant,
    received: Instant,
    can_scroll: bool,
) -> Instant {
    let q = &next.style.elegant;
    let duration = if next.reduced_motion || !q.animation_enabled {
        0
    } else {
        q.animation_duration_ms
    };
    let single = can_scroll
        && if let Some(previous) = old.chat_messages.last() {
            next.chat_messages.iter().rev().nth(1).is_some_and(|m| {
                if let Some(id) = previous.identity() {
                    m.identity() == Some(id)
                } else {
                    m.identity().is_none()
                        && previous.author == m.author
                        && previous.emotes == m.emotes
                        && old.text.rsplit('\n').next() == next.text.rsplit('\n').nth(1)
                }
            })
        } else {
            old.text_roles.is_empty() && next.text_roles.is_empty()
        };
    let complete = shown + Duration::from_millis(duration + if single { 100 } else { 400 });
    let steady = shown
        + Duration::from_millis(if single {
            400
        } else {
            1350.max(duration + 1000)
        });
    // 风暴结束后尽快收敛，不必再等满一轮。
    complete.max(steady.min(received + Duration::from_millis(650)))
}

struct Controller {
    resources: Resources,
    updates: Receiver<Update>,
    screens: Vec<Screen>,
    windows: Vec<(Screen, WindowHandle<Panel>)>,
    cfg: Rc<Config>,
    #[cfg(target_os = "windows")]
    monitor: Option<String>,
}

impl Controller {
    #[cfg(target_os = "windows")]
    fn resolve_monitor(&mut self) -> Result<()> {
        // Windows 的序号是临时的；第一次匹配后以设备 ID 跟随热插拔。
        self.monitor = if self.cfg.display_id != 0
            && self.cfg.displays.is_none()
            && self.cfg.output.is_empty()
        {
            let screen = self
                .screens
                .iter()
                .find(|s| s.native_id == self.cfg.display_id)
                .ok_or_else(|| {
                    anyhow::anyhow!("Windows display ID {} not found", self.cfg.display_id)
                })?;
            Some(screen.id.clone())
        } else {
            None
        };
        Ok(())
    }

    fn selected(&self, screen: &Screen) -> bool {
        let cfg = &self.cfg;
        if let Some(ids) = &cfg.displays {
            return ids.contains(&screen.id);
        }
        if !cfg.output.is_empty() {
            #[cfg(target_os = "windows")]
            return screen.matches_output(&cfg.output);
            #[cfg(not(target_os = "windows"))]
            return cfg.output == screen.name;
        }
        #[cfg(target_os = "windows")]
        if let Some(id) = &self.monitor {
            return id == &screen.id;
        }
        #[cfg(not(target_os = "windows"))]
        if cfg.display_id != 0 {
            return cfg.display_id == screen.native_id;
        }
        screen.primary
    }

    fn close(&mut self, index: usize, cx: &mut AsyncApp) -> Result<()> {
        let (screen, window) = self.windows.swap_remove(index);
        let removed = self.resources.platform.borrow_mut().remove(&screen);
        // 合成器可能已经在输出断开时关闭了图层表面。原生清理报错也要回收 GPUI 窗口。
        if cx.update(|cx| window.read(cx).is_err()) {
            return removed;
        }
        removed.and(window.update(cx, |_, window, _| window.remove_window()))
    }

    async fn sync(
        &mut self,
        cx: &mut AsyncApp,
        previous: Option<&Config>,
        startup: bool,
    ) -> Result<()> {
        let cfg = self.cfg.clone();
        let geometry = previous.is_some_and(|prev| !cfg.same_geometry(prev));
        let lock_changed = previous.is_some_and(|prev| prev.unlocked != cfg.unlocked);
        let recreate = cfg!(target_os = "linux") && (geometry || lock_changed);
        let mut positions = Vec::new();
        for index in (0..self.windows.len()).rev() {
            let (screen, handle) = &self.windows[index];
            let frame = cx.update(|cx| handle.read(cx).ok().map(|panel| panel.frame));
            if recreate
                || !self.screens.contains(screen)
                || !self.selected(screen)
                || frame.is_none()
            {
                if !geometry
                    && lock_changed
                    && let Some(frame) = frame
                {
                    positions.push((screen.clone(), frame));
                }
                self.close(index, cx)?;
            } else if let Some(prev) = previous {
                let policy = geometry
                    || lock_changed
                    || prev.style.elegant.show_in_taskbar != cfg.style.elegant.show_in_taskbar;
                handle.update(cx, |panel, window, cx| {
                    if geometry {
                        panel.frame = cfg.frame(screen);
                    }
                    if policy {
                        panel.apply(window, &cfg)?;
                    }
                    panel.change(cfg.clone(), false, cx);
                    Ok::<_, anyhow::Error>(())
                })??;
            }
        }
        for screen in &self.screens {
            // 打开窗口会让出主线程；取消时交给统一清理流程，不继续初始化其他屏幕。
            if self.updates.is_closed() {
                return Ok(());
            }
            if !self.selected(screen) || self.windows.iter().any(|(old, _)| old.id == screen.id) {
                continue;
            }
            let frame = positions
                .iter()
                .find(|(s, _)| s == screen)
                .map_or_else(|| cfg.frame(screen), |(_, frame)| *frame);
            let options = WindowOptions {
                titlebar: None,
                display_id: Some(screen.display_id),
                window_bounds: Some(WindowBounds::Windowed(frame)),
                window_background: WindowBackgroundAppearance::Transparent,
                focus: false,
                // 浮层始终不抢焦点，默认的后台 30 帧限制会让入场动画跳帧。
                // 只放宽非活动窗口的限制，静止时不请求帧，仍服从省电与温控策略。
                inactive_frame_interval: Some(Duration::from_micros(16_667)),
                is_movable: false,
                is_resizable: false,
                is_minimizable: false,
                app_id: Some("org.tarocchilive.arcana-world.overlay".into()),
                ..Default::default()
            };
            let options = self.resources.platform.borrow_mut().options(
                screen,
                frame,
                options,
                #[cfg(target_os = "linux")]
                !cfg.unlocked,
            )?;
            let set_title = options
                .titlebar
                .as_ref()
                .is_none_or(|bar| bar.title.is_none());
            let target = screen.clone();
            let resources = self.resources.clone();
            let initial = cfg.clone();
            let handle = cx
                .open_window(options, move |window, cx| {
                    if set_title {
                        window.set_window_title("Arcana World · 精美浮层 / Elegant overlay");
                    }
                    let panel = Panel::new(resources, target, frame, initial, startup);
                    // GPUI 在 open_window 返回前就会绘制；首次提交必须同时携带输入区。
                    panel.prepare(window);
                    cx.new(|_| panel)
                })
                .await?;
            self.windows.push((screen.clone(), handle));
            if let Some(err) = self.resources.error.take() {
                return Err(err);
            }
        }
        self.resources
            .platform
            .borrow_mut()
            .taskbar(!self.windows.is_empty() && cfg.style.elegant.show_in_taskbar)
    }

    fn idle_deadline(&self, now: Instant) -> Option<Instant> {
        let q = &self.cfg.style.elegant;
        (q.idle_hide_enabled && !self.cfg.unlocked)
            .then(|| now + Duration::from_secs(q.idle_hide_seconds))
    }

    async fn serve(&mut self, cx: &mut AsyncApp, ready: impl FnOnce()) -> Result<()> {
        self.sync(cx, None, true).await?;
        if self.updates.is_closed() {
            return Ok(());
        }
        let start = Instant::now();
        let mut ready = Some(ready);
        let mut capture = Capture::new(start)?;
        let mut poll = start;
        let mut shown: Option<Instant> = None;
        let mut received = None;
        let mut can_scroll = None;
        let mut pending: Option<(Config, Instant)> = None;
        let mut idle = self.idle_deadline(start);
        let mut wake = None;
        loop {
            if self.updates.is_closed() {
                return Ok(());
            }
            if let Some(err) = self.resources.error.take() {
                return Err(err);
            }
            let now = Instant::now();
            if now >= poll {
                let screens = cx.update(|cx| self.resources.platform.borrow_mut().screens(cx))?;
                if screens != self.screens
                    || cx.update(|cx| self.windows.iter().any(|(_, w)| w.read(cx).is_err()))
                {
                    self.screens = screens;
                    self.sync(cx, None, ready.is_some()).await?;
                    idle = self.idle_deadline(now);
                    can_scroll = None;
                }
                let placed = self.resources.platform.borrow_mut().ready()?;
                if placed && let Some(notify) = ready.take() {
                    // GPUI 在窗口映射前就会预绘制。等首轮原生放置完成后再开始计时，
                    // 避免字体加载、Wayland configure 或 GPU 初始化耗尽首条动效。
                    for (_, window) in &self.windows {
                        window.update(cx, |panel, _, cx| panel.placed(now, cx))?;
                    }
                    idle = self.idle_deadline(now);
                    notify();
                }
                ensure!(
                    ready.is_none() || start.elapsed() < Duration::from_secs(5),
                    "initial window placement timed out"
                );
                poll = now + Duration::from_millis(if placed { 500 } else { 16 });
            }
            let mut next = poll;
            if let Some((_, deadline)) = &pending {
                next = next.min(*deadline);
            } else if let Some(deadline) = idle {
                if now >= deadline {
                    idle = None;
                    for (_, window) in &self.windows {
                        window.update(cx, |panel, _, cx| panel.hide(cx))?;
                    }
                } else {
                    next = next.min(deadline);
                }
            }
            if let Some(deadline) = capture.tick(now, self.windows.first().map(|(_, h)| *h), cx)? {
                next = next.min(deadline);
            }
            // GPUI 的定时器由调度器持有到期；沿用更早的唤醒，不为每条输入新建定时器。
            let (alarm, timer) = wake.get_or_insert_with(|| {
                (
                    next,
                    cx.background_executor()
                        .timer(next.saturating_duration_since(Instant::now())),
                )
            });
            if next < *alarm {
                *alarm = next;
                *timer = cx
                    .background_executor()
                    .timer(next.saturating_duration_since(Instant::now()));
            }
            let update = future::or(async { self.updates.recv().await.ok() }, async {
                timer.await;
                None
            })
            .await;
            if self.updates.is_closed() {
                return Ok(());
            }
            let now = Instant::now();
            let (cfg, urgent) = if let Some(update) = update {
                let cfg = update?;
                if cfg == *self.cfg {
                    if pending.take().is_some() {
                        idle = self.idle_deadline(now);
                    }
                    continue;
                }
                let urgent = immediate(&self.cfg, &cfg)
                    || pending
                        .as_ref()
                        .is_some_and(|(p, _)| history_changed(p, &cfg));
                let quiet = received
                    .replace(now)
                    .is_none_or(|last| now.duration_since(last) >= Duration::from_millis(650));
                if !urgent && let Some(last) = shown {
                    let scroll = *can_scroll.get_or_insert_with(|| {
                        self.windows.iter().all(|(_, handle)| {
                            handle
                                .read_with(cx, |view, _| view.can_scroll())
                                .unwrap_or(false)
                        })
                    });
                    let deadline = cadence(&self.cfg, &cfg, last, now, scroll || quiet);
                    if now < deadline {
                        pending = Some((cfg, deadline));
                        continue;
                    }
                }
                pending = None;
                (cfg, urgent)
            } else {
                wake = None;
                if pending.as_ref().is_none_or(|(_, due)| now < *due) {
                    continue;
                }
                (pending.take().unwrap().0, false)
            };
            let old = std::mem::replace(&mut self.cfg, Rc::new(cfg));
            if urgent {
                #[cfg(target_os = "windows")]
                if old.displays != self.cfg.displays
                    || old.display_id != self.cfg.display_id
                    || old.output != self.cfg.output
                {
                    self.resolve_monitor()?;
                }
                self.sync(cx, Some(&old), false).await?;
            } else {
                // 普通消息不会改变位置、显示器或任务栏，无需重走原生窗口策略。
                for (_, window) in &self.windows {
                    if window.read_with(cx, |_, _| ()).is_ok() {
                        window
                            .update(cx, |panel, _, cx| panel.change(self.cfg.clone(), true, cx))?;
                    } else {
                        poll = now;
                    }
                }
            }
            let presented = Instant::now();
            can_scroll = None;
            shown = (!self.cfg.text.is_empty() && (!urgent || old.chat_messages.is_empty()))
                .then_some(presented);
            idle = self.idle_deadline(presented);
        }
    }
}

pub async fn run(
    cx: &mut AsyncApp,
    cfg: Config,
    updates: Receiver<Update>,
    list: bool,
    ready: impl FnOnce(),
    fonts: Arc<dyn PlatformTextSystem>,
) -> Result<Option<String>> {
    if !list && updates.is_closed() {
        return Ok(None);
    }
    let mut platform = cx.update(|cx| Platform::new(cx, list))?;
    let screens = cx.update(|cx| platform.screens(cx))?;
    let mut host = Controller {
        resources: Resources {
            platform: Rc::new(RefCell::new(platform)),
            fonts,
            images: Default::default(),
            error: Default::default(),
        },
        screens,
        updates,
        windows: Vec::new(),
        cfg: Rc::new(cfg),
        #[cfg(target_os = "windows")]
        monitor: None,
    };
    #[cfg(target_os = "windows")]
    host.resolve_monitor()?;
    if list {
        let displays: Vec<_> = host
            .screens
            .iter()
            .map(|s| Display {
                id: &s.id,
                name: &s.name,
                selected: host.selected(s),
            })
            .collect();
        return Ok(Some(serde_json::to_string(&displays)?));
    }
    // 部分窗口初始化失败时仍须逐个清理；后续清理错误不能覆盖首个失败原因。
    let mut outcome = host.serve(cx, ready).await;
    while !host.windows.is_empty() {
        outcome = outcome.and(host.close(0, cx));
    }
    outcome.and(host.resources.platform.borrow_mut().taskbar(false))?;
    Ok(None)
}
