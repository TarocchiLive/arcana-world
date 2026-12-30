mod card;

use super::avatar::Image;
use crate::config::{Author, Color, Config, Emote, Style};
use arcana_bridge::overlay_message::Event;
use gpui_kit::gpui::{Font, FontWeight, LineLayout, TextRun, WindowTextSystem, px};
use std::{ops::Range, sync::Arc};
use unicode_linebreak::linebreaks;
use unicode_segmentation::UnicodeSegmentation;

#[derive(PartialEq, Clone, Copy)]
pub struct Entry<'a> {
    pub text: &'a str,
    pub event: Option<&'a Event>,
    pub role: u8,
    pub author: Option<&'a Author>,
    pub identity: Option<(i64, u64)>,
    pub expires_at_ms: Option<i64>,
    pub emotes: &'a [Emote],
}

impl<'a> Entry<'a> {
    // 每行最多八个表情和两个物品。资源在快照内顺序固定，可按下标跟踪异步命中。
    pub fn assets(self) -> impl Iterator<Item = &'a str> {
        self.emotes
            .iter()
            .map(|e| e.url.as_str())
            .chain(
                self.event
                    .and_then(card::Card::from_event)
                    .into_iter()
                    .flat_map(card::Card::icons),
            )
            .filter(|s| !s.is_empty())
    }
}

pub fn entries(cfg: &Config) -> Vec<Entry<'_>> {
    if cfg.text.is_empty() {
        return Vec::new();
    }
    if cfg.text_roles.is_empty() && cfg.chat_messages.is_empty() {
        return vec![Entry {
            text: &cfg.text,
            event: None,
            role: b'n',
            author: None,
            identity: None,
            expires_at_ms: None,
            emotes: &[],
        }];
    }
    let mut list: Vec<_> = cfg
        .text
        .split('\n')
        .enumerate()
        .map(|(i, text)| Entry {
            text,
            event: None,
            role: cfg.text_roles.as_bytes().get(i).copied().unwrap_or(b'n'),
            author: None,
            identity: None,
            expires_at_ms: None,
            emotes: &[],
        })
        .collect();
    let lifetime_ms = i64::from(cfg.style.message_lifetime_seconds) * 1000;
    for chat in &cfg.chat_messages {
        if let Some(entry) = list.get_mut(chat.line) {
            entry.event = Some(&chat.event);
            entry.identity = chat.identity();
            if lifetime_ms > 0
                && chat.received_at_ms != 0
                && !matches!(chat.event, Event::Status(_))
            {
                entry.expires_at_ms = Some(chat.received_at_ms.saturating_add(lifetime_ms));
            }
            entry.emotes = &chat.emotes;
            let author = &chat.author;
            if !matches!(chat.event, Event::Notice(_) | Event::Status(_))
                && (!author.username.is_empty() || !author.avatar_url.is_empty())
            {
                entry.author = Some(author);
            }
        }
    }
    list
}

// 仅延续旧快照后缀与新快照前缀的重合部分，重复弹幕不能按文字随意配对。
pub fn overlap(old: &[Entry<'_>], next: &[Entry<'_>]) -> usize {
    if old.is_empty() || next.is_empty() {
        return 0;
    }
    let mut prefix = vec![0; next.len()];
    for i in 1..next.len() {
        let mut n = prefix[i - 1];
        while n > 0 && next[n] != next[i] {
            n = prefix[n - 1];
        }
        prefix[i] = n + usize::from(next[n] == next[i]);
    }
    let mut n = 0;
    for row in old.iter().skip(old.len().saturating_sub(next.len())) {
        while n > 0 && next[n] != *row {
            n = prefix[n - 1];
        }
        n += usize::from(next[n] == *row);
    }
    n
}

pub struct Text {
    pub layout: Arc<LineLayout>,
    pub nickname: bool,
}

impl Text {
    fn width(&self) -> f32 {
        self.layout.width.into()
    }
}

