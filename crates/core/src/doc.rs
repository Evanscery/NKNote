//! Entry document schema (one LoroDoc per diary entry).
//!
//! Layout — must stay byte-compatible with `loro-prosemirror` on the UI side:
//!   map  "doc"   : { nodeName, attributes: Map, children: List<Map | Text> }   (ProseMirror tree)
//!   map  "meta"  : { date: "YYYY-MM-DD", created: ms, mood?: str, deleted?: bool }
//!   text "title"
//! Text runs live in LoroText children; marks are LoroText styles keyed by mark name.

use anyhow::{anyhow, Result};
use loro::{Container, ContainerTrait, LoroDoc, LoroList, LoroMap, LoroText, LoroValue, ValueOrContainer};
use serde::Serialize;

pub const ROOT: &str = "doc";

#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    Para(String),
    Heading(u8, String),
    Quote(String),
    Bullets(Vec<String>),
    Image { hash: String, w: u32, h: u32 },
}

pub fn new_entry_doc(date: &str, title: &str, blocks: &[Block], created: i64) -> Result<LoroDoc> {
    let doc = LoroDoc::new();
    let meta = doc.get_map("meta");
    meta.insert("date", date)?;
    meta.insert("created", created)?;
    if !title.is_empty() {
        doc.get_text("title").insert(0, title)?;
    }
    let root = doc.get_map(ROOT);
    root.insert("nodeName", "doc")?;
    root.insert_container("attributes", LoroMap::new())?;
    let children = root.insert_container("children", LoroList::new())?;
    if blocks.is_empty() {
        push_block(&children, &Block::Para(String::new()))?;
    }
    for b in blocks {
        push_block(&children, b)?;
    }
    doc.commit_with(loro::CommitOptions::new().origin("sys:init"));
    Ok(doc)
}

fn node(list: &LoroList, name: &str) -> Result<(LoroMap, LoroMap, LoroList)> {
    let m = list.push_container(LoroMap::new())?;
    m.insert("nodeName", name)?;
    let attrs = m.insert_container("attributes", LoroMap::new())?;
    let kids = m.insert_container("children", LoroList::new())?;
    Ok((m, attrs, kids))
}

fn text_into(kids: &LoroList, s: &str) -> Result<()> {
    if !s.is_empty() {
        kids.push_container(LoroText::new())?.insert(0, s)?;
    }
    Ok(())
}

/// Appends one block; returns the container id of the created top-level node.
pub fn push_block(list: &LoroList, b: &Block) -> Result<String> {
    let (m, attrs, kids) = match b {
        Block::Para(s) => {
            let n = node(list, "paragraph")?;
            text_into(&n.2, s)?;
            n
        }
        Block::Heading(level, s) => {
            let n = node(list, "heading")?;
            n.1.insert("level", (*level).clamp(1, 3) as f64)?;
            text_into(&n.2, s)?;
            n
        }
        Block::Quote(s) => {
            let n = node(list, "blockquote")?;
            let (_, _, pk) = node(&n.2, "paragraph")?;
            text_into(&pk, s)?;
            n
        }
        Block::Bullets(items) => {
            let n = node(list, "bulletList")?;
            for it in items {
                let (_, _, lk) = node(&n.2, "listItem")?;
                let (_, _, pk) = node(&lk, "paragraph")?;
                text_into(&pk, it)?;
            }
            n
        }
        Block::Image { hash, w, h } => {
            let n = node(list, "image")?;
            n.1.insert("hash", hash.as_str())?;
            n.1.insert("w", *w as f64)?;
            n.1.insert("h", *h as f64)?;
            n
        }
    };
    let _ = (attrs, kids);
    Ok(m.id().to_string())
}

pub fn root_children(doc: &LoroDoc) -> Result<LoroList> {
    match doc.get_map(ROOT).get("children") {
        Some(ValueOrContainer::Container(Container::List(l))) => Ok(l),
        _ => Err(anyhow!("entry document has no body")),
    }
}

/// Appends blocks to an existing entry. Returns created node container ids (for undo).
pub fn append_blocks(doc: &LoroDoc, blocks: &[Block], origin: &str) -> Result<Vec<String>> {
    let list = root_children(doc)?;
    let ids = blocks.iter().map(|b| push_block(&list, b)).collect::<Result<Vec<_>>>()?;
    doc.commit_with(loro::CommitOptions::new().origin(origin));
    Ok(ids)
}

/// Removes top-level nodes by container id (undo of an import append).
pub fn remove_blocks(doc: &LoroDoc, ids: &[String]) -> Result<usize> {
    let list = root_children(doc)?;
    let mut removed = 0;
    for i in (0..list.len()).rev() {
        if let Some(ValueOrContainer::Container(c)) = list.get(i) {
            if ids.contains(&c.id().to_string()) {
                list.delete(i, 1)?;
                removed += 1;
            }
        }
    }
    doc.commit();
    Ok(removed)
}

pub fn set_deleted(doc: &LoroDoc, deleted: bool) -> Result<()> {
    doc.get_map("meta").insert("deleted", deleted)?;
    doc.commit();
    Ok(())
}

// ---------- index extraction ----------

#[derive(Debug, Clone, Serialize, Default)]
pub struct EntryIndex {
    pub date: String,
    pub title: String,
    pub text: String,
    pub preview: String,
    pub cover: Option<String>,
    pub images: Vec<String>,
    pub words: i64,
    pub mood: Option<String>,
    pub deleted: bool,
    pub created: i64,
}

