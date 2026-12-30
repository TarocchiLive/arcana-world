use super::{
    Appearance, Author, Color, Colors, Config, Emote, Insets, MAX_TEXT_BYTES, Message, Position,
    Style, Typeface,
};
use anyhow::{Context, Result, ensure};
use arcana_bridge::{OverlayMessage, OverlaySnapshot, overlay_message::Event};

const MAX_FEED: usize = 100;
const MAX_STATUS: usize = 3;

impl TryFrom<OverlaySnapshot> for Config {
    type Error = anyhow::Error;

    fn try_from(frame: OverlaySnapshot) -> Result<Self> {
        ensure!(
            frame.backend == "gpui",
            "host backend does not match configuration"
        );
        ensure!(
            frame.explicit_displays || frame.displays.is_empty(),
            "unexpected display selection"
        );
        ensure!(
            frame.chat_messages.len() <= MAX_FEED + MAX_STATUS,
            "too many overlay messages"
        );
        let mut accents = [Color(0); 12];
        ensure!(
            frame.accents.len() == accents.len(),
            "invalid overlay palette"
        );
        for (slot, color) in accents.iter_mut().zip(&frame.accents) {
            *slot = Color::parse(color)?;
        }
        let q = frame
            .elegant
            .context("missing Elegant overlay appearance")?;
        let cfg = Self {
            text: frame.text,
            text_roles: frame.text_roles,
            chat_messages: frame
                .chat_messages
                .into_iter()
                .map(Message::try_from)
                .collect::<Result<_>>()?,
            position: Position {
                anchor: frame.anchor,
                x: frame.x as f32,
                y: frame.y as f32,
            },
            width: frame.width as f32,
            height: frame.height as f32,
            display_id: frame.display_id,
            output: frame.output,
            displays: frame.explicit_displays.then_some(frame.displays),
            unlock_id: frame.unlock_id,
            unlocked: false,
            reduced_motion: false,
            style: Style {
                colors: Colors {
                    background: Color::parse(&frame.background)?,
                    text: Color::parse(&frame.foreground)?,
                    accents,
                },
                font: Typeface {
                    size: frame.size as f32,
                    family: frame.family.into(),
                    weight: frame.weight as f32,
                    italic: frame.italic,
                },
                padding: Insets {
                    top: frame.top as f32,
                    right: frame.right as f32,
                    bottom: frame.bottom as f32,
                    left: frame.left as f32,
                },
                text_alpha: frame.text_alpha as f32,
                background_alpha: frame.background_alpha as f32,
                outline: frame.outline,
                message_lifetime_seconds: frame.message_lifetime_seconds,
                elegant: Appearance {
                    show_in_taskbar: q.show_in_taskbar,
                    alignment: q.alignment,
                    history_scale: q.history_scale as f32,
                    latest_scale: q.latest_scale as f32,
                    line_spacing: q.line_spacing as f32,
                    message_spacing: q.message_spacing as f32,
                    history_alpha: q.history_alpha as f32,
                    max_messages: q.max_messages.try_into()?,
                    max_lines: q.max_lines.try_into()?,
                    gradient: q.gradient,
                    accent_start: Color::parse(&q.accent_start)?,
                    accent_end: Color::parse(&q.accent_end)?,
                    corner_radius: q.corner_radius as f32,
                    border_alpha: q.border_alpha as f32,
                    shadow_strength: q.shadow_strength as f32,
                    animation_enabled: q.animation_enabled,
                    animation_duration_ms: q.animation_duration_ms.try_into()?,
                    animation_distance: q.animation_distance as f32,
                    idle_hide_enabled: q.idle_hide_enabled,
                    idle_hide_seconds: q.idle_hide_seconds.try_into()?,
                },
            },
        };
        cfg.validate()?;
        Ok(cfg)
    }
}

impl TryFrom<OverlayMessage> for Message {
    type Error = anyhow::Error;

    fn try_from(row: OverlayMessage) -> Result<Self> {
        ensure!(row.emotes.len() <= 8, "too many chat emotes");
        let event = row.event.context("missing overlay event")?;
        match &event {
            Event::Gift(gift) => ensure!(gift.item.is_some(), "missing gift item"),
            Event::MysteryBox(b) => ensure!(
                b.r#box.is_some() && b.reward.is_some(),
                "missing mystery box or reward"
            ),
            _ => {}
        }
        let sender = row.sender.unwrap_or_default();
        let badge = sender.badge.unwrap_or_default();
        Ok(Self {
            event,
            line: row.line.try_into()?,
            room_id: row.room_id,
            sequence: row.sequence,
            received_at_ms: row.received_at_ms,
            author: Author {
                username: sender.name,
                avatar_url: sender.avatar,
                medal_name: badge.name,
                medal_level: badge.level.try_into()?,
                name_start: row.name_start.try_into()?,
                name_end: row.name_end.try_into()?,
            },
            emotes: row
                .emotes
                .into_iter()
                .map(|e| {
                    Ok(Emote {
                        start: e.start.try_into()?,
                        end: e.end.try_into()?,
                        url: e.asset,
                    })
                })
                .collect::<Result<_>>()?,
        })
    }
}