pub enum Span {
    Text(Text),
    Tag {
        label: Text,
        padding: f32,
    },
    Amount(Text),
    // 物品区横跨昵称、金额两行，名称始终在正文中显示。
    Product {
        text: Option<Text>,
        image: Option<Image>,
        side: f32,
        gap: f32,
    },
    Emote {
        image: Image,
        width: f32,
    },
    Medal {
        name: Text,
        level: Text,
        tint: Color,
        padding: f32,
    },
}

impl Span {
    pub fn width(&self) -> f32 {
        match self {
            Self::Text(t) | Self::Amount(t) => t.width(),
            Self::Product {
                text, side, gap, ..
            } => text.as_ref().map_or(0., Text::width) + gap + side,
            Self::Tag { label, padding } => label.width() + 2. * padding,
            Self::Emote { width, .. } => *width,
            Self::Medal {
                name,
                level,
                padding,
                ..
            } => name.width() + level.width() + padding * 4.,
        }
    }
}

#[derive(Default)]
pub struct Line {
    pub spans: Vec<(f32, Span)>,
    width: f32,
}

impl Line {
    fn push(&mut self, span: Span, gap: f32) {
        let x = self.width + gap;
        self.width = x + span.width();
        self.spans.push((x, span));
    }
}

#[derive(Clone, Copy)]
pub enum Treatment {
    Plain,
    Status,
    Interaction,
    Notice,
    Product,
    PaidMessage,
}

pub struct Layout {
    pub lines: Vec<Line>,
    pub line_height: f32,
    pub treatment: Treatment,
    pub inset: f32,
    pub step: f32,
    pub avatar_size: f32,
    pub initial: Option<Text>,
    pub height: f32,
}

impl Layout {
    pub fn is_card(&self) -> bool {
        matches!(self.treatment, Treatment::Product | Treatment::PaidMessage)
    }
}

struct Run<'a> {
    system: &'a WindowTextSystem,
    font: Font,
    size: f32,
}

impl Run<'_> {
    fn text(&self, value: &str) -> Text {
        let run = TextRun {
            len: value.len(),
            font: self.font.clone(),
            ..Default::default()
        };
        let layout = self.system.layout_line(value, px(self.size), &[run], None);
        Text {
            layout,
            nickname: false,
        }
    }

    fn bold(&self, size: f32) -> Self {
        Self {
            system: self.system,
            font: self.font.clone().bold(),
            size,
        }
    }

    fn initial(&self, author: &Author) -> Text {
        let first = author.username.trim().graphemes(true).next().unwrap_or("?");
        self.bold(self.size * 0.88).text(first)
    }

    fn tag(&self, value: &str, width: f32) -> Option<Span> {
        if value.is_empty() {
            return None;
        }
        let padding = self.size * 0.4;
        let label = self
            .bold(self.size * 0.74)
            .fit(value, width - 2. * padding, true, false)
            .0?;
        Some(Span::Tag { label, padding })
    }

    // 按可见范围逐步扩展，长文本不会为未显示的几百 KiB 创建字形。
    fn fit(&self, value: &str, width: f32, last: bool, more: bool) -> (Option<Text>, usize) {
        if width <= 0. {
            return (None, 0);
        }
        let mut end = 0;
        let mut graphemes = value.graphemes(true);
        let mut batch = 96;
        let measured = loop {
            for cluster in graphemes.by_ref().take(batch) {
                end += cluster.len();
            }
            let shaped = self.text(&value[..end]);
            if end == value.len() || shaped.width() > width {
                break shaped;
            }
            batch *= 2;
        };
        // 最后一行有后续片段时仅预留省略号，能放下的图片或正文仍继续排版。
        let ellipsis = (last && (more || measured.width() > width)).then(|| self.text("…"));
        let available = width - ellipsis.as_ref().map_or(0., Text::width);
        if measured.width() <= available {
            return (Some(measured), end);
        }
        if available < 0. {
            return (None, 0);
        }
        let raw = measured.layout.index_for_x(px(available)).unwrap_or(end);
        // 先选 Unicode 断行点，再回退到完整字素，过长单词才强制折行。
        let boundary = if last {
            raw
        } else {
            linebreaks(&value[..end])
                .map(|(i, _)| i)
                .take_while(|&i| i <= raw)
                .last()
                .unwrap_or(raw)
        };
        let mut split = value[..end]
            .grapheme_indices(true)
            .map(|(i, g)| i + g.len())
            .take_while(|&i| i <= boundary)
            .last()
            .unwrap_or(0);
        while split > 0 {
            let part = value[..split].trim_end();
            let text = if last {
                self.text(&format!("{part}…"))
            } else {
                self.text(part)
            };
            if text.width() <= width {
                return (Some(text), split);
            }
            // 独立排版后的字距可能与整段中略有差异。
            split = value[..split].grapheme_indices(true).next_back().unwrap().0;
        }
        (ellipsis, 0)
    }
}

