use crate::{
    avatar::Image,
    config::Color,
    drawing::{Ink, Paint, Rect},
    panel::Panel,
};
use anyhow::{Context, Result};
use gpui_kit::gpui::{self, AsyncApp, WindowHandle};
use image::{ImageFormat, RgbaImage};
use std::{
    collections::HashMap,
    env,
    fs::{self, File},
    io::Write,
    path::PathBuf,
    time::{Duration, Instant},
};
use tiny_skia::{
    FillRule, FilterQuality, GradientStop, LinearGradient, Mask, Paint as Brush, Path, PathBuilder,
    Pattern, Pixmap, PixmapMut, PixmapPaint, Point, Shader, SpreadMode, Stroke, Transform,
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
                s.next = now + Duration::from_millis(33);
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

// GPUI 的窗口读回仅对测试开放，且 Linux 窗口没有实现。只在截图时重放面板图元，
// 不读取桌面，也不在两次截图之间保留像素、字形或图片引用。
pub(crate) fn composite(
    width: f32,
    height: f32,
    scale: f32,
    fonts: &dyn gpui::PlatformTextSystem,
    paint: impl FnOnce(&mut Snapshot<'_>),
) -> Result<RgbaImage> {
    let width = (width * scale).ceil() as u32;
    let height = (height * scale).ceil() as u32;
    let mut frame = Snapshot {
        pixels: Pixmap::new(width, height).context("invalid overlay capture dimensions")?,
        scale,
        fonts,
        opacity: 1.,
        clip: None,
        glyphs: HashMap::new(),
        images: HashMap::new(),
        scratch: Vec::new(),
    };
    paint(&mut frame);
    RgbaImage::from_raw(width, height, frame.pixels.take_demultiplied())
        .context("invalid overlay capture buffer")
}

pub(crate) struct Snapshot<'a> {
    pixels: Pixmap,
    scale: f32,
    fonts: &'a dyn gpui::PlatformTextSystem,
    opacity: f32,
    clip: Option<Mask>,
    glyphs: HashMap<gpui::RenderGlyphParams, Option<Glyph>>,
    images: HashMap<gpui::ImageId, Pixmap>,
    scratch: Vec<u8>,
}

struct Glyph {
    offset: gpui::Point<gpui::DevicePixels>,
    bitmap: Bitmap,
}

enum Bitmap {
    Mono(Mask),
    Emoji(Pixmap),
}

impl Snapshot<'_> {
    pub(crate) fn opacity(&mut self, alpha: f32) {
        self.opacity = alpha;
    }

    pub(crate) fn clip(&mut self, bounds: Rect) {
        let mut mask = Mask::new(self.pixels.width(), self.pixels.height()).unwrap();
        if let Some(rect) = self.device_rect(bounds) {
            mask.fill_path(
                &PathBuilder::from_rect(rect),
                FillRule::Winding,
                false,
                Transform::identity(),
            );
        }
        self.clip = Some(mask);
    }

    fn device_rect(&self, bounds: Rect) -> Option<tiny_skia::Rect> {
        // 与 GPUI 一样对齐两端，恰好半像素时向零取整。
        let snap = |v: gpui::Pixels| {
            let v = f32::from(v) * self.scale;
            (v.abs() - 0.5).ceil().copysign(v)
        };
        tiny_skia::Rect::from_ltrb(
            snap(bounds.left()),
            snap(bounds.top()),
            snap(bounds.right()),
            snap(bounds.bottom()),
        )
        .filter(|r| r.width() > 0. && r.height() > 0.)
    }
}

