mod demo;
mod input;

use crate::{
    Mode,
    config::{Color, Config, Insets, parse_displays},
    initialize, managed, run as render,
};
use anyhow::{Context, Result, bail, ensure};
use std::{
    env,
    io::{self, Read, Write},
    panic::{AssertUnwindSafe, catch_unwind},
    time::Duration,
};

const USAGE: &str = "Usage: arcana-world-overlay-gpui [options]
Elegant overlay: macOS, Windows and Linux. Wayland requires layer-shell or the Arcana Elegant GNOME Shell extension; no automatic XWayland fallback.
  -text string             text to display (default Arcana World)
  -anchor string           top-left, top, top-right, left (default), center, right, bottom-left, bottom, bottom-right
  -x float, -y float       logical anchor offsets; positive points inward at edges
  -width float             panel width in logical points (default 420)
  -height float            panel height in logical points (default 180)
  -padding string          one value or top,right,bottom,left (default 12,16,12,16)
  -font string             font family; empty uses the platform default
  -font-size float         logical points (default 16)
  -font-weight int         100..900 (default 500)
  -italic                  use italic font
  -outline                 draw a thin text outline (default true; disable with -outline=false)
  -text-alpha float        text opacity 0..1 (default 1)
  -background-alpha float  background opacity 0..1 (default 0.35)
  -display uint            macOS display ID or one-based Windows monitor index; 0 selects the default
  -output string           Linux output name or Windows display device name; alternative to -display
  -displays string         JSON array of stable display IDs; [] hides all; cannot combine with -display/-output
  -list-displays           print connected display IDs and names as JSON
  -display-config-stdin    read selection from stdin; requires -list-displays
  -clock                   append a live clock
  -stdin                   replace text with each input line; EOF retains the last line
  -demo                    continuously cycle sample chat messages
  -duration duration       close after this duration (e.g. 1m30s); 0 waits for Ctrl+C
  -reduced-motion          disable motion
  -unlocked                allow dragging the overlay
  -show-in-taskbar         show in macOS Dock or Windows taskbar; inactive on Linux; does not guarantee capture
  -align string            left (default), center, right
  -history-scale float     history font scale 0.5..1.5 (default 1)
  -latest-scale float      latest font scale 0.5..2 (default 1)
  -line-spacing float      line spacing 0..32 (default 3)
  -message-spacing float   message spacing 0..64 (default 8)
  -history-alpha float     history opacity multiplier 0..1 (default 0.95)
  -max-messages int        visible messages 1..100 (default 100)
  -max-lines int           wrapped lines per message 1..12 (default 4); only whole messages fit
  -gradient                use a gradient for the latest message
  -accent-start string     gradient start color #RRGGBB (default #FF4FA3)
  -accent-end string       gradient end color #RRGGBB (default #FF8FCB)
  -radius float            panel radius 0..64 (default 16)
  -border-alpha float      border opacity 0..1 (default 0.18)
  -shadow float            shadow strength 0..1 (default 0.3)
  -animation               message animation (default true)
  -animation-ms int        duration 0..2000 ms (default 320); 0 disables animation
  -animation-distance float distance 0..128 (default 10); 0 fades only
  -idle-hide               fade out when text stays unchanged and fade in on new text
  -idle-seconds int        idle delay 1..600 seconds (default 6)
  -managed                 managed host protocol on stdin/stdout; cannot combine with standalone options";

#[derive(Default)]
struct Options {
    config: Config,
    duration: Duration,
    clock: bool,
    stdin: bool,
    demo: bool,
    list: bool,
    selection: bool,
    managed: bool,
}

pub fn run(context: &mut String) -> Result<()> {
    let Some(mut options) = parse(env::args_os().skip(1).map(|arg| {
        arg.into_string()
            .unwrap_or_else(|value| value.to_string_lossy().into_owned())
    }))?
    else {
        return Ok(());
    };
    if options.managed {
        context.push_str(" mode=managed");
        return managed::serve();
    }
    let cfg = &mut options.config;
    *context = format!(
        " mode={} display={} output={:?} displays={:?}",
        if options.list {
            "list-displays"
        } else {
            "standalone"
        },
        cfg.display_id,
        cfg.output,
        cfg.displays
    );
    if options.selection {
        *cfg = selection(io::stdin().lock()).context("display selection")?;
    }
    cfg.validate()?;
    let (tx, rx) = initialize()?;
    let mode = if options.list {
        Mode::List
    } else {
        input::start(&mut options, tx)?;
        Mode::Standalone
    };
    let result = catch_unwind(AssertUnwindSafe(move || render(options.config, rx, mode)))
        .map_err(|_| anyhow::anyhow!("GPUI initialization failed"))??;
    if let Some(json) = result {
        writeln!(io::stdout().lock(), "{json}")?;
    }
    Ok(())
}

