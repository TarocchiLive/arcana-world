use std::collections::HashMap;
use std::ops::Range;
use std::path::Path;

use text_to_phonemes::G2p;

use super::{Model, normalize};

// 词典总计数百万个音素，存储时不必按模型张量的 i64 展开。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Phone {
    pub id: u8,
    pub tone: u8,
}

pub(super) struct Tokens {
    ids: HashMap<Box<str>, u8>,
    pub space: Option<Phone>,
}

fn read(assets: &Path, file: &str) -> Result<String, String> {
    std::fs::read_to_string(assets.join(file)).map_err(|e| format!("{file}: {e}"))
}

impl Tokens {
    pub fn load(assets: &Path, model: Model) -> Result<Self, String> {
        let mut ids = HashMap::new();
        for line in read(assets, "tokens.txt")?.lines() {
            // 空格本身也是音素，不能 trim 或 split_whitespace。
            let (symbol, id) = line.rsplit_once(' ').ok_or("invalid tokens.txt entry")?;
            let id = id.parse::<u8>().map_err(|_| "invalid tokens.txt id")?;
            if symbol.is_empty() || ids.insert(Box::<str>::from(symbol), id).is_some() {
                return Err("invalid tokens.txt symbol".into());
            }
        }
        let mut tokens = Self { ids, space: None };
        if model != Model::Melo {
            tokens.space = Some(tokens.character(' ')?);
        }
        if model != Model::Kokoro && tokens.id("_")? != 0
            || model == Model::Piper && (tokens.id("^")? != 1 || tokens.id("$")? != 2)
        {
            return Err("unexpected TTS boundary tokens".into());
        }
        Ok(tokens)
    }

    fn id(&self, key: &str) -> Result<u8, String> {
        self.ids
            .get(key)
            .copied()
            .ok_or_else(|| format!("missing TTS token: {key}"))
    }

    pub fn character(&self, ch: char) -> Result<Phone, String> {
        Ok(Phone {
            id: self.id(ch.encode_utf8(&mut [0; 4]))?,
            tone: 0,
        })
    }

    // 英文优先查模型词典。未收录的名字和新词用 CMUdict 及其字母上下文模型发音。
    pub fn english_oov(
        &self,
        model: Model,
        g2p: &G2p,
        word: &str,
        out: &mut Vec<Phone>,
    ) -> Result<(), String> {
        if model == Model::Melo {
            for mut symbol in g2p.arpabet(word) {
                // Melo 的辅音为 7，元音按无重音、主重音、次重音对应 8、9、10。
                let tone = if let Some(digit) =
                    symbol.as_bytes().last().copied().filter(u8::is_ascii_digit)
                {
                    symbol.pop();
                    8 + (digit - b'0')
                } else {
                    7
                };
                symbol.make_ascii_lowercase();
                out.push(Phone {
                    id: self.id(&symbol)?,
                    tone,
                });
            }
        } else {
            // 将英语 IPA 转成 Kokoro/Misaki 词典使用的合字、双元音和卷舌元音。
            let ipa = g2p.word(word);
            let mut chars = ipa.chars().peekable();
            while let Some(ch) = chars.next() {
                let merged = match (ch, chars.peek().copied()) {
                    ('t', Some('ʃ')) => 'ʧ',
                    ('d', Some('ʒ')) => 'ʤ',
                    ('e', Some('ɪ')) => 'A',
                    ('a', Some('ɪ')) => 'I',
                    ('o', Some('ʊ')) => 'O',
                    ('a', Some('ʊ')) => 'W',
                    ('ɔ', Some('ɪ')) => 'Y',
                    _ => {
                        match ch {
                            'ː' | 'ʲ' | '\u{329}' => continue,
                            'ɚ' | 'ɜ' => {
                                out.push(self.character(if ch == 'ɚ' { 'ə' } else { 'ɜ' })?);
                                chars.next_if_eq(&'ː');
                                if chars.peek() != Some(&'ɹ') {
                                    out.push(self.character('ɹ')?);
                                }
                            }
                            _ => out.push(self.character(ch)?),
                        }
                        continue;
                    }
                };
                chars.next();
                out.push(self.character(merged)?);
            }
        }
        Ok(())
    }
}

