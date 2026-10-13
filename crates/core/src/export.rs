//! Open-format export: a zip of Markdown files (front matter + body) and an assets folder.
//! Users must always be able to leave with their data.

use anyhow::Result;
use loro::{Container, LoroDoc, LoroMap, LoroValue, TextDelta, ValueOrContainer};
use std::io::Write;
use zip::write::SimpleFileOptions;

use crate::{Core, Inner};

fn ext_for(mime: &str) -> &'static str {
    match mime {
        "image/jpeg" => "jpg",
        "image/png" => "png",
        "image/webp" => "webp",
        "image/gif" => "gif",
        "image/heic" => "heic",
        "image/avif" => "avif",
        _ => "bin",
    }
}

fn attr_str(attrs: &Option<LoroValue>, key: &str) -> Option<String> {
    match attrs {
        Some(LoroValue::Map(m)) => match m.get(key) {
            Some(LoroValue::String(s)) => Some(s.to_string()),
            Some(LoroValue::Double(d)) => Some((*d as i64).to_string()),
            Some(LoroValue::I64(i)) => Some(i.to_string()),
            Some(LoroValue::Bool(b)) => Some(b.to_string()),
            _ => None,
        },
        _ => None,
    }
}

struct Md<'a> {
    out: String,
    assets: &'a mut Vec<String>,
}

fn inline(children: &[ValueOrContainer]) -> String {
    let mut s = String::new();
    for c in children {
        match c {
            ValueOrContainer::Container(Container::Text(t)) => {
                for d in t.to_delta() {
                    if let TextDelta::Insert { insert, attributes } = d {
                        let a = attributes.unwrap_or_default();
                        let mut t = insert.replace('*', "\\*");
                        if a.contains_key("code") {
                            t = format!("`{t}`");
                        }
                        if a.contains_key("bold") {
                            t = format!("**{t}**");
                        }
                        if a.contains_key("italic") {
                            t = format!("*{t}*");
                        }
                        if a.contains_key("strike") {
                            t = format!("~~{t}~~");
                        }
                        if a.contains_key("underline") {
                            t = format!("<u>{t}</u>");
                        }
                        if a.contains_key("highlight") {
                            t = format!("=={t}==");
                        }
                        if let Some(LoroValue::Map(l)) = a.get("link") {
                            if let Some(LoroValue::String(h)) = l.get("href") {
                                t = format!("[{t}]({})", h.to_string());
                            }
                        }
                        s.push_str(&t);
                    }
                }
            }
            ValueOrContainer::Container(Container::Map(m)) if node_name(m) == "hardBreak" => s.push_str("  \n"),
            _ => {}
        }
    }
    s
}

fn node_name(m: &LoroMap) -> String {
    match m.get("nodeName") {
        Some(ValueOrContainer::Value(LoroValue::String(s))) => s.to_string(),
        _ => String::new(),
    }
}

fn kids(m: &LoroMap) -> Vec<ValueOrContainer> {
    match m.get("children") {
        Some(ValueOrContainer::Container(Container::List(l))) => (0..l.len()).filter_map(|i| l.get(i)).collect(),
        _ => vec![],
    }
}

fn attrs(m: &LoroMap) -> Option<LoroValue> {
    match m.get("attributes") {
        Some(ValueOrContainer::Container(Container::Map(a))) => Some(a.get_value()),
        _ => None,
    }
}

impl Md<'_> {
    fn block(&mut self, m: &LoroMap, prefix: &str) {
        let name = node_name(m);
        let a = attrs(m);
        let ch = kids(m);
        let maps = || ch.iter().filter_map(|c| if let ValueOrContainer::Container(Container::Map(m)) = c { Some(m.clone()) } else { None }).collect::<Vec<_>>();
        match name.as_str() {
            "paragraph" => {
                let t = inline(&ch);
                self.out.push_str(&format!("{prefix}{}\n{prefix}\n", t.replace('\n', &format!("\n{prefix}"))));
            }
            "heading" => {
                let lvl = attr_str(&a, "level").and_then(|l| l.parse::<usize>().ok()).unwrap_or(2).clamp(1, 6);
                self.out.push_str(&format!("{prefix}{} {}\n{prefix}\n", "#".repeat(lvl), inline(&ch)));
            }
            "blockquote" => {
                for c in maps() {
                    self.block(&c, &format!("{prefix}> "));
                }
            }
            "bulletList" | "orderedList" | "taskList" => {
                for (i, item) in maps().iter().enumerate() {
                    let marker = match name.as_str() {
                        "orderedList" => format!("{}. ", i + 1),
                        "taskList" => format!("- [{}] ", if attr_str(&attrs(item), "checked").as_deref() == Some("true") { "x" } else { " " }),
                        _ => "- ".into(),
                    };
                    let mut sub = Md { out: String::new(), assets: self.assets };
                    for c in kids(item).iter().filter_map(|c| if let ValueOrContainer::Container(Container::Map(m)) = c { Some(m.clone()) } else { None }) {
                        sub.block(&c, "");
                    }
                    let body = sub.out.trim_end().to_string();
                    let indent = " ".repeat(marker.len());
                    let mut lines = body.lines().filter(|l| !l.trim().is_empty());
                    if let Some(first) = lines.next() {
                        self.out.push_str(&format!("{prefix}{marker}{first}\n"));
                    }
                    for l in lines {
                        self.out.push_str(&format!("{prefix}{indent}{l}\n"));
                    }
                }
                self.out.push_str(&format!("{prefix}\n"));
            }
            "codeBlock" => self.out.push_str(&format!("{prefix}```\n{}\n{prefix}```\n\n", inline(&ch))),
            "horizontalRule" => self.out.push_str(&format!("{prefix}---\n\n")),
            "image" => {
                if let Some(h) = attr_str(&a, "hash") {
                    self.out.push_str(&format!("{prefix}![](../assets/{h})\n{prefix}\n"));
                    self.assets.push(h);
                }
            }
            _ => {
                for c in maps() {
                    self.block(&c, prefix);
                }
            }
        }
    }
}

