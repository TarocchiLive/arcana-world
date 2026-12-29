use crate::{Mode, Update, config::Config, initialize, run};
use anyhow::{Context, Result, anyhow, bail};
use arcana_bridge::{
    OVERLAY_LIMIT, OverlayDrop, OverlayFrame, hello, output, overlay_frame::Body, read_frame_opt,
    write_frame,
};
use async_channel::{Receiver, Sender};
use std::{
    io::{self, Read, Write},
    panic::{AssertUnwindSafe, catch_unwind},
    sync::mpsc::{self, SyncSender},
    thread,
    time::Duration,
};

fn write(out: &mut impl Write, body: Body) -> io::Result<()> {
    write_frame(out, &OverlayFrame { body: Some(body) }, OVERLAY_LIMIT)
}

fn read(input: &mut impl Read, buffer: &mut Vec<u8>) -> Result<Option<Config>> {
    let Some(frame) = read_frame_opt::<OverlayFrame>(input, buffer, OVERLAY_LIMIT)? else {
        return Ok(None);
    };
    let Some(Body::Config(snapshot)) = frame.body else {
        bail!("expected overlay configuration");
    };
    Config::try_from(*snapshot).map(Some)
}

fn receive(tx: Sender<Update>) {
    let mut input = io::stdin().lock();
    let mut buffer = Vec::new();
    while !tx.is_closed() {
        match read(&mut input, &mut buffer) {
            Ok(Some(cfg)) => {
                // 首份快照也走同一个槽位，初始化期间不积压历史状态。
                let _ = tx.force_send(Ok(cfg));
            }
            Ok(None) => {
                tx.close();
                return;
            }
            Err(error) => {
                // 错误不能和 EOF 一样直接关通道，否则控制器会优先取消并丢失诊断。
                let _ = tx.force_send(Err(error.context("read overlay snapshot")));
                return;
            }
        }
    }
}

pub(crate) struct Events(SyncSender<Body>);

impl Events {
    fn send(&self, body: Body) -> Result<()> {
        self.0
            .try_send(body)
            .map_err(|_| anyhow!("overlay event pipe unavailable or stalled"))
    }

    pub fn ready(&self) -> Result<()> {
        self.send(Body::Ready(true))
    }

    pub fn moved(&self, id: u64, x: f32, y: f32) -> Result<()> {
        self.send(Body::Drop(OverlayDrop {
            id,
            x: x.into(),
            y: y.into(),
        }))
    }
}

fn render(tx: Sender<Update>, rx: Receiver<Update>, events: Events) -> Result<()> {
    thread::Builder::new()
        .name("overlay-input".into())
        .spawn(move || receive(tx))?;
    // 首帧等待也可被信号和管道关闭打断；超时后不让失联的父进程留下空闲窗口进程。
    let initial = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()?
        .block_on(async { tokio::time::timeout(Duration::from_secs(10), rx.recv()).await })
        .context("initial overlay configuration timed out")?;
    let Ok(initial) = initial else {
        return Ok(());
    };
    run(initial?, rx, Mode::Managed(events))?;
    Ok(())
}

fn terminal(outcome: &Result<()>) -> Body {
    match outcome {
        Ok(()) => Body::Stopped(true),
        Err(error) => {
            let mut text = format!("{error:#}");
            text.truncate(text.floor_char_boundary(8 * 1024));
            Body::Error(text)
        }
    }
}

pub fn serve() -> Result<()> {
    let mut out = output()?;
    write(
        &mut out,
        Body::Hello(hello("overlay-gpui", &["snapshot-v1", "drop-v1"])),
    )?;
    let (tx, rx) = match initialize() {
        Ok(channels) => channels,
        Err(error) => {
            let result = Err(error);
            write(&mut out, terminal(&result))?;
            return result;
        }
    };
    // 可靠事件不能被下一份快照覆盖。单写线程保证先就绪、再拖动、最后退出；
    // 宿主不再读管道时既不阻塞 GPUI，也不让退出等待全局 stdout 锁。
    let (events, pending) = mpsc::sync_channel(4);
    let (done, finished) = mpsc::sync_channel(1);
    let stop = tx.clone();
    thread::Builder::new()
        .name("overlay-output".into())
        .spawn(move || {
            let outcome = (|| {
                for body in pending {
                    let terminal = matches!(body, Body::Stopped(_) | Body::Error(_));
                    write(&mut out, body)?;
                    if terminal {
                        break;
                    }
                }
                Ok::<_, io::Error>(())
            })();
            stop.close();
            let _ = done.send(outcome);
        })?;
    // GPUI 失败后不再使用窗口状态；仅由独立写端向宿主发送终态。
    let result = catch_unwind(AssertUnwindSafe(|| render(tx, rx, Events(events.clone()))))
        .unwrap_or_else(|_| Err(anyhow!("GPUI initialization failed")));
    let sent = events.try_send(terminal(&result));
    drop(events);
    finished
        .recv_timeout(Duration::from_secs(1))
        .context("finish overlay event pipe")??;
    sent.map_err(|_| anyhow!("overlay event pipe stalled"))?;
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_partial_and_wrong_direction_frames_but_accepts_clean_eof() {
        let mut buf = Vec::new();
        let mut input = Vec::new();
        write(&mut input, Body::Ready(true)).unwrap();
        assert!(read(&mut input.as_slice(), &mut buf).is_err());
        assert!(read(&mut &input[..input.len() - 1], &mut buf).is_err());
        assert!(read(&mut &input[..0], &mut buf).unwrap().is_none());
    }
}
