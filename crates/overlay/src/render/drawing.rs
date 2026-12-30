//! 屏幕和按需截图共用一套逻辑坐标。正常绘制只提交图元、字形和原始图片。
use super::{
    avatar::Image,
    layout::{Layout, Span, Text, Treatment},
};
use crate::config::{Color, Style};
use gpui_kit::gpui::{
    Bounds, ContentMask, FontId, GlyphId, Hsla, PathBuilder, Pixels, Point, Window, fill,
    linear_color_stop, linear_gradient, point, px, rgb, size,
};

pub(crate) type Rect = Bounds<Pixels>;

#[derive(Clone, Copy)]
pub(crate) enum Ink {
    Emoji,
    Solid(Color, f32),
    Gradient {
        start: Color,
        end: Color,
        left: f32,
        width: f32,
    },
}

pub(crate) trait Paint {
    fn quad(&mut self, bounds: Rect, radius: f32, color: Color, alpha: f32);
    fn border(&mut self, bounds: Rect, radius: f32, start: Color, end: Color, alpha: f32);
    fn glyph(&mut self, origin: Point<Pixels>, font: FontId, id: GlyphId, size: Pixels, ink: Ink);
    fn image(&mut self, bounds: Rect, image: &Image, round: bool);
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
}

fn tint(color: Color, alpha: f32) -> Hsla {
    Hsla::from(rgb(color.0)).opacity(alpha)
}

impl Paint for Window {
    fn quad(&mut self, bounds: Rect, radius: f32, color: Color, alpha: f32) {
        self.paint_quad(fill(bounds, tint(color, alpha)).corner_radii(px(radius)));
    }

    fn border(&mut self, bounds: Rect, radius: f32, start: Color, end: Color, alpha: f32) {
        let (l, r, t, b) = (bounds.left(), bounds.right(), bounds.top(), bounds.bottom());
        let d = px(radius);
        let mut path = PathBuilder::stroke(px(1.));
        path.move_to(point(l + d, t));
        for (a, corner) in [
            (point(r - d, t), point(r, t + d)),
            (point(r, b - d), point(r - d, b)),
            (point(l + d, b), point(l, b - d)),
            (point(l, t + d), point(l + d, t)),
        ] {
            path.line_to(a);
            if radius > 0. {
                path.arc_to(point(d, d), px(0.), false, true, corner);
            }
        }
        path.close();
        let angle = 90.
            + bounds
                .size
                .height
                .as_f32()
                .atan2(bounds.size.width.as_f32())
                .to_degrees();
        if let Ok(path) = path.build() {
            self.paint_path(
                path,
                linear_gradient(
                    angle,
                    linear_color_stop(tint(start, alpha), 0.),
                    linear_color_stop(tint(end, alpha * 0.35), 1.),
                ),
            );
        }
    }

    fn glyph(&mut self, origin: Point<Pixels>, font: FontId, id: GlyphId, size: Pixels, ink: Ink) {
        match ink {
            Ink::Emoji => {
                let _ = self.paint_emoji(origin, font, id, size);
            }
            Ink::Solid(color, alpha) => {
                let _ = self.paint_glyph(origin, font, id, size, tint(color, alpha));
            }
            Ink::Gradient {
                start,
                end,
                left,
                width,
            } => {
                // 单次字形绘制只接受纯色。按设备列裁剪同一图集字形，颜色相同的相邻列合并，
                // 使渐变跨过字形边界，并保留斜体外伸和组合符；只对启用渐变的最新消息执行。
                let scale = self.scale_factor();
                let clip = self.content_mask().bounds;
                let bounds = self.text_system().bounding_box(font, size) + origin;
                let first = (bounds.left().max(clip.left()).as_f32() * scale).floor() as i32 - 1;
                let last = (bounds.right().min(clip.right()).as_f32() * scale).ceil() as i32 + 1;
                let [_, r, g, b] = start.0.to_be_bytes();
                let [_, rr, gg, bb] = end.0.to_be_bytes();
                let color = |x: i32| {
                    let t = (((x as f32 + 0.5) / scale - left) / width).clamp(0., 1.);
                    let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
                    u32::from_be_bytes([0, mix(r, rr), mix(g, gg), mix(b, bb)])
                };
                let mut x = first;
                while x < last {
                    let value = color(x);
                    let mut next = x + 1;
                    while next < last && color(next) == value {
                        next += 1;
                    }
                    let bounds = rect(
                        x as f32 / scale,
                        clip.top().as_f32(),
                        (next - x) as f32 / scale,
                        clip.size.height.as_f32(),
                    );
                    self.with_content_mask(Some(ContentMask { bounds }), |window| {
                        let _ = window.paint_glyph(origin, font, id, size, rgb(value).into());
                    });
                    x = next;
                }
            }
        }
    }

