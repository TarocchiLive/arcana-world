use super::{Options, demo};
use crate::{Update, config::MAX_TEXT_BYTES};
use anyhow::{Context, Result, ensure};
use async_channel::Sender;
use std::{
    fmt::Write,
    io::{self, BufRead, Read},
    thread,
    time::{Duration, Instant},
};

pub(super) fn start(options: &mut Options, tx: Sender<Update>) -> Result<()> {
    let duration = options.duration;
    if !duration.is_zero() {
        let stop = tx.clone();
        thread::Builder::new()
            .name("overlay-timeout".into())
            .spawn(move || {
                thread::sleep(duration);
                stop.close();
            })?;
    }
    let cfg = &mut options.config;
    if options.demo {
        let mut demo = demo::Demo::load(cfg)?;
        let base = cfg.clone();
        demo.advance(cfg);
        let q = &cfg.style.elegant;
        let interval = if q.animation_enabled && !cfg.reduced_motion {
            1800.max(q.animation_duration_ms + 400)
        } else {
            1800
        };
        periodic(tx, Duration::from_millis(interval), move || {
            let mut cfg = base.clone();
            demo.advance(&mut cfg);
            Ok(cfg)
        })?;
    } else if options.clock {
        let base = cfg.clone();
        periodic(tx, Duration::from_secs(1), move || {
            let mut cfg = base.clone();
            let now = jiff::ZonedDateTime::now();
            write!(
                cfg.text,
                "\n{:02}:{:02}:{:02}",
                now.hour(),
                now.minute(),
                now.second()
            )?;
            ensure!(
                cfg.text.len() <= MAX_TEXT_BYTES,
                "text exceeds the 1 MiB rendering limit"
            );
            Ok(cfg)
        })?;
    } else if options.stdin {
        // 后续行只需要初始样式，不反复复制初始正文。
        let text = std::mem::take(&mut cfg.text);
        let base = cfg.clone();
        cfg.text = text;
        thread::Builder::new()
            .name("overlay-stdin".into())
            .spawn(move || {
                let mut input = io::stdin().lock();
                let mut buffer = Vec::new();
                while !tx.is_closed() {
                    match read_line(&mut input, &mut buffer) {
                        Ok(Some(text)) => {
                            let mut cfg = base.clone();
                            cfg.text = text;
                            let _ = tx.force_send(Ok(cfg));
                        }
                        // 独立模式 EOF 只停止输入。信号处理器仍持有发送端，保留最后一帧。
                        Ok(None) => break,
                        Err(err) => {
                            let _ = tx.force_send(Err(err.context("stdin")));
                            break;
                        }
                    }
                }
            })?;
    }
    Ok(())
}

fn periodic(
    tx: Sender<Update>,
    interval: Duration,
    mut next: impl FnMut() -> Update + Send + 'static,
) -> Result<()> {
    thread::Builder::new()
        .name("overlay-ticker".into())
        .spawn(move || {
            let mut due = Instant::now() + interval;
            loop {
                thread::sleep(due.saturating_duration_since(Instant::now()));
                if tx.is_closed() {
                    return;
                }
                let update = next();
                let failed = update.is_err();
                if tx.force_send(update).is_err() || failed {
                    return;
                }
                due += interval;
                if due <= Instant::now() {
                    due = Instant::now() + interval;
                }
            }
        })?;
    Ok(())
}

fn read_line(input: &mut impl BufRead, buffer: &mut Vec<u8>) -> Result<Option<String>> {
    buffer.clear();
    if input
        .take((MAX_TEXT_BYTES + 2) as u64)
        .read_until(b'\n', buffer)
        .context("read line")?
        == 0
    {
        return Ok(None);
    }
    if buffer.last() == Some(&b'\n') {
        buffer.pop();
    }
    if buffer.last() == Some(&b'\r') {
        buffer.pop();
    }
    ensure!(
        buffer.len() <= MAX_TEXT_BYTES,
        "text exceeds the 1 MiB rendering limit"
    );
    buffer.retain(|b| *b != 0);
    // 连续的无效字节只替换一次，与原标准输入文本修复行为一致。
    let mut text = String::with_capacity(buffer.len());
    let mut invalid = false;
    for chunk in buffer.utf8_chunks() {
        text.push_str(chunk.valid());
        if !chunk.invalid().is_empty() {
            if !invalid || !chunk.valid().is_empty() {
                text.push('\u{fffd}');
            }
            invalid = true;
        }
    }
    ensure!(
        text.len() <= MAX_TEXT_BYTES,
        "repaired text exceeds the 1 MiB rendering limit"
    );
    Ok(Some(text))
}