impl Paint for Snapshot<'_> {
    fn quad(&mut self, bounds: Rect, radius: f32, color: Color, alpha: f32) {
        let Some(rect) = self.device_rect(bounds) else {
            return;
        };
        let mut paint = Brush::default();
        paint.set_color(rgba(color, alpha * self.opacity));
        self.pixels.fill_path(
            &rounded(rect, radius * self.scale),
            &paint,
            FillRule::Winding,
            Transform::identity(),
            self.clip.as_ref(),
        );
    }

    fn border(&mut self, bounds: Rect, radius: f32, start: Color, end: Color, alpha: f32) {
        let Some(rect) = self.device_rect(bounds) else {
            return;
        };
        let alpha = alpha * self.opacity;
        let paint = gradient(
            Point::from_xy(rect.left(), rect.top()),
            Point::from_xy(rect.right(), rect.bottom()),
            rgba(start, alpha),
            rgba(end, alpha * 0.35),
        );
        self.pixels.stroke_path(
            &rounded(rect, radius * self.scale),
            &paint,
            &Stroke {
                width: self.scale,
                ..Default::default()
            },
            Transform::identity(),
            self.clip.as_ref(),
        );
    }

    fn glyph(
        &mut self,
        origin: gpui::Point<gpui::Pixels>,
        font: gpui::FontId,
        id: gpui::GlyphId,
        size: gpui::Pixels,
        ink: Ink,
    ) {
        let emoji = matches!(ink, Ink::Emoji);
        // 彩色字形只用整像素；普通字形保留 GPUI 的亚像素位置变体。
        let axis = |v: gpui::Pixels, variants: u8| {
            let n = if emoji { 1 } else { i32::from(variants) };
            let q = (f32::from(v) * self.scale * n as f32 - 0.5).ceil() as i32;
            (q.div_euclid(n), q.rem_euclid(n) as u8)
        };
        let (x, sx) = axis(origin.x, gpui::SUBPIXEL_VARIANTS_X);
        let (y, sy) = axis(origin.y, gpui::SUBPIXEL_VARIANTS_Y);
        let dilation = match ink {
            Ink::Emoji => 0,
            Ink::Solid(color, _) | Ink::Gradient { start: color, .. } => self
                .fonts
                .glyph_dilation_for_color(gpui::rgb(color.0).into()),
        };
        let params = gpui::RenderGlyphParams {
            font_id: font,
            glyph_id: id,
            font_size: size,
            subpixel_variant: gpui::point(sx, sy),
            scale_factor: self.scale,
            is_emoji: emoji,
            subpixel_rendering: false,
            dilation,
        };
        let Some(glyph) = self.glyphs.entry(params).or_insert_with_key(|key| {
            let bounds = self.fonts.glyph_raster_bounds(key).ok()?;
            if bounds.size.width.0 == 0 || bounds.size.height.0 == 0 {
                return None;
            }
            let (size, bytes) = self.fonts.rasterize_glyph(key, bounds).ok()?;
            let bitmap = if key.is_emoji {
                Bitmap::Emoji(bgra(size, &bytes))
            } else {
                let size = tiny_skia::IntSize::from_wh(size.width.0 as u32, size.height.0 as u32)?;
                Bitmap::Mono(Mask::from_vec(bytes, size)?)
            };
            Some(Glyph {
                offset: bounds.origin,
                bitmap,
            })
        }) else {
            return;
        };
        let x = x + glyph.offset.x.0;
        let y = y + glyph.offset.y.0;
        // 描边多次使用同一字形蒙版；着色只需要一块可复用的单字临时缓冲。
        let mut scratch;
        let sprite = match &glyph.bitmap {
            Bitmap::Emoji(pixels) => pixels.as_ref(),
            Bitmap::Mono(mask) => {
                let (w, h) = (mask.width(), mask.height());
                self.scratch.clear();
                self.scratch.resize(mask.data().len() * 4, 0);
                scratch = PixmapMut::from_bytes(&mut self.scratch, w, h).unwrap();
                let paint = match ink {
                    Ink::Solid(color, alpha) => Brush {
                        shader: Shader::SolidColor(rgba(color, alpha)),
                        ..Default::default()
                    },
                    Ink::Gradient {
                        start,
                        end,
                        left,
                        width,
                    } => {
                        let left = left * self.scale - x as f32;
                        gradient(
                            Point::from_xy(left, 0.),
                            Point::from_xy(left + width * self.scale, 0.),
                            rgba(start, 1.),
                            rgba(end, 1.),
                        )
                    }
                    Ink::Emoji => unreachable!(),
                };
                scratch.fill_rect(
                    tiny_skia::Rect::from_xywh(0., 0., w as f32, h as f32).unwrap(),
                    &paint,
                    Transform::identity(),
                    Some(mask),
                );
                scratch.as_ref()
            }
        };
        self.pixels.draw_pixmap(
            x,
            y,
            sprite,
            &PixmapPaint {
                opacity: self.opacity,
                ..Default::default()
            },
            Transform::identity(),
            self.clip.as_ref(),
        );
    }

    fn image(&mut self, bounds: Rect, image: &Image, round: bool) {
        let Some(rect) = self.device_rect(bounds) else {
            return;
        };
        let src = self
            .images
            .entry(image.id)
            .or_insert_with(|| bgra(image.size(0), image.as_bytes(0).unwrap()));
        let (w, h) = (src.width() as f32, src.height() as f32);
        let (mut sx, mut sy) = (rect.width() / w, rect.height() / h);
        if round {
            sx = sx.max(sy);
            sy = sx;
        }
        let x = rect.left() + (rect.width() - w * sx) / 2.;
        let y = rect.top() + (rect.height() - h * sy) / 2.;
        let shader = Pattern::new(
            src.as_ref(),
            SpreadMode::Pad,
            FilterQuality::Bilinear,
            self.opacity,
            Transform::from_row(sx, 0., 0., sy, x, y),
        );
        self.pixels.fill_path(
            &rounded(rect, if round { rect.width() / 2. } else { 0. }),
            &Brush {
                shader,
                ..Default::default()
            },
            FillRule::Winding,
            Transform::identity(),
            self.clip.as_ref(),
        );
    }
}