fn selection(input: impl Read) -> Result<Config> {
    const LIMIT: usize = 512 * 1024;
    let mut bytes = Vec::new();
    input.take((LIMIT + 1) as u64).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= LIMIT, "display selection exceeds 512 KiB");
    let mut value: serde_json::Value = serde_json::from_slice(&bytes)?;
    let fields = value
        .as_object_mut()
        .context("expected display configuration object")?;
    ensure!(
        fields.remove("backend").as_ref().and_then(|b| b.as_str()) == Some("gpui"),
        "display selection backend does not match this helper"
    );
    if let Some(colors) = fields.get_mut("colors").and_then(|v| v.as_object_mut()) {
        colors.retain(|key, value| {
            !matches!(
                key.as_str(),
                "text" | "background" | "captain" | "admiral" | "governor" | "super_chat"
            ) || value.as_str() != Some("")
        });
    }
    if let Some(q) = fields.get_mut("elegant").and_then(|v| v.as_object_mut()) {
        // 旧版默认的六条不是显式上限；新键优先，允许显式设置为六条。
        if let Some(legacy) = q.remove("max_messages")
            && legacy != 6
            && !legacy.is_null()
        {
            q.entry("message_limit").or_insert(legacy);
        }
    }
    let mut cfg: Config = serde_json::from_value(value)?;
    if cfg.chat_messages.is_empty() {
        cfg.text.retain(|c| c != '\0');
    }
    Ok(cfg)
}

fn boolean(value: Option<&str>) -> Result<bool> {
    match value {
        None | Some("true" | "True" | "TRUE" | "t" | "T" | "1") => Ok(true),
        Some("false" | "False" | "FALSE" | "f" | "F" | "0") => Ok(false),
        _ => bail!("expected a boolean flag value"),
    }
}

// 显示器 ID 等整数沿用自动进制，允许直接粘贴十六进制的原生编号。
fn integer(value: &str) -> Result<u64> {
    let digits = value.strip_prefix('+').unwrap_or(value);
    let (radix, digits) = match digits.as_bytes() {
        [b'0', b'x' | b'X', ..] => (16, &digits[2..]),
        [b'0', b'o' | b'O', ..] => (8, &digits[2..]),
        [b'0', b'b' | b'B', ..] => (2, &digits[2..]),
        [b'0', _, ..] => (8, digits),
        _ => (10, digits),
    };
    ensure!(!digits.starts_with('+'), "invalid integer");
    if digits.contains('_') {
        ensure!(
            !(digits.ends_with('_')
                || digits.contains("__")
                || (digits.starts_with('_') && radix == 10)),
            "invalid integer"
        );
        Ok(u64::from_str_radix(&digits.replace('_', ""), radix)?)
    } else {
        Ok(u64::from_str_radix(digits, radix)?)
    }
}

// 保留 Go flag 的单/双横杠、-name=value 及布尔开关语义。值本身可以以横杠开头。
fn parse(mut args: impl Iterator<Item = String>) -> Result<Option<Options>> {
    let mut options = Options::default();
    let cfg = &mut options.config;
    let q = &mut cfg.style.elegant;
    let mut legacy = false;
    let mut standalone = false;
    let mut listing = false;
    while let Some(arg) = args.next() {
        if arg == "--" && args.next().is_none() {
            break;
        }
        let flag = arg
            .strip_prefix("--")
            .or_else(|| arg.strip_prefix('-'))
            .filter(|s| !s.is_empty())
            .context("positional arguments are not supported")?;
        let (name, inline) = flag
            .split_once('=')
            .map_or((flag, None), |(name, v)| (name, Some(v)));
        let mut value = || {
            inline
                .map(str::to_owned)
                .or_else(|| args.next())
                .with_context(|| format!("flag needs an argument: -{name}"))
        };
        macro_rules! number {
            () => {
                value()?
                    .parse()
                    .with_context(|| format!("invalid value for -{name}"))?
            };
        }
        macro_rules! unsigned {
            () => {
                integer(&value()?)
                    .with_context(|| format!("invalid value for -{name}"))?
                    .try_into()
                    .with_context(|| format!("value out of range for -{name}"))?
            };
        }
        match name {
            "h" | "help" => {
                eprintln!("{USAGE}");
                return Ok(None);
            }
            "managed" => {
                options.managed = boolean(inline)?;
                continue;
            }
            "list-displays" => {
                options.list = boolean(inline)?;
                listing = true;
                continue;
            }
            "display-config-stdin" => {
                options.selection = boolean(inline)?;
                listing = true;
                continue;
            }
            "text" => cfg.text = value()?,
            "anchor" => cfg.position.anchor = value()?,
            "x" => cfg.position.x = number!(),
            "y" => cfg.position.y = number!(),
            "width" => cfg.width = number!(),
            "height" => cfg.height = number!(),
            "padding" => cfg.style.padding = padding(&value()?)?,
            "font" => cfg.style.font.family = value()?.into(),
            "font-size" => cfg.style.font.size = number!(),
            "font-weight" => cfg.style.font.weight = integer(&value()?)? as f32,
            "italic" => cfg.style.font.italic = boolean(inline)?,
            "outline" => cfg.style.outline = boolean(inline)?,
            "text-alpha" => cfg.style.text_alpha = number!(),
            "background-alpha" => cfg.style.background_alpha = number!(),
            "display" => {
                legacy = true;
                cfg.display_id = unsigned!();
            }
            "output" => {
                legacy = true;
                cfg.output = value()?;
            }
            "displays" => cfg.displays = Some(parse_displays(&value()?)?),
            "clock" => options.clock = boolean(inline)?,
            "stdin" => options.stdin = boolean(inline)?,
            "demo" => options.demo = boolean(inline)?,
            "reduced-motion" => cfg.reduced_motion = boolean(inline)?,
            "unlocked" => cfg.unlocked = boolean(inline)?,
            "show-in-taskbar" => q.show_in_taskbar = boolean(inline)?,
            "align" => q.alignment = value()?,
            "history-scale" => q.history_scale = number!(),
            "latest-scale" => q.latest_scale = number!(),
            "line-spacing" => q.line_spacing = number!(),
            "message-spacing" => q.message_spacing = number!(),
            "history-alpha" => q.history_alpha = number!(),
            "max-messages" => q.max_messages = unsigned!(),
            "max-lines" => q.max_lines = unsigned!(),
            "gradient" => q.gradient = boolean(inline)?,
            "accent-start" => q.accent_start = Color::parse(&value()?)?,
            "accent-end" => q.accent_end = Color::parse(&value()?)?,
            "radius" => q.corner_radius = number!(),
            "border-alpha" => q.border_alpha = number!(),
            "shadow" => q.shadow_strength = number!(),
            "animation" => q.animation_enabled = boolean(inline)?,
            "animation-ms" => q.animation_duration_ms = integer(&value()?)?,
            "animation-distance" => q.animation_distance = number!(),
            "idle-hide" => q.idle_hide_enabled = boolean(inline)?,
            "idle-seconds" => q.idle_hide_seconds = integer(&value()?)?,
            "duration" => options.duration = duration(&value()?).context("-duration")?,
            _ => bail!("flag provided but not defined: -{name}"),
        }
        standalone = true;
    }
    ensure!(
        !options.managed || !(standalone || listing),
        "-managed cannot be combined with standalone options"
    );
    ensure!(
        !options.list || !standalone,
        "-list-displays cannot be combined with other options"
    );
    ensure!(
        options.list || !options.selection,
        "-display-config-stdin requires -list-displays"
    );
    ensure!(
        !legacy || cfg.displays.is_none(),
        "-displays cannot be combined with -display or -output"
    );
    ensure!(
        options.clock as u8 + options.stdin as u8 + options.demo as u8 <= 1,
        "-clock, -stdin and -demo are mutually exclusive"
    );
    Ok(Some(options))
}

