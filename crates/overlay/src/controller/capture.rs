use crate::window::panel::Panel;
use anyhow::Result;
use gpui_kit::gpui::{AsyncApp, WindowHandle};
use image::ImageFormat;
use std::{
    env,
    fs::{self, File},
    io::Write,
    path::PathBuf,
    time::{Duration, Instant},
};

pub struct Capture {
    start: Instant,
    single: Option<PathBuf>,
    sequence: Option<Sequence>,
}

struct Sequence {
    next: Instant,
    path: PathBuf,
    timeline: File,
    frame: u64,
}

impl Capture {
    pub fn new(start: Instant) -> Result<Self> {
        let path = |key| {
            env::var_os(key)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        };
        let single = path("ARCANA_OVERLAY_CAPTURE");
        let sequence = if let Some(path) = path("ARCANA_OVERLAY_CAPTURE_DIR") {
            fs::create_dir_all(&path)?;
            let timeline = File::create(path.join("timestamps.jsonl"))?;
            Some(Sequence {
                path,
                timeline,
                next: start,
                frame: 0,
            })
        } else {
            None
        };
        Ok(Self {
            start,
            single,
            sequence,
        })
    }

    pub fn tick(
        &mut self,
        now: Instant,
        handle: Option<WindowHandle<Panel>>,
        cx: &mut AsyncApp,
    ) -> Result<Option<Instant>> {
        let deadline = self.start + Duration::from_secs(14);
        let single = self.single.is_some() && now >= deadline;
        let sequence = self.sequence.as_ref().is_some_and(|s| now >= s.next);
        if (single || sequence)
            && let Some(handle) = handle
        {
            // 首次映射、DPI 切换或配置刚送达时等下一次提交，不混用新旧布局。
            let Some(frame) =
                handle.read_with(cx, |view, _| view.presented().then(|| view.capture()))?
            else {
                return Ok(Some(now + Duration::from_millis(16)));
            };
            let frame = frame?;
            if single && let Some(path) = self.single.take() {
                frame.save_with_format(path, ImageFormat::Png)?;
            }
            if sequence && let Some(s) = &mut self.sequence {
                let file = format!("frame-{:06}.png", s.frame);
                frame.save_with_format(s.path.join(&file), ImageFormat::Png)?;
                writeln!(
                    s.timeline,
                    "{{\"file\":\"{file}\",\"time_ns\":{}}}",
                    (now - self.start).as_nanos()
                )?;
                s.frame += 1;
                // 大画幅编码可能超过帧间隔。过期的定时器会让控制循环连续就绪，
                // 必须把执行权交回窗口线程，才能呈现下一帧动效和异步图片。
                s.next = (now + Duration::from_millis(33))
                    .max(Instant::now() + Duration::from_millis(1));
            }
        }
        if handle.is_none() {
            return Ok(None);
        }
        Ok(self
            .single
            .as_ref()
            .map(|_| deadline)
            .into_iter()
            .chain(self.sequence.as_ref().map(|s| s.next))
            .min())
    }
}