// GPUI 的图片和彩色字形均为直通 BGRA，tiny-skia 使用预乘 RGBA。
fn bgra(size: gpui::Size<gpui::DevicePixels>, bytes: &[u8]) -> Pixmap {
    let mut dst = Pixmap::new(size.width.0 as u32, size.height.0 as u32).unwrap();
    for (pixel, &[b, g, r, a]) in dst.pixels_mut().iter_mut().zip(bytes.as_chunks::<4>().0) {
        *pixel = tiny_skia::ColorU8::from_rgba(r, g, b, a).premultiply();
    }
    dst
}

fn rgba(color: Color, alpha: f32) -> tiny_skia::Color {
    let [_, r, g, b] = color.0.to_be_bytes();
    tiny_skia::Color::from_rgba8(r, g, b, (255. * alpha).round() as u8)
}

fn gradient(
    from: Point,
    to: Point,
    start: tiny_skia::Color,
    end: tiny_skia::Color,
) -> Brush<'static> {
    let shader = LinearGradient::new(
        from,
        to,
        vec![GradientStop::new(0., start), GradientStop::new(1., end)],
        SpreadMode::Pad,
        Transform::identity(),
    )
    .unwrap();
    Brush {
        shader,
        ..Default::default()
    }
}

fn rounded(rect: tiny_skia::Rect, radius: f32) -> Path {
    if radius == 0. {
        return PathBuilder::from_rect(rect);
    }
    let (x, y, r, b) = (rect.left(), rect.top(), rect.right(), rect.bottom());
    let radius = radius.min(rect.width().min(rect.height()) / 2.);
    let k = radius * 0.448;
    let mut p = PathBuilder::new();
    p.move_to(x + radius, y);
    p.line_to(r - radius, y);
    p.cubic_to(r - k, y, r, y + k, r, y + radius);
    p.line_to(r, b - radius);
    p.cubic_to(r, b - k, r - k, b, r - radius, b);
    p.line_to(x + radius, b);
    p.cubic_to(x + k, b, x, b - k, x, b - radius);
    p.line_to(x, y + radius);
    p.cubic_to(x, y + k, x + k, y, x + radius, y);
    p.close();
    p.finish().unwrap()
}
