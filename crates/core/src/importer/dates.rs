//! Date recognition for diary text: "2023-05-01", "2023/5/1", "2023.5.1", "20230501",
//! "2023年5月1日", "二〇二三年五月一日", "5月1日", "May 1, 2023", "1 May 2023".
//! Hand-rolled (no regex crate) to keep the binary small.

use crate::util::valid_date;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Found {
    pub y: Option<i32>,
    pub m: u32,
    pub d: u32,
    /// Byte length of the matched prefix in the *normalized* string.
    pub len: usize,
}

const MONTHS: [&str; 12] = ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];

/// Full-width digits → ASCII; Chinese numerals inside a date → ASCII digits.
pub fn normalize(s: &str) -> String {
    let mapped: String = s
        .chars()
        .map(|c| match c {
            '０'..='９' => char::from_u32(c as u32 - '０' as u32 + '0' as u32).unwrap(),
            '／' => '/',
            '－' => '-',
            '．' => '.',
            _ => c,
        })
        .collect();
    let conv: Vec<char> = convert_cn_numerals(&mapped).chars().collect();
    // Drop spaces inside dates: "2023 年 5 月 1 日" → "2023年5月1日".
    let mut out = String::with_capacity(conv.len());
    for (i, &c) in conv.iter().enumerate() {
        if c == ' ' {
            let prev = conv[..i].iter().rev().find(|c| **c != ' ');
            let next = conv[i + 1..].iter().find(|c| **c != ' ');
            if let (Some(p), Some(n)) = (prev, next) {
                if (p.is_ascii_digit() && "年月日号".contains(*n)) || ("年月".contains(*p) && n.is_ascii_digit()) {
                    continue;
                }
            }
        }
        out.push(c);
    }
    out
}

fn cn_digit(c: char) -> Option<u32> {
    Some(match c {
        '〇' | '零' | 'O' => 0,
        '一' => 1,
        '二' | '两' => 2,
        '三' => 3,
        '四' => 4,
        '五' => 5,
        '六' => 6,
        '七' => 7,
        '八' => 8,
        '九' => 9,
        _ => return None,
    })
}

/// Rewrites runs like "二〇二三年五月十二日" into "2023年5月12日". Only touches runs
/// immediately followed by 年/月/日/号 so prose like "一个人" is left alone.
fn convert_cn_numerals(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < chars.len() {
        let start = i;
        while i < chars.len() && (cn_digit(chars[i]).is_some() || chars[i] == '十') && chars[i] != 'O' {
            i += 1;
        }
        if i > start && i < chars.len() && matches!(chars[i], '年' | '月' | '日' | '号') {
            let run = &chars[start..i];
            let val = if chars[i] == '年' {
                run.iter().map(|c| cn_digit(*c).unwrap_or(0).to_string()).collect::<String>()
            } else {
                cn_small(run).map(|v| v.to_string()).unwrap_or_else(|| run.iter().collect())
            };
            out.push_str(&val);
            continue;
        }
        if i == start {
            out.push(chars[i]);
            i += 1;
        } else {
            out.extend(&chars[start..i]);
        }
    }
    out
}

/// 1..=31 written as 一, 十, 十二, 二十, 二十一, 三十一.
fn cn_small(run: &[char]) -> Option<u32> {
    match run {
        [a] if *a == '十' => Some(10),
        [a] => cn_digit(*a),
        ['十', b] => Some(10 + cn_digit(*b)?),
        [a, '十'] => Some(cn_digit(*a)? * 10),
        [a, '十', b] => Some(cn_digit(*a)? * 10 + cn_digit(*b)?),
        _ => None,
    }
}

fn digits(b: &[u8], i: usize, max: usize) -> (u32, usize) {
    let mut v = 0u32;
    let mut n = 0;
    while n < max && i + n < b.len() && b[i + n].is_ascii_digit() {
        v = v * 10 + (b[i + n] - b'0') as u32;
        n += 1;
    }
    (v, n)
}

