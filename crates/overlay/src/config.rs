mod snapshot;

use anyhow::{Result, ensure};
use arcana_bridge::{OverlayChat, overlay_message::Event};
use gpui_kit::gpui::{
    Bounds, Font, FontFallbacks, FontStyle, FontWeight, Pixels, SharedString, point, px, size,
};
use serde::{Deserialize, Deserializer};
use std::sync::LazyLock;

pub const MAX_TEXT_BYTES: usize = 1024 * 1024;

// 托管快照直接转成渲染所需的类型；只有独立显示器查询接受用户 JSON。
#[derive(Deserialize, PartialEq, Clone)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub text: String,
    pub text_roles: String,
    #[serde(deserialize_with = "messages")]
    pub chat_messages: Vec<Message>,
    pub position: Position,
    pub width: f32,
    pub height: f32,
    pub display_id: u32,
    pub output: String,
    #[serde(deserialize_with = "display_list")]
    pub displays: Option<Vec<String>>,
    #[serde(skip)]
    pub unlocked: bool,
    pub unlock_id: u64,
    #[serde(skip)]
    pub reduced_motion: bool,
    #[serde(flatten)]
    pub style: Style,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            text: "Arcana World".into(),
            text_roles: String::new(),
            chat_messages: Vec::new(),
            position: Position::default(),
            width: 420.,
            height: 236.,
            display_id: 0,
            output: String::new(),
            displays: None,
            unlocked: false,
            unlock_id: 0,
            reduced_motion: false,
            style: Style::default(),
        }
    }
}

pub fn parse_displays(ids: &str) -> Result<Vec<String>> {
    ensure!(ids.len() <= 64 * 1024, "display selection exceeds 64 KiB");
    serde_json::from_str(ids)
        .map_err(|_| anyhow::anyhow!("displays must be a JSON array of stable display IDs"))
}

fn display_list<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Vec<String>>, D::Error> {
    let ids = String::deserialize(d)?;
    if ids.is_empty() {
        return Ok(None);
    }
    parse_displays(&ids)
        .map(Some)
        .map_err(serde::de::Error::custom)
}

fn messages<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Message>, D::Error> {
    Ok(Option::<Vec<Message>>::deserialize(d)?.unwrap_or_default())
}

#[derive(Deserialize, PartialEq, Clone)]
#[serde(default, deny_unknown_fields)]
pub struct Message {
    #[serde(skip)]
    pub event: Event,
    pub line: usize,
    pub room_id: i64,
    pub sequence: u64,
    pub received_at_ms: i64,
    pub emotes: Vec<Emote>,
    #[serde(flatten)]
    pub author: Author,
}

// 显示器查询的 JSON 没有事件类型。实际渲染的快照必须明确指定事件类型。
impl Default for Message {
    fn default() -> Self {
        Self {
            event: Event::Chat(OverlayChat {}),
            line: 0,
            room_id: 0,
            sequence: 0,
            received_at_ms: 0,
            emotes: Vec::new(),
            author: Author::default(),
        }
    }
}

impl Message {
    // 历史按房间分配序号，跨房间混排时序号本身不能标识事件。示例没有身份。
    pub fn identity(&self) -> Option<(i64, u64)> {
        (self.sequence != 0).then_some((self.room_id, self.sequence))
    }
}

// 相对模板渲染后整行的 UTF-8 字节区间，原文始终保留在 text 中。
#[derive(Deserialize, PartialEq, Clone)]
#[serde(deny_unknown_fields)]
pub struct Emote {
    pub start: usize,
    pub end: usize,
    pub url: String,
}

#[derive(Deserialize, Default, PartialEq, Clone)]
#[serde(default, deny_unknown_fields)]
pub struct Author {
    pub username: String,
    pub name_start: usize,
    pub name_end: usize,
    pub avatar_url: String,
    pub medal_name: String,
    pub medal_level: u64,
}

#[derive(Deserialize, PartialEq, Clone)]
#[serde(default, deny_unknown_fields)]
pub struct Position {
    pub anchor: String,
    pub x: f32,
    pub y: f32,
}