#[derive(Default)]
pub(super) struct Lexicon {
    entries: HashMap<Box<str>, Range<usize>>,
    phones: Vec<Phone>,
    max_han_bytes: usize,
}

impl Lexicon {
    pub fn load(
        assets: &Path,
        tokens: &Tokens,
        model: Model,
        speaker: u32,
    ) -> Result<Self, String> {
        let mut lex = Self::default();
        let files: &[&str] = match model {
            Model::Melo => &["lexicon.txt"],
            Model::Kokoro if speaker == 2 => &["lexicon-zh.txt", "lexicon-gb-en.txt"],
            Model::Kokoro => &["lexicon-zh.txt", "lexicon-us-en.txt"],
            Model::Piper => return Ok(lex),
        };
        for file in files {
            let text = read(assets, file)?;
            lex.entries.reserve(text.lines().count());
            for (index, line) in text.lines().enumerate() {
                let (word, fields) = line
                    .split_once(' ')
                    .ok_or_else(|| format!("{file}:{}: missing pronunciation", index + 1))?;
                // Kokoro 用问号标注词典中没有读音的字，不能当成模型符号。
                if fields == "❓" {
                    continue;
                }
                let start = lex.phones.len();
                let symbols = fields.split_ascii_whitespace();
                if model == Model::Melo {
                    // 同一行前半是音素，后半是逐音素声调。借用字段，避免逐词分配临时数组。
                    let n = symbols.clone().count();
                    if n % 2 != 0 {
                        return Err(format!("{file}:{}: mismatched tones", index + 1));
                    }
                    let tones = symbols.clone().skip(n / 2);
                    for (symbol, tone) in symbols.zip(tones) {
                        let tone = tone
                            .parse()
                            .ok()
                            .filter(|&t| t <= 10)
                            .ok_or_else(|| format!("{file}:{}: invalid tone", index + 1))?;
                        lex.phones.push(Phone {
                            id: tokens.id(symbol)?,
                            tone,
                        });
                    }
                } else {
                    for symbol in symbols {
                        lex.phones.push(Phone {
                            id: tokens.id(symbol)?,
                            tone: 0,
                        });
                    }
                }
                if lex.phones.len() == start || word.is_empty() {
                    return Err(format!("{file}:{}: empty entry", index + 1));
                }
                if word.starts_with(normalize::han) {
                    lex.max_han_bytes = lex.max_han_bytes.max(word.len());
                }
                lex.entries.insert(word.into(), start..lex.phones.len());
            }
        }
        if model == Model::Melo {
            // Melo 的 new_heteronym 规则还单列了“行长、还我”，但词表仅收录长词。
            // 每个汉字对应两个音素，从同一词典的长词借用相应片段，不硬编码音素编号。
            for (word, source, offset) in [("行长", "副行长", 2), ("还我", "还我河山", 0)]
            {
                if let Some(range) = lex.entries.get(source) {
                    let start = range.start + offset;
                    if start + 4 <= range.end {
                        lex.entries.entry(word.into()).or_insert(start..start + 4);
                    }
                }
            }
        }
        Ok(lex)
    }

    pub fn get(&self, word: &str) -> Option<&[Phone]> {
        self.entries
            .get(word)
            .map(|range| &self.phones[range.clone()])
    }

    // 按词典中的最长词匹配多音字；不可跨空白、标点或语言边界拼词。
    pub fn longest(&self, text: &str) -> Option<(usize, &[Phone])> {
        let prefix = &text[..text.floor_char_boundary(self.max_han_bytes)];
        let end = prefix.find(|c| !normalize::han(c)).unwrap_or(prefix.len());
        prefix[..end].char_indices().rev().find_map(|(i, c)| {
            let n = i + c.len_utf8();
            self.get(&text[..n]).map(|phones| (n, phones))
        })
    }
}