/// Matches a date at the very start of `s` (already normalized).
pub fn date_at_start(s: &str) -> Option<Found> {
    let b = s.as_bytes();
    // Numeric forms beginning with a 4-digit year.
    let (y, yn) = digits(b, 0, 4);
    if yn == 4 {
        // 20230501
        let (md, mdn) = digits(b, 4, 4);
        if mdn == 4 && !b.get(8).is_some_and(|c| c.is_ascii_digit()) {
            let (m, d) = (md / 100, md % 100);
            if valid_date(y as i32, m, d) {
                return Some(Found { y: Some(y as i32), m, d, len: 8 });
            }
        }
        let rest = &s[4..];
        for sep in ["年", "-", "/", ".", "_"] {
            if let Some(r) = rest.strip_prefix(sep) {
                let off = 4 + sep.len();
                let r = r.trim_start_matches(' ');
                let off = off + (s.len() - off - r.len());
                let (m, mn) = digits(b, off, 2);
                if mn == 0 {
                    continue;
                }
                let msep_at = off + mn;
                let msep = if sep == "年" { "月" } else { sep };
                let Some(after_m) = s.get(msep_at..).and_then(|x| x.strip_prefix(msep)) else { continue };
                let doff = s.len() - after_m.trim_start_matches(' ').len();
                let (d, dn) = digits(b, doff, 2);
                if dn == 0 {
                    continue;
                }
                let mut len = doff + dn;
                for suf in ["日", "号"] {
                    if s[len..].starts_with(suf) {
                        len += suf.len();
                    }
                }
                if b.get(len).is_some_and(|c| c.is_ascii_digit()) {
                    continue;
                }
                if valid_date(y as i32, m, d) {
                    return Some(Found { y: Some(y as i32), m, d, len });
                }
            }
        }
    }
    // 5月1日 (year unknown)
    let (m, mn) = digits(b, 0, 2);
    if mn > 0 {
        if let Some(r) = s[mn..].strip_prefix("月") {
            let doff = mn + "月".len();
            let (d, dn) = digits(b, doff, 2);
            if dn > 0 && (r[dn..].starts_with('日') || r[dn..].starts_with('号')) && valid_date(2000, m, d) {
                return Some(Found { y: None, m, d, len: doff + dn + 3 });
            }
        }
    }
    english(s)
}

fn month_word(s: &str) -> Option<(u32, usize)> {
    let n = s.bytes().take_while(|c| c.is_ascii_alphabetic()).count();
    let word = s[..n].to_ascii_lowercase();
    if n < 3 {
        return None;
    }
    MONTHS.iter().position(|m| m.starts_with(&word)).map(|i| (i as u32 + 1, n))
}

/// "May 1, 2023" / "Monday, May 1, 2023" / "1 May 2023"
fn english(s: &str) -> Option<Found> {
    let mut off = 0;
    // Optional weekday prefix.
    let lower = s.to_ascii_lowercase();
    for wd in ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"] {
        if lower.starts_with(wd) {
            off = wd.len();
            off += s[off..].len() - s[off..].trim_start_matches([',', ' ']).len();
            break;
        }
    }
    let b = s.as_bytes();
    let t = &s[off..];
    if let Some((m, mn)) = month_word(t) {
        let mut p = off + mn;
        p += s[p..].len() - s[p..].trim_start_matches(['.', ' ']).len();
        let (d, dn) = digits(b, p, 2);
        if dn == 0 {
            return None;
        }
        p += dn;
        for suf in ["st", "nd", "rd", "th"] {
            if s[p..].starts_with(suf) {
                p += 2;
            }
        }
        p += s[p..].len() - s[p..].trim_start_matches([',', ' ']).len();
        let (y, yn) = digits(b, p, 4);
        if yn == 4 && valid_date(y as i32, m, d) {
            return Some(Found { y: Some(y as i32), m, d, len: p + 4 });
        }
        return None;
    }
    let (d, dn) = digits(b, off, 2);
    if dn > 0 && b.get(off + dn) == Some(&b' ') {
        let p = off + dn + 1;
        let (m, mn) = month_word(&s[p..])?;
        let p = p + mn + (s[p + mn..].len() - s[p + mn..].trim_start_matches([',', ' ']).len());
        let (y, yn) = digits(b, p, 4);
        if yn == 4 && valid_date(y as i32, m, d) {
            return Some(Found { y: Some(y as i32), m, d, len: p + 4 });
        }
    }
    None
}