fn medal(author: &Author, body: &Run<'_>, max_width: f32) -> Option<Span> {
    let label = author.medal_name.trim();
    if label.is_empty() || author.medal_level == 0 {
        return None;
    }
    let tint = Color(match author.medal_level {
        1..=10 => 0x138373,
        11..=20 => 0x2972be,
        21..=30 => 0x8051b8,
        31..=40 => 0xbe5184,
        _ => 0xb05a19,
    });
    let badge = Run {
        system: body.system,
        font: Font {
            weight: FontWeight::BOLD,
            ..body.font.clone()
        },
        size: (body.size * 0.64).round().max(1.),
    };
    let padding = badge.size * 0.37;
    let level = badge.text(&author.medal_level.to_string());
    // 多词英文取首字母，其他牌名按字素截短，避免拆开组合字符。
    let words = label.split_whitespace();
    let mut abbreviated = if label.is_ascii() && words.clone().nth(1).is_some() {
        words
            .take(4)
            .filter_map(|word| word.chars().next())
            .map(|c| c.to_ascii_uppercase())
            .collect::<String>()
    } else {
        label.graphemes(true).take(4).collect::<String>()
    };
    let name = loop {
        let name = badge.text(&abbreviated);
        if name.width() + level.width() + padding * 4. <= max_width {
            break name;
        }
        abbreviated.truncate(abbreviated.grapheme_indices(true).next_back()?.0);
        if abbreviated.is_empty() {
            return None;
        }
    };
    Some(Span::Medal {
        name,
        level,
        tint,
        padding,
    })
}

struct MessageText<'a> {
    text: &'a str,
    emotes: &'a [Emote],
    image: &'a mut dyn FnMut(&str) -> Option<Image>,
}

struct Flow<'a> {
    body: Run<'a>,
    lines: Vec<Line>,
    limit: usize,
    width: f32,
}

