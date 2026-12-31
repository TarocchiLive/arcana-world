use std::fmt::Write;
use std::sync::LazyLock;

use regex::Regex;
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

pub(super) fn han(c: char) -> bool {
    matches!(c, '\u{3400}'..='\u{9fff}' | '\u{20000}'..='\u{323af}')
}

// 先识别日期、时刻和分组电话号码，再匹配普通数字，避免把分隔符读成负号或小数点。
static NUMBER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?x)
        (?P<date>[0-9]{4}[-/.年][0-9]{1,2}[-/.月][0-9]{1,2}[日号]?|[0-9]{1,2}/[0-9]{1,2}/[0-9]{4})
        | (?P<time>[0-9]{1,2}:[0-5][0-9](?::[0-5][0-9])?)
        | (?P<phone>(?:\+[0-9]{1,3}[-\x20]?)?(?:
            \(?[0-9]{3,4}\)?[-\x20][0-9]{3,4}[-\x20][0-9]{4}
            |0[0-9]{2,3}[-\x20][0-9]{7,8}|[0-9]{3}[-\x20][0-9]{4}
            |1[3-9][0-9]{9}|[0-9]{10})(?-u:\b))
        | (?P<number>[-+]?(?:[0-9]{1,3}(?:,[0-9]{3})+|[0-9]+)(?:\.[0-9]+)?%?)
    ",
    )
    .unwrap()
});

pub(super) fn text(input: &str, chinese_default: bool, piper: bool) -> String {
    let mut clean = String::with_capacity(input.len());
    // 在兼容分解之前区分中文逗号与千分位；分解全角英数、重音字母后再交给英文 G2P。
    let mut chinese = false;
    let mut english = false;
    let chars = input.chars().map(|ch| match ch {
        '，' => '、',
        '…' => '⋯',
        '〇' => '零',
        '−' => '-',
        '’' | '‘' => '\'',
        _ => ch,
    });
    for c in chars.nfkd() {
        match c {
            c if han(c) && !piper => {
                chinese = true;
                clean.push(c);
            }
            'a'..='z' | 'A'..='Z' => {
                english = true;
                clean.push(c);
            }
            '、' => clean.push_str(", "),
            '—' | '–' | '~' => clean.push(c),
            '。' => clean.push_str(". "),
            '⋯' => clean.push_str("… "),
            '!' | '?' | ';' => {
                clean.push(c);
                clean.push(' ');
            }
            '\n' | '\r' => clean.push('\n'),
            c if is_combining_mark(c) => (),
            '0'..='9'
            | ','
            | '.'
            | ':'
            | '\''
            | '$'
            | '£'
            | '€'
            | '%'
            | '-'
            | '+'
            | '('
            | ')'
            | '/'
            | '='
            | '&'
            | '@'
            | '#'
            | '°' => clean.push(c),
            _ => clean.push(' '),
        }
    }
    let zh = !piper && (chinese || !english && chinese_default);
    let mut out = String::with_capacity(clean.len());
    let mut from = 0;
    let mut previous_number = false;
    for caps in NUMBER.captures_iter(&clean) {
        let m = caps.get(0).unwrap();
        let before = &clean[from..m.start()];
        let after = &clean[m.end()..];
        let mut raw = m.as_str();
        from = m.end();
        let prefix = before.trim_end_matches([' ', ':']);
        let en_context = prefix
            .ends_with(|c: char| c.is_ascii_alphabetic() || matches!(c, '$' | '£' | '€'))
            || after
                .trim_start()
                .starts_with(|c: char| c.is_ascii_alphabetic());
        let zh_number = zh
            && (!en_context
                || prefix.ends_with(han)
                || after.starts_with(han)
                || raw.contains('年'));
        // 只连接两个按中文读出的普通数字。紧贴右端的连字符会被正则收进符号位。
        let current_number = zh_number && caps.name("number").is_some();
        match before.trim() {
            "" if previous_number && current_number && raw.starts_with('-') => {
                out.push('到');
                raw = &raw[1..];
            }
            "-" | "~" | "–" | "—" if previous_number && current_number => out.push('到'),
            _ => prose(&mut out, before),
        }
        previous_number = current_number;
        if caps.name("date").is_some() {
            if !date(&mut out, raw, zh_number) {
                // 日期格式相似但月、日越界时，仍逐组读出数字。
                for part in raw
                    .split(|c: char| !c.is_ascii_digit())
                    .filter(|s| !s.is_empty())
                {
                    if zh_number {
                        integer(&mut out, part);
                    } else {
                        out.push(' ');
                        out.push_str(part);
                    }
                }
            }
        } else if caps.name("time").is_some() && zh_number {
            time(&mut out, raw);
        } else if caps.name("phone").is_some()
            || raw.bytes().all(|c| c.is_ascii_digit())
                && ["电话", "手机", "拨打", "热线", "call", "phone", "tel"]
                    .iter()
                    .any(|s| prefix.ends_with(*s))
        {
            phone(&mut out, raw, zh_number);
        } else if zh_number {
            number(&mut out, raw, after);
        } else {
            // 保留金额、序数词、时间等上下文，交给英文规范化器处理。
            out.push_str(raw);
        }
    }
    prose(&mut out, &clean[from..]);
    out
}

