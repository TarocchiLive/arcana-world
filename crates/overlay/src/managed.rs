use crate::{
    Mode, Update,
    config::Config,
    initialize,
    render::avatar::{CONCURRENCY, MAX_BYTES},
    run,
};
use anyhow::{Context, Result, anyhow, bail};
use arcana_bridge::{
    OVERLAY_LIMIT, OverlayDrop, OverlayFrame, hello, output, overlay_frame::Body, read_frame_opt,
    write_frame,
};
use async_channel::{Receiver, Sender, bounded};
use futures_lite::future;
use gpui_kit::gpui::BackgroundExecutor;
use std::{
    collections::HashMap,
    io::{self, Write},
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{Arc, Mutex, mpsc},
    thread,
    time::Duration,
};

fn write(out: &mut impl Write, body: Body) -> io::Result<()> {
    write_frame(out, &OverlayFrame { body: Some(body) }, OVERLAY_LIMIT)
}

// 素材与配置快照分流。只有输入线程和后台加载任务访问此表，不持锁等待管道或解码。
type Pending = Arc<Mutex<HashMap<Arc<str>, Sender<Vec<u8>>>>>;

#[derive(Clone)]
pub(crate) struct Assets {
    ready: Receiver<()>,
    requests: Sender<Body>,
    pending: Pending,
}

struct Request<'a> {
    id: Arc<str>,
    pending: &'a Pending,
}

impl Drop for Request<'_> {
    fn drop(&mut self) {
        // 发送失败、超时或任务取消时也要移除等待者，丢弃迟到的响应。
        self.pending.lock().unwrap().remove(&self.id);
    }
}

impl Assets {
    pub(crate) async fn load(
        &self,
        id: Arc<str>,
        executor: &BackgroundExecutor,
    ) -> Option<Vec<u8>> {
        // 首次预绘制早于窗口就绪。写线程写完 ready 后统一放行，才开始计算响应超时。
        let _ = self.ready.recv().await;
        let (reply, data) = bounded(1);
        let request = Request {
            id,
            pending: &self.pending,
        };
        self.pending
            .lock()
            .unwrap()
            .insert(request.id.clone(), reply);
        self.requests
            .try_send(Body::RequestAsset(request.id.to_string()))
            .ok()?;
        future::or(async { data.recv().await.ok() }, async {
            // 宿主的加载期限为 12 秒，另留管道传输时间。
            executor.timer(Duration::from_secs(15)).await;
            None
        })
        .await
    }
}

fn read(tx: &Sender<Update>, pending: &Pending) -> Result<()> {
    let mut input = io::stdin().lock();
    let mut buffer = Vec::new();
    while !tx.is_closed() {
        let Some(frame) = read_frame_opt::<OverlayFrame>(&mut input, &mut buffer, OVERLAY_LIMIT)?
        else {
            break;
        };
        match frame.body {
            Some(Body::Config(snapshot)) => {
                // 首份快照也走同一个槽位，初始化期间不积压历史状态。
                let _ = tx.force_send(Ok(Config::try_from(*snapshot)?));
            }
            Some(Body::Asset(asset)) => {
                // 空数据或超限时直接释放发送端，等待者会按加载失败处理。
                let reply = pending.lock().unwrap().remove(asset.id.as_str());
                if let Some(reply) = reply
                    && (1..=MAX_BYTES).contains(&asset.data.len())
                {
                    let _ = reply.try_send(asset.data);
                }
            }
            _ => bail!("expected overlay configuration or asset"),
        }
    }
    Ok(())
}

fn receive(tx: Sender<Update>, pending: Pending) {
    match read(&tx, &pending) {
        Ok(()) => {
            tx.close();
        }
        Err(error) => {
            // 错误不能和 EOF 一样直接关通道，否则控制器会优先取消并丢失诊断。
            let _ = tx.force_send(Err(error.context("read overlay frame")));
        }
    }
    pending.lock().unwrap().clear();
}

pub(crate) struct Events {
    events: Sender<Body>,
    pub(crate) assets: Assets,
}

impl Events {
    fn send(&self, body: Body) -> Result<()> {
        self.events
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
    let pending = events.assets.pending.clone();
    thread::Builder::new()
        .name("overlay-input".into())
        .spawn(move || receive(tx, pending))?;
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
        Body::Hello(hello("overlay-gpui", &["snapshot-v3", "drop-v1"])),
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
    let (events, pending) = bounded(4);
    let (ready, gate) = bounded(1);
    let (requests, assets) = bounded(CONCURRENCY);
    let transport = Events {
        events: events.clone(),
        assets: Assets {
            ready: gate,
            requests: requests.clone(),
            pending: Pending::default(),
        },
    };
    let (done, finished) = mpsc::sync_channel(1);
    let stop = tx.clone();
    thread::Builder::new()
        .name("overlay-output".into())
        .spawn(move || {
            let outcome = future::block_on(async {
                // 控制事件优先；素材请求独立限流，不能挤掉拖动和终态。
                while let Ok(body) = future::or(pending.recv(), assets.recv()).await {
                    let started = matches!(body, Body::Ready(_));
                    let terminal = matches!(body, Body::Stopped(_) | Body::Error(_));
                    write(&mut out, body)?;
                    if started {
                        ready.close();
                    }
                    if terminal {
                        break;
                    }
                }
                Ok::<_, io::Error>(())
            });
            stop.close();
            let _ = done.send(outcome);
        })?;
    // GPUI 失败后不再使用窗口状态；仅由独立写端向宿主发送终态。
    let result = catch_unwind(AssertUnwindSafe(|| render(tx, rx, transport)))
        .unwrap_or_else(|_| Err(anyhow!("GPUI initialization failed")));
    let sent = events.try_send(terminal(&result));
    drop(events);
    // 保留素材发送端直到写线程结束，避免它先观察到素材通道关闭而漏读终态。
    finished
        .recv_timeout(Duration::from_secs(1))
        .context("finish overlay event pipe")??;
    drop(requests);
    sent.map_err(|_| anyhow!("overlay event pipe stalled"))?;
    result
}