impl Flow<'_> {
    fn align(&mut self, start: usize, indent: f32, alignment: &str) {
        for line in &mut self.lines[start..] {
            let free = (self.width - line.width).max(0.);
            let offset = indent
                + match alignment {
                    "center" => free / 2.,
                    "right" => free,
                    _ => 0.,
                };
            for (x, _) in &mut line.spans {
                *x += offset;
            }
        }
    }

    fn newline(&mut self) -> bool {
        if self.lines.len() == self.limit {
            return false;
        }
        self.lines.push(Line::default());
        true
    }

    fn append(&mut self, mut text: &str, mut gap: f32, more: bool) -> bool {
        while !text.is_empty() {
            let last = self.lines.len() == self.limit;
            let line = self.lines.last_mut().unwrap();
            let available = self.width - line.width - gap;
            let (part, used) = self.body.fit(text, available, last, more);
            if let Some(part) = part {
                line.push(Span::Text(part), gap);
            }
            if used == text.len() {
                return true;
            }
            if used == 0 && line.spans.is_empty() {
                // 连首个完整字素都放不下，换行也无法继续；窄面板尽量显示省略号。
                let ellipsis = self.body.text("…");
                if ellipsis.width() <= self.width {
                    line.push(Span::Text(ellipsis), 0.);
                }
                return false;
            }
            if last || !self.newline() {
                return false;
            }
            text = text[used..].trim_start();
            gap = 0.;
        }
        true
    }

    fn inline(
        &mut self,
        message: &mut MessageText<'_>,
        range: Range<usize>,
        mut gap: f32,
        more: bool,
    ) -> bool {
        // 未命中时不切分原文，保留相邻文字的字距、断行和组合字形。
        let mut start = range.start;
        let mut previous_end = start;
        for emote in message.emotes {
            if emote.start < previous_end
                || emote.end > range.end
                || emote.start >= emote.end
                || message.text.get(emote.start..emote.end).is_none()
            {
                continue;
            }
            previous_end = emote.end;
            let Some(image) = (message.image)(&emote.url) else {
                continue;
            };
            if start < emote.start {
                if !self.append(&message.text[start..emote.start], gap, true) {
                    return false;
                }
                gap = 0.;
            }
            let height = self.body.size * 1.2;
            let pixels = image.size(0);
            let width = (height * pixels.width.0 as f32 / pixels.height.0 as f32)
                .min(height * 3.)
                .min(self.width);
            let last = self.lines.len() == self.limit;
            let available = self.width - self.lines.last().unwrap().width - gap;
            let tail = more || emote.end < range.end;
            if last && (tail || width > available) {
                let ellipsis = self.body.text("…");
                if width + ellipsis.width() > available {
                    if ellipsis.width() <= available {
                        self.lines
                            .last_mut()
                            .unwrap()
                            .push(Span::Text(ellipsis), gap);
                    }
                    return false;
                }
            } else if width > available {
                self.newline();
                gap = 0.;
            }
            self.lines
                .last_mut()
                .unwrap()
                .push(Span::Emote { image, width }, gap);
            start = emote.end;
            gap = 0.;
        }
        self.append(&message.text[start..range.end], gap, more)
    }

    fn chat(&mut self, message: &mut MessageText<'_>, author: &Author) {
        let text = message.text;
        let Some(name) = text
            .get(author.name_start..author.name_end)
            .filter(|s| !s.is_empty())
        else {
            self.inline(message, 0..text.len(), 0., false);
            return;
        };
        let prefix = &text[..author.name_start];
        let body = &text[author.name_end..];
        let body = body
            .strip_prefix([':', '：'])
            .map(str::trim_start)
            .unwrap_or(body);
        let size = self.body.size;
        let prefix = prefix.strip_suffix('@').unwrap_or(prefix);
        if !self.inline(message, 0..prefix.len(), 0., true) {
            return;
        }
        let prefixed;
        let nickname = if name.starts_with('@') {
            name
        } else if prefix.len() < author.name_start {
            &text[prefix.len()..author.name_end]
        } else {
            prefixed = format!("@{name}");
            &prefixed
        };
        let run = Run {
            system: self.body.system,
            font: Font {
                weight: FontWeight(self.body.font.weight.0.max(600.)),
                ..self.body.font.clone()
            },
            size,
        };
        let badge = medal(author, &self.body, self.width * 0.54);
        let badge_width = badge.as_ref().map_or(0., |b| b.width() + size * 0.25);
        let gap = size * 0.55;
        let current = self.lines.last().unwrap().width;
        if current > 0.
            && self.lines.len() < self.limit
            && current + run.text(nickname).width() + badge_width > self.width
        {
            self.newline();
        }
        let tail = if !body.is_empty() && self.lines.len() == self.limit {
            gap + self.body.text("…").width()
        } else {
            0.
        };
        let line = self.lines.last_mut().unwrap();
        let available = self.width - line.width - badge_width - tail;
        let Some(mut name) = run.fit(nickname, available, true, false).0 else {
            self.inline(message, prefix.len()..text.len(), 0., false);
            return;
        };
        name.nickname = true;
        line.push(Span::Text(name), 0.);
        if let Some(badge) = badge {
            line.push(badge, size * 0.25);
        }
        self.inline(message, text.len() - body.len()..text.len(), gap, false);
    }
}