pub fn extract(doc: &LoroDoc) -> EntryIndex {
    let mut ix = EntryIndex::default();
    if let LoroValue::Map(meta) = doc.get_map("meta").get_value() {
        if let Some(LoroValue::String(s)) = meta.get("date") {
            ix.date = s.to_string();
        }
        if let Some(LoroValue::String(s)) = meta.get("mood") {
            ix.mood = Some(s.to_string()).filter(|s| !s.is_empty());
        }
        ix.deleted = matches!(meta.get("deleted"), Some(LoroValue::Bool(true)));
        ix.created = match meta.get("created") {
            Some(LoroValue::I64(v)) => *v,
            Some(LoroValue::Double(v)) => *v as i64,
            _ => 0,
        };
    }
    ix.title = doc.get_text("title").to_string().trim().to_string();
    let mut blocks = Vec::new();
    walk(&doc.get_map(ROOT).get_deep_value(), &mut blocks, &mut ix.images);
    ix.text = blocks.iter().filter(|s| !s.trim().is_empty()).cloned().collect::<Vec<_>>().join("\n");
    // Keep paragraph breaks so untitled cards can use the first paragraph as their heading.
    ix.preview = ix.text.lines().map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join("\n").chars().take(140).collect();
    ix.cover = ix.images.first().cloned();
    ix.words = count_words(&ix.title) + count_words(&ix.text);
    ix
}

/// Collects one string per textblock, depth-first.
fn walk(v: &LoroValue, blocks: &mut Vec<String>, images: &mut Vec<String>) {
    let LoroValue::Map(m) = v else { return };
    let name = match m.get("nodeName") {
        Some(LoroValue::String(s)) => s.to_string(),
        _ => String::new(),
    };
    if name == "image" {
        if let Some(LoroValue::Map(a)) = m.get("attributes") {
            if let Some(LoroValue::String(h)) = a.get("hash") {
                images.push(h.to_string());
            }
        }
        return;
    }
    let Some(LoroValue::List(kids)) = m.get("children") else { return };
    let mut line = String::new();
    let mut has_text = false;
    for k in kids.iter() {
        match k {
            LoroValue::String(s) => {
                line.push_str(s);
                has_text = true;
            }
            LoroValue::Map(_) => {
                if has_text {
                    blocks.push(std::mem::take(&mut line));
                    has_text = false;
                }
                let is_inline_break = matches!(&k, LoroValue::Map(c) if matches!(c.get("nodeName"), Some(LoroValue::String(n)) if n.as_str() == "hardBreak"));
                if is_inline_break {
                    line.push(' ');
                    has_text = true;
                } else {
                    walk(k, blocks, images);
                }
            }
            _ => {}
        }
    }
    if has_text || (name == "paragraph" && blocks.last().map(|l| !l.is_empty()).unwrap_or(true)) {
        blocks.push(line);
    }
}

pub fn is_cjk(c: char) -> bool {
    matches!(c as u32, 0x3040..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0xAC00..=0xD7AF | 0x20000..=0x2FA1F)
}

/// CJK characters count individually; other scripts count whitespace-separated words.
pub fn count_words(s: &str) -> i64 {
    let mut n = 0;
    let mut in_word = false;
    for c in s.chars() {
        if is_cjk(c) {
            n += 1;
            in_word = false;
        } else if c.is_alphanumeric() {
            if !in_word {
                n += 1;
            }
            in_word = true;
        } else {
            in_word = false;
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn build_and_extract() {
        let blocks = vec![
            Block::Heading(2, "早晨".into()),
            Block::Para("今天天气很好 sunny day".into()),
            Block::Image { hash: "abc".into(), w: 10, h: 20 },
            Block::Bullets(vec!["一".into(), "二".into()]),
            Block::Quote("引用".into()),
        ];
        let doc = new_entry_doc("2024-05-01", "标题", &blocks, 1).unwrap();
        let ix = extract(&doc);
        assert_eq!(ix.date, "2024-05-01");
        assert_eq!(ix.title, "标题");
        assert_eq!(ix.text, "早晨\n今天天气很好 sunny day\n一\n二\n引用");
        assert_eq!(ix.cover.as_deref(), Some("abc"));
        assert_eq!(ix.words, 2 + 2 + 6 + 2 + 1 + 1 + 2);

        let ids = append_blocks(&doc, &[Block::Para("追加".into())], "import:x").unwrap();
        assert!(extract(&doc).text.ends_with("追加"));
        assert_eq!(remove_blocks(&doc, &ids).unwrap(), 1);
        assert!(!extract(&doc).text.contains("追加"));
    }

    #[test]
    fn concurrent_edits_converge() {
        let a = new_entry_doc("2024-05-01", "", &[Block::Para("hello".into())], 1).unwrap();
        let b = LoroDoc::from_snapshot(&a.export(loro::ExportMode::Snapshot).unwrap()).unwrap();
        append_blocks(&a, &[Block::Para("from A".into())], "t").unwrap();
        append_blocks(&b, &[Block::Para("from B".into())], "t").unwrap();
        a.import(&b.export(loro::ExportMode::all_updates()).unwrap()).unwrap();
        b.import(&a.export(loro::ExportMode::all_updates()).unwrap()).unwrap();
        assert_eq!(extract(&a).text, extract(&b).text);
        assert!(extract(&a).text.contains("from A") && extract(&a).text.contains("from B"));
    }
}