// 英文规范化器按空白分词。隔开无空格的分句和运算符，避免连续符号触发递归分词。
fn prose(out: &mut String, text: &str) {
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            ',' | ':' | '+' | '=' | '&' | '@' | '#' | '°' => {
                out.push(c);
                out.push(' ');
            }
            '—' | '–' => out.push_str(", "),
            '(' | ')' | '/' | '-' | '~' => out.push(' '),
            '.' if chars.peek() == Some(&'.') => {
                while chars.next_if_eq(&'.').is_some() {}
                out.push_str("… ");
            }
            '.' if chars.peek().is_some_and(char::is_ascii_uppercase)
                && out
                    .as_bytes()
                    .iter()
                    .rev()
                    .take(2)
                    .all(u8::is_ascii_alphabetic) =>
            {
                out.push_str(". ")
            }
            _ => out.push(c),
        }
    }
}

const DIGITS: [char; 10] = ['零', '一', '二', '三', '四', '五', '六', '七', '八', '九'];

fn digits(out: &mut String, s: &str) {
    out.extend(s.bytes().map(|d| DIGITS[(d - b'0') as usize]));
}

fn integer(out: &mut String, s: &str) {
    let s = s.trim_start_matches('0');
    if s.is_empty() {
        out.push('零');
        return;
    }
    if s.len() > 16 {
        digits(out, s);
        return;
    }
    // 每四位为一级。全零的级不读单位；跨级空位只补一次零。
    let mut zero = false;
    let mut nonempty = false;
    for (i, d) in s.bytes().enumerate() {
        let pos = s.len() - i - 1;
        if d == b'0' {
            zero = true;
        } else {
            if zero {
                out.push('零');
                zero = false;
            }
            if !(i == 0 && pos % 4 == 1 && d == b'1') {
                out.push(DIGITS[(d - b'0') as usize]);
            }
            out.push_str(["", "十", "百", "千"][pos % 4]);
            nonempty = true;
        }
        if pos.is_multiple_of(4) && nonempty {
            out.push_str(["", "万", "亿", "万亿"][pos / 4]);
            nonempty = false;
        }
    }
}

fn number(out: &mut String, raw: &str, after: &str) {
    if raw.starts_with('-') {
        out.push('负');
    } else if raw.starts_with('+') {
        out.push('加');
    }
    if raw.ends_with('%') {
        out.push_str("百分之");
    }
    let raw = raw.trim_start_matches(['-', '+']).trim_end_matches('%');
    let (whole, fraction) = raw.split_once('.').unwrap_or((raw, ""));
    if whole.contains(',') {
        integer(out, &whole.replace(',', ""));
    } else if whole.len() == 4 && after.starts_with('年')
        || whole.starts_with('0') && !after.starts_with(['月', '日', '号', '时', '分', '秒'])
    {
        digits(out, whole);
    } else {
        integer(out, whole);
    }
    if !fraction.is_empty() {
        out.push('点');
        digits(out, fraction);
    }
}

fn date(out: &mut String, raw: &str, zh: bool) -> bool {
    let mut parts = raw.split(|c: char| !c.is_ascii_digit());
    let (a, b, c) = (
        parts.next().unwrap(),
        parts.next().unwrap(),
        parts.next().unwrap(),
    );
    let (year, month, day) = if a.len() == 4 { (a, b, c) } else { (c, a, b) };
    let month_num = month.parse::<usize>().unwrap();
    let day_num = day.parse::<usize>().unwrap();
    if !(1..=12).contains(&month_num) || !(1..=31).contains(&day_num) {
        return false;
    }
    if zh {
        digits(out, year);
        out.push('年');
        integer(out, month);
        out.push('月');
        integer(out, day);
        out.push(if raw.ends_with('号') { '号' } else { '日' });
    } else {
        let month_name = [
            "January",
            "February",
            "March",
            "April",
            "May",
            "June",
            "July",
            "August",
            "September",
            "October",
            "November",
            "December",
        ][month_num - 1];
        let suffix = match day_num {
            1 | 21 | 31 => "st",
            2 | 22 => "nd",
            3 | 23 => "rd",
            _ => "th",
        };
        write!(out, "{month_name} {day_num}{suffix} {year}").unwrap();
    }
    true
}

fn time(out: &mut String, raw: &str) {
    for (part, unit) in raw.split(':').zip(['点', '分', '秒']) {
        if unit != '点' && part.starts_with('0') && part != "00" {
            out.push('零');
        }
        integer(out, part);
        out.push(unit);
    }
}

fn phone(out: &mut String, raw: &str, zh: bool) {
    if raw.starts_with('+') {
        out.push_str(if zh { "加" } else { "plus " });
    }
    for d in raw.bytes().filter(u8::is_ascii_digit) {
        let i = (d - b'0') as usize;
        if zh {
            out.push(if i == 1 { '幺' } else { DIGITS[i] });
        } else {
            out.push(' ');
            out.push(char::from(d));
        }
    }
}
