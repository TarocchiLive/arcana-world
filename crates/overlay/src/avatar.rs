use gpui_kit::gpui;
use image::{DynamicImage, Frame, ImageFormat, ImageReader, Limits};
use reqwest::{Client, Url, redirect};
use std::{
    cell::RefCell,
    collections::HashMap,
    io::Cursor,
    rc::Rc,
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};
use tokio::{
    runtime::{Builder, Runtime},
    task::JoinHandle,
};

// 多屏共享解码结果；限制闲置图片的字节数，同时限制小图及失败记录的数量。
const CAPACITY: usize = 100 + 64 + CONCURRENCY;
const PIXEL_BUDGET: usize = 4 * 1024 * 1024;
const EDGE: u32 = 96;
const CONCURRENCY: usize = 3;
const MAX_BYTES: usize = 2 * 1024 * 1024;
const RETRY_AFTER: Duration = Duration::from_secs(60);

pub type Image = Arc<gpui::RenderImage>;

#[derive(Default)]
pub(crate) struct Images {
    cache: Rc<RefCell<Cache>>,
    clock: u64,
    downloader: Downloader,
}

#[derive(Default)]
struct Downloader {
    runtime: Option<Runtime>,
    client: Arc<OnceLock<Option<Client>>>,
}

#[derive(Default)]
struct Cache {
    entries: HashMap<Rc<str>, Entry>,
    pending: usize,
    generation: u64,
    bytes: usize,
}

struct Entry {
    used: u64,
    state: State,
}

enum State {
    Loading,
    Ready(Image),
    Failed(Instant),
}

impl Images {
    pub(crate) fn generation(&self) -> u64 {
        self.cache.borrow().generation
    }

    // 未就绪或不可用时让排版保留原文，头像则沿用昵称首字。
    pub(crate) fn get(&mut self, url: &str, cx: &mut gpui::App) -> Option<Image> {
        // 三种协议写法共用缓存；命中时不解析 URL，也不分配字符串。
        let key = image_key(url)?;
        let mut cache = self.cache.borrow_mut();
        self.clock += 1;
        if let Some(entry) = cache.entries.get_mut(key) {
            entry.used = self.clock;
            match &entry.state {
                State::Ready(image) => return Some(image.clone()),
                State::Loading => return None,
                State::Failed(at) if at.elapsed() < RETRY_AFTER => return None,
                State::Failed(_) => {}
            }
        }

        // 不排队积压已滚出屏幕的图片，任一请求完成后再按可见内容补位。
        if cache.pending >= CONCURRENCY {
            return None;
        }
        let key = cache.reserve(key);
        let task = self.downloader.start(&key);
        let state = if task.is_some() {
            State::Loading
        } else {
            State::Failed(Instant::now())
        };
        cache.entries.insert(
            key.clone(),
            Entry {
                used: self.clock,
                state,
            },
        );
        let task = task?;
        cache.pending += 1;
        let weak = Rc::downgrade(&self.cache);
        cx.spawn(async move |cx| {
            // 复用 GPUI 后台线程解码，网络线程不等待像素处理。
            let image = match task.await {
                Ok(Some(bytes)) => {
                    cx.background_executor()
                        .spawn(async move { decode(bytes) })
                        .await
                }
                _ => None,
            };
            let Some(cache) = weak.upgrade() else {
                return;
            };
            let mut cache = cache.borrow_mut();
            cache.pending -= 1;
            // 失败也释放了一个并发名额，需要唤醒同一快照里尚未请求的图片。
            cache.generation += 1;
            // 加载中的槽位不会被淘汰。先腾空间再发布新图，避免新图在首次绘制前被回收。
            let state = if let Some(image) = image {
                cache.bytes += image.as_bytes(0).unwrap().len();
                while cache.bytes > PIXEL_BUDGET {
                    if !cache.evict(true) {
                        break;
                    }
                }
                State::Ready(image)
            } else {
                State::Failed(Instant::now())
            };
            cache.entries.get_mut(&key).unwrap().state = state;
            drop(cache);
            cx.update(gpui::App::refresh_windows);
        })
        .detach();
        None
    }
}

impl Cache {
    fn reserve(&mut self, key: &str) -> Rc<str> {
        // 失败重试沿用原槽位；只淘汰已经完成且最久未使用的图片。
        if let Some((key, _)) = self.entries.remove_entry(key) {
            return key;
        }
        if self.entries.len() == CAPACITY {
            self.evict(false);
        }
        key.into()
    }

