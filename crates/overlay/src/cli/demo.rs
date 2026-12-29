use crate::config::{Config, Emote, Message};
use anyhow::Result;
use serde::Deserialize;
use std::env;

#[derive(Deserialize)]
struct Catalog {
    #[serde(rename = "overlay.ui.demo_text")]
    lines: String,
}

fn english() -> bool {
    #[cfg(target_os = "macos")]
    {
        use objc2_foundation::NSLocale;
        if let Some(language) = NSLocale::preferredLanguages().firstObject() {
            return !chinese(&language.to_string());
        }
    }
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .find_map(|name| {
            let language = env::var(name).ok()?;
            (!language.trim().is_empty()).then(|| !chinese(language.trim()))
        })
        .unwrap_or(false)
}

fn chinese(language: &str) -> bool {
    language
        .split(['_', '-', '.', '@'])
        .next()
        .is_some_and(|s| s.eq_ignore_ascii_case("zh"))
}

// 复用两种浮层的示例词条，不依赖可执行文件旁的翻译文件。
pub(super) fn lines() -> Result<Vec<(String, Message)>> {
    let data = if english() {
        include_str!("../../../../internal/i18n/locales/en/overlay.json")
    } else {
        include_str!("../../../../internal/i18n/locales/zh-CN/overlay.json")
    };
    let source = serde_json::from_str::<Catalog>(data)?.lines;
    Ok(source
        .split('\n')
        .enumerate()
        .map(|(i, text)| (text.to_owned(), message(text, i)))
        .collect())
}

fn emote(name: &str) -> Option<String> {
    let key = match name {
        "来了来了" | "I'm here" => "61e790813c51eab55ebe0699df1e9834c90b68ba",
        "稳住能赢" | "You've got this" => "b3495aaa935b045bfc2e1d52738ea7b124e0d552",
        "打call" | "Cheering" => "fa1eb4dce3ad198bb8650499830560886ce1116c",
        "花" | "Flower" => "7dd2ef03e13998575e4d8a803c6e12909f94e72b",
        "笑哭" | "LOL" => "c5436c6806c32b28d471bb23d42f0f8f164a187a",
        "比心" | "Heart" => "4e029593562283f00d39b99e0557878c4199c71d",
        "哇" | "Wow" => "650c3e22c06edcbca9756365754d38952fc019c3",
        "鼓掌" | "Clap" => "d581d0bc30c8f9712b46ec02303579840c72c42d",
        _ => return None,
    };
    Some(format!("https://i0.hdslb.com/bfs/live/{key}.png"))
}

fn message(text: &str, index: usize) -> Message {
    let mut row = Message::default();
    if let Some(end) = text.find(['：', ':', ' ']).filter(|end| *end > 0) {
        row.author.username = text[..end].into();
        row.author.name_end = end;
        if index.is_multiple_of(2) {
            row.author.medal_name = "Arcana".into();
            row.author.medal_level = 8 + index as u64;
        }
    }
    let mut rest = &text[row.author.name_end..];
    while row.emotes.len() < 8 {
        let Some((_, tail)) = rest.split_once('[') else {
            break;
        };
        let Some((name, next)) = tail.split_once(']') else {
            break;
        };
        if let Some(url) = emote(name) {
            row.emotes.push(Emote {
                start: text.len() - tail.len() - 1,
                end: text.len() - next.len(),
                url,
            });
        }
        rest = next;
    }
    row
}

pub(super) fn frame(cfg: &mut Config, lines: &[(String, Message)], first: usize, count: usize) {
    cfg.chat_messages.reserve(count);
    cfg.text_roles.reserve(count);
    for line in 0..count {
        let index = (first + line) % lines.len();
        if line != 0 {
            cfg.text.push('\n');
        }
        let (text, message) = &lines[index];
        cfg.text.push_str(text);
        cfg.text_roles.push('n');
        cfg.chat_messages.push(Message {
            line,
            ..message.clone()
        });
    }
}