pub fn measure(
    system: &WindowTextSystem,
    style: &Style,
    entry: Entry<'_>,
    latest: bool,
    width: f32,
    height: f32,
    mut image: impl FnMut(&str) -> Option<Image>,
) -> Option<Layout> {
    let q = &style.elegant;
    let scale = if latest {
        q.latest_scale
    } else {
        q.history_scale
    };
    let mut body = Run {
        system,
        font: style.font.font(),
        size: (style.font.size * scale).round().max(1.),
    };
    if let Some(card) = entry.event.and_then(card::Card::from_event) {
        return card.measure(body, style, entry, width, height, image);
    }
    let treatment = match entry.event {
        Some(Event::Interaction(_)) => {
            body.size = (body.size * 0.85).round().max(1.);
            Treatment::Interaction
        }
        Some(Event::Notice(_)) => Treatment::Notice,
        Some(Event::Status(_)) => Treatment::Status,
        _ => Treatment::Plain,
    };
    let size = body.size;
    let line_height = (size * 1.32).ceil();
    if line_height > height || width <= 0. {
        return None;
    }
    let avatar_size = if entry.author.is_some() && width >= size * 4. {
        if matches!(treatment, Treatment::Interaction) {
            line_height
        } else {
            (size * 1.55).round().min(height)
        }
    } else {
        0.
    };
    let indent = if avatar_size > 0. {
        avatar_size + size * 0.69
    } else {
        0.
    };
    let top = (avatar_size - line_height).max(0.) / 2.;
    let limit = (((height - top + q.line_spacing) / (line_height + q.line_spacing)).floor()
        as usize)
        .min(q.max_lines);
    if limit == 0 {
        return None;
    }
    let mut flow = Flow {
        body,
        lines: vec![Line::default()],
        limit,
        width: width - indent,
    };
    let mut initial = None;
    let mut message = MessageText {
        text: entry.text,
        emotes: entry.emotes,
        image: &mut image,
    };
    if let Some(Event::Notice(notice)) = entry.event {
        let mut gap = 0.;
        if let Some(tag) = flow.body.tag(&notice.label, flow.width * 0.45) {
            flow.lines[0].push(tag, 0.);
            gap = size * 0.5;
        }
        flow.inline(&mut message, 0..entry.text.len(), gap, false);
    } else if let Some(author) = entry.author {
        if avatar_size > 0. {
            initial = Some(flow.body.initial(author));
        }
        flow.chat(&mut message, author);
    } else if !entry.emotes.is_empty() {
        flow.inline(&mut message, 0..entry.text.len(), 0., false);
    } else {
        let mut parts = entry.text.split('\n').peekable();
        while let Some(part) = parts.next() {
            let more = parts.peek().is_some();
            if !flow.append(part, 0., more) || !more {
                break;
            }
            if !flow.newline() {
                let ellipsis = flow.body.text("…");
                let line = flow.lines.last_mut().unwrap();
                if line.width + ellipsis.width() <= flow.width {
                    line.push(Span::Text(ellipsis), 0.);
                }
                break;
            }
        }
    }
    flow.align(0, indent, &q.alignment);
    let height = (top + (line_height + q.line_spacing) * flow.lines.len() as f32 - q.line_spacing)
        .max(avatar_size);
    Some(Layout {
        lines: flow.lines,
        line_height,
        treatment,
        inset: 0.,
        step: line_height + q.line_spacing,
        avatar_size,
        initial,
        height,
    })
}