/// Finds a full date (with year) anywhere in a file name like "日记-2023-05-01.txt" or "20230501_周一".
pub fn date_in_name(name: &str) -> Option<(i32, u32, u32)> {
    let n = normalize(name);
    for (i, _) in n.char_indices() {
        if i > 0 && n.as_bytes()[i - 1].is_ascii_digit() {
            continue;
        }
        if let Some(f) = date_at_start(&n[i..]) {
            if let Some(y) = f.y {
                return Some((y, f.m, f.d));
            }
        }
    }
    None
}

const WEEKDAY_WORDS: [&str; 4] = ["星期", "礼拜", "周", "週"];
const WEATHER: [&str; 14] = ["晴", "阴", "雨", "雪", "多云", "小雨", "大雨", "中雨", "阵雨", "雷阵雨", "雾", "霾", "风", "暴雨"];

/// Text after a date heading, with weekday / weather noise removed.
pub fn clean_heading_rest(rest: &str) -> String {
    let mut t = rest.trim_matches(|c: char| c.is_whitespace() || ",，:：-—·|".contains(c)).to_string();
    loop {
        let before = t.clone();
        t = t.trim_start_matches(['(', '（', '[', '【']).to_string();
        for w in WEEKDAY_WORDS {
            if let Some(r) = t.strip_prefix(w) {
                let skip = r.chars().take_while(|c| "一二三四五六日天1234567）)]】 ".contains(*c)).map(|c| c.len_utf8()).sum::<usize>();
                if skip > 0 {
                    t = r[skip..].to_string();
                }
            }
        }
        for w in WEATHER {
            if let Some(r) = t.strip_prefix(w) {
                t = r.to_string();
            }
        }
        let lower = t.to_ascii_lowercase();
        for wd in ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday", "mon", "tue", "wed", "thu", "fri", "sat", "sun"] {
            if lower.starts_with(wd) && !lower[wd.len()..].starts_with(|c: char| c.is_ascii_alphabetic()) {
                t = t[wd.len()..].to_string();
                break;
            }
        }
        t = t.trim_matches(|c: char| c.is_whitespace() || ",，:：-—·|/、)）]】".contains(c)).to_string();
        if t == before {
            return t;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn at(s: &str) -> Option<(Option<i32>, u32, u32)> {
        date_at_start(&normalize(s)).map(|f| (f.y, f.m, f.d))
    }
    #[test]
    fn formats() {
        assert_eq!(at("2023-05-01 周一"), Some((Some(2023), 5, 1)));
        assert_eq!(at("2023/5/1"), Some((Some(2023), 5, 1)));
        assert_eq!(at("2023.12.31 晴"), Some((Some(2023), 12, 31)));
        assert_eq!(at("20230501"), Some((Some(2023), 5, 1)));
        assert_eq!(at("2023年5月1日 星期一"), Some((Some(2023), 5, 1)));
        assert_eq!(at("2023 年 5 月 1 日"), Some((Some(2023), 5, 1)));
        assert_eq!(at("Decent 5, 2023"), None);
        assert_eq!(at("Sept 5, 2023"), Some((Some(2023), 9, 5)));
        assert_eq!(at("Sep 5, 2023"), Some((Some(2023), 9, 5)));
        assert_eq!(at("二〇二三年五月十二日"), Some((Some(2023), 5, 12)));
        assert_eq!(at("５月３１日"), Some((None, 5, 31)));
        assert_eq!(at("May 1, 2023"), Some((Some(2023), 5, 1)));
        assert_eq!(at("Monday, May 1st, 2023"), Some((Some(2023), 5, 1)));
        assert_eq!(at("1 May 2023"), Some((Some(2023), 5, 1)));
        assert_eq!(at("2023-13-01"), None);
        assert_eq!(at("20230231"), None);
        assert_eq!(at("123456789"), None);
        assert_eq!(at("今天是2023年"), None);
        assert_eq!(normalize("一个人"), "一个人");
    }
    #[test]
    fn names_and_rest() {
        assert_eq!(date_in_name("日记-2023-05-01.txt"), Some((2023, 5, 1)));
        assert_eq!(date_in_name("IMG_20230501_1200.jpg"), Some((2023, 5, 1)));
        assert_eq!(date_in_name("notes.txt"), None);
        assert_eq!(clean_heading_rest(" 星期一 晴 去公园"), "去公园");
        assert_eq!(clean_heading_rest("（周三）多云"), "");
        assert_eq!(clean_heading_rest(", Monday"), "");
    }
}