    fn evict(&mut self, pixels_only: bool) -> bool {
        // 布局持有的图片即使移除也不会释放像素，反而会在重排时再次下载。
        // 字节预算优先淘汰闲置图；槽位上限仍约束所有图片和失败记录。
        let oldest = self
            .entries
            .iter()
            .filter_map(|(key, entry)| {
                let busy = match &entry.state {
                    State::Ready(image) => {
                        let busy = Arc::strong_count(image) > 1;
                        if busy && pixels_only {
                            return None;
                        }
                        busy
                    }
                    State::Failed(_) if !pixels_only => false,
                    _ => return None,
                };
                Some(((busy, entry.used), key))
            })
            .min_by_key(|(rank, _)| *rank)
            .map(|(_, key)| key.clone());
        let Some(key) = oldest else {
            return false;
        };
        if let State::Ready(image) = self.entries.remove(&key).unwrap().state {
            self.bytes -= image.as_bytes(0).unwrap().len();
        }
        true
    }
}

impl Downloader {
    fn start(&mut self, key: &str) -> Option<JoinHandle<Option<Vec<u8>>>> {
        let url = cdn_url(key)?;
        if self.runtime.is_none() {
            self.runtime = Builder::new_multi_thread()
                .worker_threads(1)
                .max_blocking_threads(2)
                .thread_keep_alive(Duration::from_secs(2))
                .enable_all()
                .build()
                .ok();
        }
        let runtime = self.runtime.as_ref()?;
        let client = self.client.clone();
        Some(runtime.spawn(async move {
            // 首次读取系统根证书也放到后台，所有图片复用同一连接池。
            let client = client.get_or_init(http_client).as_ref()?;
            download(client, url).await
        }))
    }
}

impl Drop for Downloader {
    fn drop(&mut self) {
        // 窗口关闭时取消网络请求，不在主线程等待系统解析。
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
        }
    }
}

fn image_key(raw: &str) -> Option<&str> {
    if raw.len() > 2048 {
        return None;
    }
    let raw = raw.trim();
    let key = if let Some(key) = raw.strip_prefix("//") {
        key
    } else {
        let (scheme, key) = raw.split_once("://")?;
        if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
            return None;
        }
        key
    };
    (!key.is_empty()).then_some(key)
}

fn cdn_url(key: &str) -> Option<Url> {
    let url = Url::parse(&format!("https://{key}")).ok()?;
    let host = url.domain()?;
    let trusted = host == "hdslb.com"
        || host.ends_with(".hdslb.com")
        || host == "biliimg.com"
        || host.ends_with(".biliimg.com");
    (trusted
        && host.split('.').all(|label| {
            !label.is_empty()
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && url.fragment().is_none())
    .then_some(url)
}

fn http_client() -> Option<Client> {
    Client::builder()
        .https_only(true)
        .redirect(redirect::Policy::none())
        .pool_max_idle_per_host(1)
        .pool_idle_timeout(Duration::from_secs(15))
        .connect_timeout(Duration::from_secs(3))
        .timeout(Duration::from_secs(8))
        .build()
        .ok()
}

async fn download(client: &Client, url: Url) -> Option<Vec<u8>> {
    let mut response = client.get(url).send().await.ok()?;
    let size = response.content_length().unwrap_or_default();
    if !response.status().is_success() || size > MAX_BYTES as u64 {
        return None;
    }
    let mut bytes = Vec::with_capacity(size as usize);
    while let Some(chunk) = response.chunk().await.ok()? {
        if chunk.len() > MAX_BYTES - bytes.len() {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    Some(bytes)
}

fn decode(bytes: Vec<u8>) -> Option<Image> {
    // 不依赖 CDN 路径或扩展名，只解码首帧；分配像素缓冲前限制原图大小。
    let format = image::guess_format(&bytes).ok()?;
    if !matches!(
        format,
        ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::WebP | ImageFormat::Gif
    ) {
        return None;
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(2048);
    limits.max_image_height = Some(2048);
    limits.max_alloc = Some(32 * 1024 * 1024);
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits);
    let mut image = reader.decode().ok()?;
    // 在缩放前预乘透明度，避免透明底表情的边缘混入底色。
    let resize = image.width().max(image.height()) > EDGE;
    let premultiply = resize && image.color().has_alpha();
    if premultiply {
        let mut pixels = image.into_rgba8();
        for pixel in pixels.pixels_mut() {
            let alpha = u16::from(pixel[3]);
            for channel in &mut pixel.0[..3] {
                *channel = ((u16::from(*channel) * alpha + 127) / 255) as u8;
            }
        }
        image = DynamicImage::ImageRgba8(pixels);
    }
    if resize {
        image = image.thumbnail(EDGE, EDGE);
    }
    // GPUI 图集使用直通 BGRA，同一张图只在解码线程转换一次。
    let mut pixels = image.into_rgba8();
    for pixel in pixels.pixels_mut() {
        if premultiply && pixel[3] != 0 && pixel[3] != 255 {
            let alpha = u16::from(pixel[3]);
            for channel in &mut pixel.0[..3] {
                *channel = ((u16::from(*channel) * 255 + alpha / 2) / alpha).min(255) as u8;
            }
        }
        pixel.0.swap(0, 2);
    }
    Some(Arc::new(gpui::RenderImage::new([Frame::new(pixels)])))
}