    fn image(&mut self, bounds: Rect, image: &Image, round: bool) {
        let (source, radius) = if round {
            let s = image.size(0);
            let side = bounds.size.width;
            let ratio = side.as_f32() / s.width.0.min(s.height.0) as f32;
            let w = px(s.width.0 as f32 * ratio);
            let h = px(s.height.0 as f32 * ratio);
            (
                Bounds::new(bounds.center() - point(w / 2., h / 2.), size(w, h)),
                side / 2.,
            )
        } else {
            (bounds, px(0.))
        };
        let _ = self.paint_image(bounds, source, radius.into(), image.clone(), 0, false);
    }
}

pub(crate) fn background(p: &mut impl Paint, bounds: Rect, style: &Style, unlocked: bool) {
    let q = &style.elegant;
    let (x, y) = (bounds.left().as_f32(), bounds.top().as_f32());
    let (w, h) = (bounds.size.width.as_f32(), bounds.size.height.as_f32());
    let pad = 5_f32.min(w.min(h) * 0.2);
    let inset = |d: f32, offset: f32| rect(x + d, y + d + offset, w - 2. * d, h - 2. * d);
    let radius = q.corner_radius.min(w.min(h) * 0.5 - pad);
    let alpha = style.background_alpha;
    if alpha > 0. {
        if q.shadow_strength > 0. {
            for i in 0..5 {
                let d = i as f32 * pad / 5.;
                p.quad(
                    inset(d, 2.),
                    radius + pad - d,
                    Color(0),
                    alpha * q.shadow_strength * (i + 1) as f32 / 85.,
                );
            }
        }
        p.quad(inset(pad, 0.), radius, style.colors.background, alpha);
        if q.border_alpha > 0. {
            p.border(
                inset(pad, 0.),
                radius,
                q.accent_start,
                q.accent_end,
                alpha * q.border_alpha,
            );
        }
    }
    if unlocked {
        p.quad(
            rect(x + w / 2. - 12., y + 8., 24., 2.),
            1.,
            q.accent_end,
            1.,
        );
    }
}

fn text(p: &mut impl Paint, text: &Text, x: f32, center: f32, ink: Ink, edge: f32) {
    let line = &text.layout;
    let baseline = center + (line.ascent - line.descent).as_f32() / 2.;
    let start = point(px(x), px(baseline));
    // 先画整段描边，避免后一个字的阴影盖住前一个字。彩色表情保持原色。
    if edge > 0. {
        for run in &line.runs {
            for glyph in &run.glyphs {
                if glyph.is_emoji {
                    continue;
                }
                for (dx, dy) in [(-edge, 0.), (edge, 0.), (0., -edge), (0., edge)] {
                    p.glyph(
                        start + glyph.position + point(px(dx), px(dy)),
                        run.font_id,
                        glyph.id,
                        line.font_size,
                        Ink::Solid(Color(0), 0.22),
                    );
                }
            }
        }
    }
    for run in &line.runs {
        for glyph in &run.glyphs {
            p.glyph(
                start + glyph.position,
                run.font_id,
                glyph.id,
                line.font_size,
                if glyph.is_emoji { Ink::Emoji } else { ink },
            );
        }
    }
}

pub(crate) struct Message<'a> {
    pub layout: &'a Layout,
    pub avatar: Option<&'a Image>,
    pub fallback: Color,
    pub role: u8,
    pub latest: bool,
}

