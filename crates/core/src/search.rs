//! CJK-friendly full-text search on top of FTS5's unicode61 tokenizer.
//!
//! unicode61 treats a run of Han characters as one token, so "今天天气" would only
//! match the whole run. We rewrite CJK runs into overlapping bigrams before
//! indexing ("今天 天天 天气") and do the same to queries. No dictionary needed.

use crate::doc::is_cjk;

pub fn index_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    let mut run: Vec<char> = Vec::new();
    let flush = |run: &mut Vec<char>, out: &mut String| {
        match run.len() {
            0 => {}
            1 => {
                out.push(' ');
                out.push(run[0]);
                out.push(' ');
            }
            _ => {
                for w in run.windows(2) {
                    out.push(' ');
                    out.push(w[0]);
                    out.push(w[1]);
                }
                out.push(' ');
            }
        }
        run.clear();
    };
    for c in s.chars() {
        if is_cjk(c) {
            run.push(c);
        } else {
            flush(&mut run, &mut out);
            out.push(c);
        }
    }
    flush(&mut run, &mut out);
    out
}

/// Builds an FTS5 MATCH expression. Returns None when the query needs a LIKE
/// fallback (a lone CJK character cannot match bigrams).
pub fn match_expr(q: &str) -> Option<String> {
    let mut terms = Vec::new();
    for part in q.split_whitespace() {
        let chars: Vec<char> = part.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            if is_cjk(chars[i]) {
                let start = i;
                while i < chars.len() && is_cjk(chars[i]) {
                    i += 1;
                }
                let run = &chars[start..i];
                if run.len() == 1 {
                    return None;
                }
                for w in run.windows(2) {
                    terms.push(format!("\"{}{}\"", w[0], w[1]));
                }
            } else {
                let start = i;
                while i < chars.len() && !is_cjk(chars[i]) {
                    i += 1;
                }
                let word: String = chars[start..i].iter().filter(|c| c.is_alphanumeric()).collect();
                if !word.is_empty() {
                    terms.push(format!("\"{}\"*", word.to_lowercase()));
                }
            }
        }
    }
    if terms.is_empty() {
        None
    } else {
        Some(terms.join(" AND "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bigrams() {
        assert_eq!(index_text("今天天气"), " 今天 天天 天气 ");
        assert_eq!(index_text("a好b"), "a 好 b");
        assert_eq!(match_expr("天气 sun").unwrap(), "\"天气\" AND \"sun\"*");
        assert_eq!(match_expr("好"), None);
    }
}
