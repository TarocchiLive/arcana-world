//! 本地模型的文本前端。分段上限按插入边界符和 blank 之后的张量长度计算。

mod lexicon;
mod normalize;

use std::path::Path;

use text_to_phonemes::{G2p, Tok};

use self::lexicon::{Lexicon, Phone, Tokens};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Model {
    Melo,
    Kokoro,
    Piper,
}

pub(crate) struct Frontend {
    model: Model,
    chinese_default: bool,
    tokens: Tokens,
    lexicon: Lexicon,
    g2p: G2p,
}

pub(crate) struct Segment {
    pub ids: Vec<i64>,
    pub tones: Vec<i64>,
}

impl Frontend {
    pub fn load(provider: &str, assets: &Path, speaker: u32) -> Result<Self, String> {
        let model = match provider {
            "melo" => Model::Melo,
            "kokoro" => Model::Kokoro,
            "piper" => Model::Piper,
            _ => return Err(format!("unknown TTS provider: {provider}")),
        };
        let tokens = Tokens::load(assets, model)?;
        let lexicon = Lexicon::load(assets, &tokens, model, speaker)?;
        Ok(Self {
            model,
            // Kokoro 的 0、1、2 号音色分别为两位美音和一位英音。
            chinese_default: model == Model::Melo || model == Model::Kokoro && speaker >= 3,
            tokens,
            lexicon,
            g2p: G2p::new(),
        })
    }

    pub fn encode(&self, text: &str) -> Result<Vec<Segment>, String> {
        let text = normalize::text(text, self.chinese_default, self.model == Model::Piper);
        let mut out = Segments::new(self.model, &self.tokens);
        let mut rest = text.as_str();
        while let Some(c) = rest.chars().next() {
            if normalize::han(c) {
                if let Some((len, phones)) = self.lexicon.longest(rest) {
                    out.word(phones, false);
                    rest = &rest[len..];
                    continue;
                }
            } else if matches!(c, ',' | ';' | ':' | '.' | '!' | '?' | '…' | '\n') {
                // 英文分词器会忽略开头的标点；这里保留汉字后的停顿。
                out.punctuation(c)?;
            } else if !c.is_whitespace() {
                let end = rest
                    .find(|ch| normalize::han(ch) || ch == '\n')
                    .unwrap_or(rest.len());
                self.english(&rest[..end], &mut out)?;
                rest = &rest[end..];
                continue;
            }
            rest = &rest[c.len_utf8()..];
        }
        out.finish()
    }

    fn english(&self, text: &str, out: &mut Segments<'_>) -> Result<(), String> {
        let mut phones = Vec::new();
        for sentence in self.g2p.normalize(text) {
            if self.model == Model::Piper {
                // 按整句做弱读、连读和重音，再在单词边界切段。
                for word in self.g2p.sentence_ipa(&sentence).split_whitespace() {
                    let spoken = word.trim_end_matches([',', ';', ':', '.', '!', '?']);
                    phones.clear();
                    for ch in spoken.chars() {
                        phones.push(self.tokens.character(ch)?);
                    }
                    out.word(&phones, true);
                    for ch in word[spoken.len()..].chars() {
                        out.punctuation(ch)?;
                    }
                }
                continue;
            }
            for token in &sentence {
                let mut buf = [0; 4];
                let word = match token {
                    Tok::Punct(c) => {
                        out.punctuation(*c)?;
                        continue;
                    }
                    Tok::Letter('a') if self.model == Model::Melo => "a(2)",
                    Tok::Letter(c) => c.encode_utf8(&mut buf),
                    Tok::Word(w) => w.as_str(),
                };
                if let Some(entry) = self.lexicon.get(word) {
                    out.word(entry, true);
                } else {
                    phones.clear();
                    self.tokens
                        .english_oov(self.model, &self.g2p, word, &mut phones)?;
                    out.word(&phones, true);
                }
            }
        }
        Ok(())
    }
}

// 标点本身负责语调和停顿，句末直接结束当前段，不额外拼接固定长度的静音。
// 长句优先回退到最近的逗号，其次按词切；单词本身过长才拆音素。
struct Segments<'a> {
    model: Model,
    tokens: &'a Tokens,
    pending: Vec<Phone>,
    clause: usize,
    english: bool,
    result: Vec<Segment>,
}

impl<'a> Segments<'a> {
    fn new(model: Model, tokens: &'a Tokens) -> Self {
        Self {
            model,
            tokens,
            pending: Vec::new(),
            clause: 0,
            english: false,
            result: Vec::new(),
        }
    }

    fn word(&mut self, phones: &[Phone], english: bool) {
        // 每段最多 100 个标记，扣除边界符和 blank 后再预留一个标点位。
        let limit = match self.model {
            Model::Melo => 48,
            Model::Piper => 47,
            Model::Kokoro => 97,
        };
        for part in phones.chunks(limit) {
            let space = self.tokens.space.filter(|_| english || self.english);
            let needed = part.len() + usize::from(space.is_some());
            if self.pending.len() + needed > limit {
                let cut = if self.clause != 0 && self.pending.len() - self.clause + needed <= limit
                {
                    self.clause
                } else {
                    self.pending.len()
                };
                self.flush(cut);
            }
            if !self.pending.is_empty()
                && let Some(space) = space
            {
                self.pending.push(space);
            }
            self.pending.extend_from_slice(part);
            self.english = english;
        }
    }

    fn punctuation(&mut self, c: char) -> Result<(), String> {
        if self.pending.is_empty() {
            return Ok(());
        }
        let c = match c {
            '\n' => '.',
            ':' | ';' if self.model == Model::Melo => ',',
            '…' if self.model == Model::Piper => '.',
            _ => c,
        };
        let end = matches!(c, '.' | '?' | '!' | '…');
        if self.clause == self.pending.len() {
            if !end {
                return Ok(());
            }
            self.pending.pop();
        }
        self.pending.push(self.tokens.character(c)?);
        self.english = false;
        self.clause = self.pending.len();
        if end {
            self.flush(self.clause);
        }
        Ok(())
    }

    fn flush(&mut self, cut: usize) {
        if cut == 0 {
            return;
        }
        let melo = self.model == Model::Melo;
        let blank = self.model != Model::Kokoro;
        let len = match self.model {
            Model::Melo => 2 * cut + 1,
            Model::Piper => 2 * cut + 3,
            Model::Kokoro => cut + 2,
        };
        let mut ids = Vec::with_capacity(len);
        let mut tones = Vec::with_capacity(if melo { len } else { 0 });
        // Piper 的起始符后也要插入 PAD，首个音素与后续音素的两侧都有空位。
        if self.model == Model::Piper {
            ids.push(1);
        }
        ids.push(0);
        if melo {
            tones.push(0);
        }
        for phone in &self.pending[..cut] {
            ids.push(i64::from(phone.id));
            if blank {
                ids.push(0);
            }
            if melo {
                tones.extend([i64::from(phone.tone), 0]);
            }
        }
        if !melo {
            ids.push(if self.model == Model::Piper { 2 } else { 0 });
        }
        self.result.push(Segment { ids, tones });
        let skip_space = self
            .pending
            .get(cut)
            .is_some_and(|p| Some(*p) == self.tokens.space);
        self.pending.drain(..cut + usize::from(skip_space));
        self.clause = 0;
    }

    fn finish(mut self) -> Result<Vec<Segment>, String> {
        self.flush(self.pending.len());
        if self.result.is_empty() {
            return Err("no pronounceable text for this TTS model".into());
        }
        Ok(self.result)
    }
}