pub fn entry_markdown(doc: &LoroDoc, assets: &mut Vec<String>) -> String {
    let ix = crate::doc::extract(doc);
    let mut fm = format!("---\ndate: {}\n", ix.date);
    if !ix.title.is_empty() {
        fm.push_str(&format!("title: \"{}\"\n", ix.title.replace('"', "\\\"")));
    }
    if let Some(m) = &ix.mood {
        fm.push_str(&format!("mood: {m}\n"));
    }
    fm.push_str("---\n\n");
    if !ix.title.is_empty() {
        fm.push_str(&format!("# {}\n\n", ix.title));
    }
    let mut md = Md { out: String::new(), assets };
    let root = doc.get_map(crate::doc::ROOT);
    for c in kids(&root) {
        if let ValueOrContainer::Container(Container::Map(m)) = c {
            md.block(&m, "");
        }
    }
    let mut body = md.out;
    while body.ends_with("\n\n") {
        body.pop();
    }
    fm + &body
}

pub fn markdown_zip(core: &Core, st: &Inner) -> Result<Vec<u8>> {
    let mut zw = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let stored = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let mut all_assets: Vec<String> = Vec::new();
    let mut used_names = std::collections::HashSet::new();
    for e in st.store.list(false)? {
        let Some(doc) = core.doc_ro(st, &e.id)? else { continue };
        let mut assets = Vec::new();
        let mut md = entry_markdown(&doc, &mut assets);
        for h in &assets {
            let ext = st.store.blob_meta(h)?.map(|m| ext_for(&m.mime)).unwrap_or("bin");
            md = md.replace(&format!("../assets/{h})"), &format!("../assets/{h}.{ext})"));
        }
        all_assets.extend(assets);
        let safe: String = e.title.chars().filter(|c| !"/\\:*?\"<>|".contains(*c)).take(40).collect();
        let base = if safe.trim().is_empty() { e.date.clone() } else { format!("{} {}", e.date, safe.trim()) };
        let mut name = format!("{}/{base}.md", &e.date[..4.min(e.date.len())]);
        let mut n = 2;
        while !used_names.insert(name.clone()) {
            name = format!("{}/{base} ({n}).md", &e.date[..4.min(e.date.len())]);
            n += 1;
        }
        zw.start_file(name, opts)?;
        zw.write_all(md.as_bytes())?;
    }
    all_assets.sort();
    all_assets.dedup();
    for h in all_assets {
        if let Some((bytes, mime)) = st.store.read_blob(&h)? {
            zw.start_file(format!("assets/{h}.{}", ext_for(&mime)), stored)?;
            zw.write_all(&bytes)?;
        }
    }
    Ok(zw.finish()?.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::{new_entry_doc, Block};
    #[test]
    fn renders_markdown() {
        let d = new_entry_doc(
            "2024-01-02",
            "标题",
            &[Block::Heading(2, "小节".into()), Block::Para("正文".into()), Block::Bullets(vec!["a".into(), "b".into()]), Block::Quote("q".into()), Block::Image { hash: "ff".into(), w: 1, h: 1 }],
            0,
        )
        .unwrap();
        let mut assets = vec![];
        let md = entry_markdown(&d, &mut assets);
        assert!(md.starts_with("---\ndate: 2024-01-02\ntitle: \"标题\"\n---\n\n# 标题\n\n## 小节\n\n正文\n\n- a\n- b\n\n> q\n> \n![](../assets/ff)"), "{md}");
        assert_eq!(assets, vec!["ff"]);
    }
}