impl Default for Position {
    fn default() -> Self {
        Self {
            anchor: "left".into(),
            x: 0.,
            y: 0.,
        }
    }
}

#[derive(Deserialize, PartialEq, Clone)]
#[serde(default)]
pub struct Style {
    pub colors: Colors,
    pub font: Typeface,
    pub padding: Insets,
    pub text_alpha: f32,
    pub background_alpha: f32,
    pub outline: bool,
    pub message_lifetime_seconds: i32,
    pub elegant: Appearance,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            colors: Colors::default(),
            font: Typeface::default(),
            padding: Insets::default(),
            text_alpha: 1.,
            background_alpha: 0.35,
            outline: true,
            message_lifetime_seconds: 0,
            elegant: Appearance::default(),
        }
    }
}

#[derive(Deserialize, PartialEq, Clone)]
#[serde(default, deny_unknown_fields)]
pub struct Insets {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

impl Default for Insets {
    fn default() -> Self {
        Self {
            top: 12.,
            right: 16.,
            bottom: 12.,
            left: 16.,
        }
    }
}

#[derive(Deserialize, PartialEq, Clone)]
#[serde(default, deny_unknown_fields)]
pub struct Typeface {
    pub size: f32,
    pub family: SharedString,
    pub weight: f32,
    pub italic: bool,
}

impl Default for Typeface {
    fn default() -> Self {
        Self {
            size: 14.,
            family: SharedString::default(),
            weight: 500.,
            italic: false,
        }
    }
}

impl Typeface {
    pub fn font(&self) -> Font {
        static FALLBACKS: LazyLock<FontFallbacks> = LazyLock::new(|| {
            FontFallbacks::from_fonts(
                [
                    "PingFang SC",
                    "Microsoft YaHei",
                    "Noto Sans CJK SC",
                    "Noto Sans CJK JP",
                    "Noto Sans CJK KR",
                    "Source Han Sans SC",
                ]
                .into_iter()
                .map(str::to_owned)
                .collect(),
            )
        });
        let mut font = Font::default();
        if !self.family.is_empty() {
            font.family = self.family.clone();
        }
        font.weight = FontWeight(self.weight);
        if self.italic {
            font.style = FontStyle::Italic;
        }
        font.fallbacks = Some(FALLBACKS.clone());
        font
    }
}

#[derive(PartialEq, Clone, Copy)]
pub struct Color(pub u32);

impl Color {
    pub fn light(self) -> bool {
        let [_, r, g, b] = self.0.to_be_bytes();
        r as u32 * 299 + g as u32 * 587 + b as u32 * 114 > 150000
    }

    pub fn parse(value: &str) -> Result<Self> {
        ensure!(
            value.len() == 7
                && value.starts_with('#')
                && value[1..].bytes().all(|b| b.is_ascii_hexdigit()),
            "color must be #RRGGBB"
        );
        Ok(Self(u32::from_str_radix(&value[1..], 16)?))
    }
}

impl<'de> Deserialize<'de> for Color {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Self::parse(&String::deserialize(d)?).map_err(serde::de::Error::custom)
    }
}

#[derive(Deserialize, PartialEq, Clone)]
#[serde(default, deny_unknown_fields)]
pub struct Colors {
    pub background: Color,
    pub text: Color,
    accents: [Color; 12],
}

impl Default for Colors {
    fn default() -> Self {
        Self {
            background: Color(0x181c24),
            text: Color(0xffffff),
            // 普通文字不使用卡片色槽，托管和独立演示均从各自的快照读取配色。
            accents: [Color(0xffffff); 12],
        }
    }
}

impl Colors {
    pub fn foreground(&self, role: u8) -> Color {
        match role {
            b'c' => self.accents[0],
            b'a' => self.accents[1],
            b'g' => self.accents[2],
            b's' => self.accents[3],
            b'0'..=b'7' => self.accents[4 + usize::from(role - b'0')],
            _ => self.text,
        }
    }
}