impl Message<'_> {
    pub fn paint(&self, p: &mut impl Paint, style: &Style, bounds: Rect, scale: f32) {
        let layout = self.layout;
        let q = &style.elegant;
        let left = bounds.left().as_f32() + layout.inset;
        let top = bounds.top().as_f32() + layout.inset;
        let light = style.colors.background.light();
        let accent = match layout.treatment {
            Treatment::Product | Treatment::PaidMessage => {
                let accent = style.colors.foreground(self.role);
                let radius = (layout.line_height * 0.6).min(layout.height / 2.);
                // 用户自选的浅色也要衬得住白字。
                p.quad(bounds, radius, accent, 1.);
                if accent.light() {
                    p.quad(bounds, radius, Color(0), 0.32);
                }
                Color(0xffffff)
            }
            Treatment::Notice => {
                if light {
                    Color(0x176392)
                } else {
                    Color(0x93d9ff)
                }
            }
            _ => style.colors.foreground(self.role),
        };
        let side = layout.avatar_size;
        let first = top
            + if layout.is_card() {
                layout.line_height
            } else {
                layout.line_height.max(side)
            } / 2.;
        let product_center = first + layout.step / 2.;
        let solid = |color| Ink::Solid(color, 1.);
        if side > 0. {
            let center = if matches!(layout.treatment, Treatment::Product) {
                product_center
            } else {
                first
            };
            let avatar = rect(left, center - side / 2., side, side);
            if let Some(image) = self.avatar {
                p.image(avatar, image, true);
            } else {
                let initial_ink = if self.fallback.light() {
                    Color(0x161822)
                } else {
                    Color(0xffffff)
                };
                p.quad(avatar, side / 2., self.fallback, 1.);
                if let Some(initial) = &layout.initial {
                    text(
                        p,
                        initial,
                        left + (side - initial.layout.width.as_f32()) / 2.,
                        center,
                        solid(initial_ink),
                        0.,
                    );
                }
            }
        }
        let color = if matches!(layout.treatment, Treatment::Notice) {
            style.colors.text
        } else {
            accent
        };
        let nickname = if layout.is_card() {
            Ink::Solid(Color(0xffffff), 0.8)
        } else if accent != style.colors.text {
            solid(accent)
        } else if light {
            solid(Color(0x127340))
        } else {
            solid(Color(0x80e5af))
        };
        let gradient = matches!(layout.treatment, Treatment::Plain)
            && self.latest
            && q.gradient
            && self.role == b'n'
            && style.colors.text.0 == 0xffffff;
        let edge = if style.outline && !layout.is_card() {
            (0.55 * scale).ceil() / scale
        } else {
            0.
        };
        for (i, line) in layout.lines.iter().enumerate() {
            let y = first + i as f32 * layout.step;
            for (offset, span) in &line.spans {
                let x = left + offset;
                match span {
                    Span::Text(t) => {
                        let ink = if gradient {
                            Ink::Gradient {
                                start: q.accent_start,
                                end: q.accent_end,
                                left,
                                width: bounds.size.width.as_f32(),
                            }
                        } else if t.nickname {
                            nickname
                        } else {
                            solid(color)
                        };
                        text(p, t, x, y, ink, edge);
                    }
                    Span::Tag { label, padding } => {
                        let h = label.layout.font_size.as_f32() * 1.54;
                        let ink = if accent.light() {
                            Color(0x161822)
                        } else {
                            Color(0xffffff)
                        };
                        p.quad(rect(x, y - h / 2., span.width(), h), h * 0.32, accent, 1.);
                        text(p, label, x + padding, y, solid(ink), 0.);
                    }
                    Span::Amount(amount) => text(p, amount, x, y, solid(accent), edge),
                    Span::Product {
                        text: count,
                        image,
                        side,
                        gap,
                    } => {
                        let mut left = x;
                        if let Some(count) = count {
                            text(p, count, left, product_center, solid(color), 0.);
                            left += count.layout.width.as_f32() + gap;
                        }
                        if let Some(image) = image {
                            let pixels = image.size(0);
                            let scale = side / pixels.width.0.max(pixels.height.0) as f32;
                            let w = pixels.width.0 as f32 * scale;
                            let h = pixels.height.0 as f32 * scale;
                            p.image(
                                rect(left + (side - w) / 2., product_center - h / 2., w, h),
                                image,
                                false,
                            );
                        }
                    }
                    Span::Emote { image, width } => {
                        let s = image.size(0);
                        let h = width * s.height.0 as f32 / s.width.0 as f32;
                        p.image(rect(x, y - h / 2., *width, h), image, false);
                    }
                    Span::Medal {
                        name,
                        level,
                        tint,
                        padding,
                    } => {
                        let h = name.layout.font_size.as_f32() * 1.48;
                        let split = name.layout.width.as_f32() + padding * 2.;
                        let r = h * 0.29;
                        let border = 0.85_f32.min(h / 5.);
                        p.quad(rect(x, y - h / 2., span.width(), h), r, *tint, 1.);
                        p.quad(
                            rect(
                                x + border,
                                y - h / 2. + border,
                                split - border,
                                h - 2. * border,
                            ),
                            r - border,
                            Color(0xffffff),
                            0.94,
                        );
                        text(p, name, x + padding, y, solid(*tint), 0.);
                        text(p, level, x + split + padding, y, solid(Color(0xffffff)), 0.);
                    }
                }
            }
        }
    }
}
