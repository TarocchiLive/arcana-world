use crate::config::{Config, Message};
use anyhow::{Result, bail, ensure};
use arcana_bridge::{OVERLAY_LIMIT, OverlayFrame, overlay_frame::Body, read_frame};
use std::env;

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

pub(super) struct Demo {
    text: String,
    roles: String,
    messages: Vec<Message>,
    first: usize,
    count: usize,
}

impl Demo {
    pub(super) fn load(cfg: &mut Config) -> Result<Self> {
        // 由 `make overlay-demo` 生成，`make check` 校验与 Go 模板一致。
        let mut data: &[u8] = if english() {
            include_bytes!("../../demo/en.bin")
        } else {
            include_bytes!("../../demo/zh-CN.bin")
        };
        let frame: OverlayFrame = read_frame(&mut data, &mut Vec::new(), OVERLAY_LIMIT)?;
        let Some(Body::Config(snapshot)) = frame.body else {
            bail!("expected overlay demo snapshot");
        };
        // 仅取事件和配色，位置、字体、动效等仍使用命令行选项。
        let sample = Config::try_from(*snapshot)?;
        ensure!(
            !sample.chat_messages.is_empty()
                && sample.chat_messages.len() == sample.text_roles.len(),
            "invalid overlay demo messages"
        );
        cfg.style.colors = sample.style.colors;
        cfg.text.clear();
        Ok(Self {
            text: sample.text,
            roles: sample.text_roles,
            messages: sample.chat_messages,
            first: 0,
            count: 0,
        })
    }

    pub(super) fn advance(&mut self, cfg: &mut Config) {
        if self.count < self.messages.len().min(cfg.style.elegant.max_messages) {
            self.count += 1;
        } else {
            self.first = (self.first + 1) % self.messages.len();
        }
        let lines = self
            .text
            .split('\n')
            .zip(self.roles.bytes())
            .zip(&self.messages);
        cfg.chat_messages.reserve(self.count);
        cfg.text_roles.reserve(self.count);
        for (line, ((text, role), message)) in
            lines.cycle().skip(self.first).take(self.count).enumerate()
        {
            if line != 0 {
                cfg.text.push('\n');
            }
            cfg.text.push_str(text);
            cfg.text_roles.push(role as char);
            cfg.chat_messages.push(Message {
                line,
                ..message.clone()
            });
        }
    }
}