#[derive(Deserialize, PartialEq, Clone)]
#[serde(default, deny_unknown_fields)]
pub struct Appearance {
    pub show_in_taskbar: bool,
    pub alignment: String,
    pub history_scale: f32,
    pub latest_scale: f32,
    pub line_spacing: f32,
    pub message_spacing: f32,
    pub history_alpha: f32,
    #[serde(rename = "message_limit")]
    pub max_messages: usize,
    pub max_lines: usize,
    pub gradient: bool,
    pub accent_start: Color,
    pub accent_end: Color,
    pub corner_radius: f32,
    pub border_alpha: f32,
    pub shadow_strength: f32,
    pub animation_enabled: bool,
    pub animation_duration_ms: u64,
    pub animation_distance: f32,
    pub idle_hide_enabled: bool,
    pub idle_hide_seconds: u64,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            show_in_taskbar: false,
            alignment: "left".into(),
            history_scale: 1.,
            latest_scale: 1.,
            line_spacing: 2.,
            message_spacing: 6.,
            history_alpha: 0.95,
            max_messages: 100,
            max_lines: 4,
            gradient: false,
            accent_start: Color(0xff4fa3),
            accent_end: Color(0xff8fcb),
            corner_radius: 16.,
            border_alpha: 0.18,
            shadow_strength: 0.3,
            animation_enabled: true,
            animation_duration_ms: 320,
            animation_distance: 10.,
            idle_hide_enabled: false,
            idle_hide_seconds: 6,
        }
    }
}
impl Config {
    pub fn entry_duration_ms(&self) -> u64 {
        let q = &self.style.elegant;
        if self.reduced_motion || !q.animation_enabled {
            return 0;
        }
        // 短时消息也要留出阅读和渐隐时间，入场最多占显示时长的三分之一。
        if self.style.message_lifetime_seconds > 0 {
            return q
                .animation_duration_ms
                .min(self.style.message_lifetime_seconds as u64 * 1000 / 3);
        }
        q.animation_duration_ms
    }

    pub fn frame(&self, bounds: Bounds<Pixels>) -> Bounds<Pixels> {
        let anchor = &self.position.anchor;
        let axis = |available: Pixels, offset: f32, start: &str, end: &str| {
            let available = f32::from(available);
            let value = if anchor.contains(start) {
                offset
            } else if anchor.contains(end) {
                available - offset
            } else {
                available / 2. + offset
            };
            px(value.round().clamp(0., available))
        };
        let width = px(self.width.round().max(1.)).min(bounds.size.width);
        let height = px(self.height.round().max(1.)).min(bounds.size.height);
        let offset = point(
            axis(bounds.size.width - width, self.position.x, "left", "right"),
            axis(
                bounds.size.height - height,
                self.position.y,
                "top",
                "bottom",
            ),
        );
        Bounds::new(bounds.origin + offset, size(width, height))
    }

    // 反算相对于原锚点的偏移，保持右侧、底部锚点向内为正的约定。
    pub fn offsets(&self, bounds: Bounds<Pixels>, frame: Bounds<Pixels>) -> (f32, f32) {
        let axis = |position: Pixels, available: Pixels, start: &str, end: &str| {
            if self.position.anchor.contains(start) {
                position
            } else if self.position.anchor.contains(end) {
                available - position
            } else {
                position - available / 2.
            }
            .as_f32()
        };
        let origin = frame.origin - bounds.origin;
        (
            axis(
                origin.x,
                bounds.size.width - frame.size.width,
                "left",
                "right",
            ),
            axis(
                origin.y,
                bounds.size.height - frame.size.height,
                "top",
                "bottom",
            ),
        )
    }

    pub fn same_geometry(&self, other: &Self) -> bool {
        self.width == other.width && self.height == other.height && self.position == other.position
    }

    // 前置状态行随房间信息刷新，不计入弹幕滚动节奏。
    pub fn feed(&self) -> &[Message] {
        let start = self
            .chat_messages
            .partition_point(|m| matches!(m.event, Event::Status(_)));
        &self.chat_messages[start..]
    }

    pub fn same_messages(&self, other: &Self) -> bool {
        self.text == other.text
            && self.text_roles == other.text_roles
            && self.chat_messages == other.chat_messages
    }
}