impl Config {
    // 在进入原生窗口和字形计算前校验渲染边界；不在这里推断业务设置。
    pub fn validate(&self) -> Result<()> {
        let pos = &self.position;
        ensure!(
            matches!(
                pos.anchor.as_str(),
                "top-left"
                    | "top"
                    | "top-right"
                    | "left"
                    | "center"
                    | "right"
                    | "bottom-left"
                    | "bottom"
                    | "bottom-right"
            ),
            "invalid anchor"
        );
        let style = &self.style;
        let pad = &style.padding;
        ensure!(
            [
                pos.x,
                pos.y,
                self.width,
                self.height,
                pad.top,
                pad.right,
                pad.bottom,
                pad.left
            ]
            .into_iter()
            .all(f32::is_finite),
            "geometry must be finite"
        );
        ensure!(
            self.width > 0.
                && self.height > 0.
                && style.font.size > 0.
                && style.font.size <= 32768.,
            "require positive dimensions and font size in (0, 32768]"
        );
        ensure!(
            [pad.top, pad.right, pad.bottom, pad.left]
                .into_iter()
                .all(|n| n >= 0.),
            "padding must be nonnegative"
        );
        ensure!(
            (100.0..=900.).contains(&style.font.weight) && style.font.weight.fract() == 0.,
            "font weight must be in 100..900"
        );
        ensure!(
            (0.0..=1.).contains(&style.text_alpha) && (0.0..=1.).contains(&style.background_alpha),
            "opacity must be in 0..1"
        );
        for name in [self.output.as_str(), style.font.family.as_ref()] {
            ensure!(
                name.len() <= 256 && !name.contains('\0'),
                "output and font names must be valid UTF-8 without NUL, at most 256 bytes"
            );
        }
        if let Some(ids) = &self.displays {
            ensure!(ids.len() <= 128, "at most 128 displays may be selected");
            for (i, id) in ids.iter().enumerate() {
                ensure!(
                    !id.is_empty() && id.len() <= 512 && !id.contains('\0'),
                    "invalid display ID"
                );
                ensure!(!ids[..i].contains(id), "duplicate display ID");
            }
        } else {
            ensure!(
                self.display_id == 0 || self.output.is_empty(),
                "use either display ID or output name, not both"
            );
            #[cfg(target_os = "linux")]
            ensure!(
                self.display_id == 0,
                "Linux requires an output name, not a display ID"
            );
            #[cfg(target_os = "macos")]
            ensure!(
                self.output.is_empty(),
                "macOS requires a display ID, not an output name"
            );
        }
        ensure!(
            (0..=600).contains(&style.message_lifetime_seconds),
            "message_lifetime_seconds must be in 0..600"
        );
        let q = &style.elegant;
        ensure!(
            matches!(q.alignment.as_str(), "left" | "center" | "right"),
            "alignment must be left, center or right"
        );
        for (name, value, min, max) in [
            ("history_scale", q.history_scale, 0.5, 1.5),
            ("latest_scale", q.latest_scale, 0.5, 2.),
            ("line_spacing", q.line_spacing, 0., 32.),
            ("message_spacing", q.message_spacing, 0., 64.),
            ("history_alpha", q.history_alpha, 0., 1.),
            ("corner_radius", q.corner_radius, 0., 64.),
            ("border_alpha", q.border_alpha, 0., 1.),
            ("shadow_strength", q.shadow_strength, 0., 1.),
            ("animation_distance", q.animation_distance, 0., 128.),
        ] {
            ensure!(
                (min..=max).contains(&value),
                "{name} must be finite and in {min}..{max}"
            );
        }
        ensure!(
            (1..=100).contains(&q.max_messages),
            "message_limit must be in 1..100"
        );
        ensure!(
            (1..=12).contains(&q.max_lines),
            "max_lines must be in 1..12"
        );
        ensure!(
            q.animation_duration_ms <= 2000,
            "animation_duration_ms must be in 0..2000"
        );
        ensure!(
            (1..=600).contains(&q.idle_hide_seconds),
            "idle_hide_seconds must be in 1..600"
        );
        self.validate_text()
    }

    fn validate_text(&self) -> Result<()> {
        ensure!(
            self.text.len() <= MAX_TEXT_BYTES,
            "text exceeds the 1 MiB rendering limit"
        );
        ensure!(!self.text.contains('\0'), "text contains NUL");
        if !self.text_roles.is_empty() {
            ensure!(
                self.text_roles.len() == self.text.split('\n').count(),
                "text roles must match logical lines"
            );
            ensure!(
                self.text_roles
                    .bytes()
                    .all(|b| b"ncags01234567".contains(&b)),
                "invalid text role"
            );
        }
        let mut statuses = 0;
        // 单次向前扫描；昵称和图片只能指向同一行的完整 UTF-8 区间。
        let mut lines = self.text.split('\n');
        let mut next = 0;
        let mut remaining = 64;
        for (index, row) in self.chat_messages.iter().enumerate() {
            if matches!(row.event, Event::Status(_)) {
                ensure!(
                    statuses == index && statuses < MAX_STATUS,
                    "invalid status prefix"
                );
                statuses += 1;
            }
            ensure!(row.line >= next, "invalid chat message indices");
            let line = lines.nth(row.line - next).context("missing chat line")?;
            next = row.line + 1;
            let valid = |start: usize, end: usize| start < end && line.get(start..end).is_some();
            let (start, end) = (row.author.name_start, row.author.name_end);
            ensure!(
                (start == 0 && end == 0) || valid(start, end),
                "invalid chat username span"
            );
            ensure!(row.emotes.len() <= remaining.min(8), "too many chat emotes");
            remaining -= row.emotes.len();
            let mut last = 0;
            for e in &row.emotes {
                ensure!(
                    e.start >= last
                        && valid(e.start, e.end)
                        && (e.start >= end || e.end <= start)
                        && (1..=512).contains(&e.url.len()),
                    "invalid chat emote span or URL"
                );
                last = e.end;
            }
        }
        ensure!(
            self.chat_messages.len() - statuses <= MAX_FEED,
            "too many chat messages"
        );
        Ok(())
    }
}
