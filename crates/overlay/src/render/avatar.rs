use crate::{Mode, managed::Assets};
use gpui_kit::gpui;
use image::{DynamicImage, Frame, ImageFormat, ImageReader, Limits};
use std::{
    cell::RefCell,
    collections::HashMap,
    io::Cursor,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

// 多屏共享解码结果；限制闲置图片的字节数，同时限制小图及失败记录的数量。
// 每条消息至多一张头像、两张物品图；表情另有全局上限。
const CAPACITY: usize = 100 * 3 + 64 + CONCURRENCY;
const PIXEL_BUDGET: usize = 4 * 1024 * 1024;
const EDGE: u32 = 96;
pub(crate) const CONCURRENCY: usize = 3;
pub(crate) const MAX_BYTES: usize = 2 * 1024 * 1024;
const RETRY_AFTER: Duration = Duration::from_secs(60);

pub type Image = Arc<gpui::RenderImage>;

pub(crate) struct Images {
    cache: Rc<RefCell<Cache>>,
    clock: u64,
    host: Option<Assets>,
}

#[derive(Default)]
struct Cache {
    entries: HashMap<Arc<str>, Entry>,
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
    pub(crate) fn new(mode: &Mode) -> Self {
        Self {
            cache: Default::default(),
            clock: 0,
            host: match mode {
                Mode::Managed(events) => Some(events.assets.clone()),
                // 独立模式不联网，所有图片按不可用处理。
                Mode::Standalone | Mode::List => None,
            },
        }
    }

    pub(crate) fn generation(&self) -> u64 {
        self.cache.borrow().generation
    }

    // 未就绪或不可用时让排版保留原文，头像则沿用昵称首字。
    pub(crate) fn get(&mut self, key: &str, cx: &mut gpui::App) -> Option<Image> {
        // 宿主分配的素材标识原样用于缓存和请求，不解释其内容。
        if key.is_empty() || key.len() > 2048 {
            return None;
        }
        let host = self.host.as_ref()?;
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
        // 管道读写与像素处理都在 GPUI 后台执行，互不阻塞。
        let task = {
            let host = host.clone();
            let key = key.clone();
            let timer = cx.background_executor().clone();
            cx.background_executor()
                .spawn(async move { decode(host.load(key, &timer).await?) })
        };
        cache.entries.insert(
            key.clone(),
            Entry {
                used: self.clock,
                state: State::Loading,
            },
        );
        cache.pending += 1;
        let weak = Rc::downgrade(&self.cache);
        cx.spawn(async move |cx| {
            let image = task.await;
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
    fn reserve(&mut self, key: &str) -> Arc<str> {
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

fn decode(bytes: Vec<u8>) -> Option<Image> {
    // 只解码首帧；分配像素缓冲前限制原图大小。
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