fn padding(input: &str) -> Result<Insets> {
    let mut values = input.split(',').map(|s| s.trim().parse::<f32>());
    let top = values.next().unwrap().context("-padding")?;
    let Some(right) = values.next() else {
        return Ok(Insets {
            top,
            right: top,
            bottom: top,
            left: top,
        });
    };
    let message = "-padding requires one value or top,right,bottom,left";
    let bottom = values.next().context(message)??;
    let left = values.next().context(message)??;
    ensure!(values.next().is_none(), "{message}");
    Ok(Insets {
        top,
        right: right?,
        bottom,
        left,
    })
}

// 与 Go time.ParseDuration 一样，允许混合单位和小数，逐段截去不足一纳秒的部分。
fn duration(input: &str) -> Result<Duration> {
    let mut rest = input.strip_prefix('+').unwrap_or(input);
    if rest == "0" || rest == "-0" {
        return Ok(Duration::ZERO);
    }
    ensure!(!rest.starts_with('-'), "must not be negative");
    ensure!(!rest.is_empty(), "missing duration");
    let mut nanos = 0u64;
    while !rest.is_empty() {
        let end = rest
            .find(|c: char| !c.is_ascii_digit() && c != '.')
            .context("missing duration unit")?;
        let (number, tail) = rest.split_at(end);
        let end = tail
            .find(|c: char| c.is_ascii_digit() || c == '.')
            .unwrap_or(tail.len());
        let (unit, left) = tail.split_at(end);
        let scale = match unit {
            "ns" => 1,
            "us" | "µs" | "μs" => 1000,
            "ms" => 1_000_000,
            "s" => 1_000_000_000,
            "m" => 60_000_000_000,
            "h" => 3_600_000_000_000,
            _ => bail!("invalid duration unit"),
        };
        let (whole, part) = number.split_once('.').unwrap_or((number, ""));
        ensure!(
            !(whole.is_empty() && part.is_empty()) && part.bytes().all(|b| b.is_ascii_digit()),
            "invalid duration"
        );
        let n = if whole.is_empty() {
            0u64
        } else {
            whole.parse()?
        };
        let fraction = part.bytes().rev().fold(0u64, |acc, digit| {
            (acc + u64::from(digit - b'0') * scale) / 10
        });
        nanos = n
            .checked_mul(scale)
            .and_then(|v| v.checked_add(fraction))
            .and_then(|v| nanos.checked_add(v))
            .filter(|v| *v <= i64::MAX as u64)
            .context("duration out of range")?;
        rest = left;
    }
    Ok(Duration::from_nanos(nanos))
}
