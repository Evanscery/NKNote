//! Smart import: txt (single / many), Markdown, Day One JSON, zip archives and photos.
//!
//! detect → decode → split into dated entries → normalize to blocks → match against
//! existing entries (dedupe) → user reviews the plan → atomic commit (undoable per batch).

pub mod dates;

use anyhow::{anyhow, bail, Result};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::io::{Cursor, Read};

use crate::doc::{self, Block};
use crate::util::{self, fmt_date, now_ms, today};
use crate::Core;
use dates::{clean_heading_rest, date_at_start, date_in_name, normalize};

#[derive(Default)]
pub struct Staging {
    files: Vec<Staged>,
    plans: HashMap<String, Plan>,
}

struct Staged {
    name: String,
    bytes: Vec<u8>,
    modified: Option<i64>,
}

impl Staging {
    pub fn add(&mut self, name: String, bytes: Vec<u8>, modified: Option<i64>) {
        self.files.push(Staged { name, bytes, modified });
    }
}

struct Img {
    bytes: Vec<u8>,
    mime: String,
}

struct Plan {
    items: Vec<Item>,
    images: HashMap<String, Img>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub key: String,
    pub date: String,
    pub date_source: &'static str,
    pub title: String,
    pub preview: String,
    #[serde(skip)]
    pub blocks: Vec<Block>,
    pub words: i64,
    pub images: usize,
    pub source: String,
    /// new | duplicate | similar | sameDay
    pub status: &'static str,
    pub match_id: Option<String>,
    pub match_title: Option<String>,
    pub score: f32,
    /// new | skip | append
    pub decision: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Analysis {
    pub plan_id: String,
    pub items: Vec<Item>,
    pub files: usize,
    pub skipped: Vec<String>,
}

// ---------- sources ----------

struct Src {
    path: String,
    bytes: Vec<u8>,
    /// Best-known file date (zip entry time / file mtime), local calendar date.
    mdate: Option<String>,
}

#[derive(PartialEq, Clone, Copy)]
enum Kind {
    Text,
    Markdown,
    Json,
    Image,
    Other,
}

fn kind_of(path: &str) -> Kind {
    let ext = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "txt" | "text" | "log" => Kind::Text,
        "md" | "markdown" => Kind::Markdown,
        "json" => Kind::Json,
        "jpg" | "jpeg" | "png" | "webp" | "gif" | "heic" | "heif" | "avif" | "bmp" => Kind::Image,
        _ => Kind::Other,
    }
}

fn mime_of(path: &str) -> String {
    let ext = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "heic" | "heif" => "image/heic",
        "avif" => "image/avif",
        "bmp" => "image/bmp",
        _ => "application/octet-stream",
    }
    .into()
}

fn decode_zip_name(raw: &[u8]) -> String {
    match std::str::from_utf8(raw) {
        Ok(s) => s.to_string(),
        // Zips made on Chinese Windows store names in GBK without the UTF-8 flag.
        Err(_) => encoding_rs::GB18030.decode(raw).0.into_owned(),
    }
}

fn expand(files: &[Staged], tz_min: i64, skipped: &mut Vec<String>) -> Vec<Src> {
    let mut out = Vec::new();
    for f in files {
        let mdate = f.modified.map(|ms| util::date_from_ms(ms + tz_min * 60_000));
        if f.name.to_ascii_lowercase().ends_with(".zip") {
            match zip::ZipArchive::new(Cursor::new(&f.bytes)) {
                Ok(mut za) => {
                    for i in 0..za.len() {
                        let Ok(mut zf) = za.by_index(i) else { continue };
                        if zf.is_dir() {
                            continue;
                        }
                        let name = decode_zip_name(zf.name_raw());
                        let base = name.rsplit('/').next().unwrap_or("");
                        if name.starts_with("__MACOSX/") || base.starts_with('.') {
                            continue;
                        }
                        if kind_of(&name) == Kind::Other {
                            skipped.push(format!("{name}（不支持的格式）"));
                            continue;
                        }
                        let zdate = zf.last_modified().filter(|d| d.year() > 1980).map(|d| fmt_date(d.year() as i32, d.month() as u32, d.day() as u32));
                        let mut bytes = Vec::with_capacity(zf.size() as usize);
                        if zf.read_to_end(&mut bytes).is_ok() {
                            out.push(Src { path: name, bytes, mdate: zdate.or_else(|| mdate.clone()) });
                        }
                    }
                }
                Err(e) => skipped.push(format!("{}（无法解压: {e}）", f.name)),
            }
        } else if kind_of(&f.name) == Kind::Other {
            skipped.push(format!("{}（不支持的格式）", f.name));
        } else {
            out.push(Src { path: f.name.clone(), bytes: f.bytes.clone(), mdate });
        }
    }
    out
}

pub fn decode_text(b: &[u8]) -> String {
    if let Some(r) = b.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(r).into_owned();
    }
    if b.starts_with(&[0xFF, 0xFE]) {
        return encoding_rs::UTF_16LE.decode(b).0.into_owned();
    }
    if b.starts_with(&[0xFE, 0xFF]) {
        return encoding_rs::UTF_16BE.decode(b).0.into_owned();
    }
    if let Ok(s) = std::str::from_utf8(b) {
        return s.to_string();
    }
    let mut det = chardetng::EncodingDetector::new();
    det.feed(b, true);
    det.guess(Some(b"cn"), true).decode(b).0.into_owned()
}

// ---------- splitting text into dated entries ----------

struct Raw {
    date: String,
    date_source: &'static str,
    title: String,
    lines: Vec<String>,
}

struct Ctx<'a> {
    fallback: (String, &'static str),
    name_year: Option<i32>,
    file_title: String,
    markdown: bool,
    dir: &'a str,
}

fn heading_like(rest: &str) -> bool {
    let Some(first) = rest.chars().next() else { return true };
    if first.is_whitespace() || ",，:：-—·|(（[【/、".contains(first) {
        return true;
    }
    ["星期", "礼拜", "周", "週", "晴", "阴", "雨", "雪", "多云"].iter().any(|w| rest.starts_with(w))
}

fn split_entries(text: &str, ctx: &Ctx) -> Vec<Raw> {
    let mut out: Vec<Raw> = Vec::new();
    let mut preamble: Vec<String> = Vec::new();
    let mut last_year = ctx.name_year;
    let mut last_md: Option<(u32, u32)> = None;
    for line in text.lines() {
        let t = line.trim().trim_start_matches('\u{3000}');
        let detect = if ctx.markdown { t.trim_start_matches('#').trim_start() } else { t };
        let norm = normalize(detect);
        if let Some(f) = date_at_start(&norm) {
            let rest = &norm[f.len..];
            if heading_like(rest) && norm.chars().count() <= 80 {
                let year = match f.y {
                    Some(y) => y,
                    None => {
                        let mut y = last_year.unwrap_or_else(|| today()[..4].parse().unwrap_or(2024));
                        if let Some((lm, _)) = last_md {
                            if f.m + 6 < lm {
                                y += 1;
                            }
                        }
                        y
                    }
                };
                if util::valid_date(year, f.m, f.d) {
                    last_year = Some(year);
                    last_md = Some((f.m, f.d));
                    let cleaned = clean_heading_rest(rest);
                    let (title, first) = if cleaned.chars().count() <= 24 { (cleaned, None) } else { (String::new(), Some(cleaned)) };
                    out.push(Raw { date: fmt_date(year, f.m, f.d), date_source: "heading", title, lines: first.into_iter().collect() });
                    continue;
                }
            }
        }
        match out.last_mut() {
            Some(r) => r.lines.push(line.to_string()),
            None => preamble.push(line.to_string()),
        }
    }
    let pre_has_text = preamble.iter().any(|l| !l.trim().is_empty());
    if out.is_empty() {
        let mut lines = preamble;
        let mut title = ctx.file_title.clone();
        // Markdown "# Title" on the first line becomes the entry title.
        if ctx.markdown {
            if let Some(i) = lines.iter().position(|l| !l.trim().is_empty()) {
                if let Some(h) = lines[i].trim().strip_prefix("# ") {
                    title = h.trim().to_string();
                    lines.remove(i);
                }
            }
        }
        return vec![Raw { date: ctx.fallback.0.clone(), date_source: ctx.fallback.1, title, lines }];
    }
    if pre_has_text {
        let mut first = preamble;
        first.extend(std::mem::take(&mut out[0].lines));
        out[0].lines = first;
    }
    out
}

fn strip_inline_md(s: &str) -> String {
    let mut t = s.replace("**", "").replace("__", "").replace('`', "");
    // [text](url) → text
    while let (Some(a), Some(b)) = (t.find("]("), t.find(')')) {
        let Some(open) = t[..a].rfind('[') else { break };
        if b < a {
            break;
        }
        let label = t[open + 1..a].to_string();
        t.replace_range(open..=b, &label);
    }
    t
}

/// Splits a markdown line into text and image references: ![alt](path).
fn md_images(line: &str) -> (String, Vec<String>) {
    let mut text = String::new();
    let mut imgs = Vec::new();
    let mut rest = line;
    while let Some(i) = rest.find("![") {
        text.push_str(&rest[..i]);
        let after = &rest[i..];
        match (after.find("]("), after.find(')')) {
            (Some(a), Some(b)) if a < b => {
                let target = after[a + 2..b].split_whitespace().next().unwrap_or("").trim_matches(['<', '>']).to_string();
                imgs.push(target);
                rest = &after[b + 1..];
            }
            _ => {
                text.push_str("![");
                rest = &after[2..];
            }
        }
    }
    text.push_str(rest);
    (text, imgs)
}

fn join_path(dir: &str, rel: &str) -> String {
    let rel = rel.split(['?', '#']).next().unwrap_or(rel);
    let rel = url::form_urlencoded::parse(format!("x={}", rel.replace('+', "%2B")).as_bytes()).next().map(|(_, v)| v.into_owned()).unwrap_or_else(|| rel.to_string());
    let mut parts: Vec<&str> = if dir.is_empty() { vec![] } else { dir.split('/').collect() };
    for seg in rel.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    parts.join("/")
}

fn to_blocks(lines: &[String], ctx: &Ctx, resolve: &mut dyn FnMut(&str) -> Option<Block>) -> Vec<Block> {
    let mut out = Vec::new();
    let mut bullets: Vec<String> = Vec::new();
    let flush = |bullets: &mut Vec<String>, out: &mut Vec<Block>| {
        if !bullets.is_empty() {
            out.push(Block::Bullets(std::mem::take(bullets)));
        }
    };
    for raw in lines {
        let t = raw.trim().trim_start_matches('\u{3000}').trim();
        if t.is_empty() {
            flush(&mut bullets, &mut out);
            continue;
        }
        if !ctx.markdown {
            out.push(Block::Para(t.to_string()));
            continue;
        }
        let (text, imgs) = md_images(t);
        let text = text.trim();
        if let Some(item) = text.strip_prefix("- ").or_else(|| text.strip_prefix("* ")).or_else(|| text.strip_prefix("+ ")) {
            bullets.push(strip_inline_md(item.trim_start_matches("[ ] ").trim_start_matches("[x] ")));
        } else {
            flush(&mut bullets, &mut out);
            if text.starts_with('#') {
                let level = text.chars().take_while(|c| *c == '#').count();
                let h = text[level..].trim();
                if !h.is_empty() {
                    out.push(Block::Heading((level as u8).clamp(1, 3), strip_inline_md(h)));
                }
            } else if let Some(q) = text.strip_prefix('>') {
                out.push(Block::Quote(strip_inline_md(q.trim())));
            } else if text.chars().all(|c| c == '-' || c == '*' || c == '_') && text.len() >= 3 {
                // horizontal rule — dropped
            } else if !text.is_empty() {
                out.push(Block::Para(strip_inline_md(text)));
            }
        }
        for target in imgs {
            if let Some(b) = resolve(&target) {
                flush(&mut bullets, &mut out);
                out.push(b);
            }
        }
    }
    flush(&mut bullets, &mut out);
    out
}

fn blocks_text(blocks: &[Block]) -> String {
    let mut s = String::new();
    for b in blocks {
        match b {
            Block::Para(t) | Block::Heading(_, t) | Block::Quote(t) => {
                s.push_str(t);
                s.push('\n');
            }
            Block::Bullets(items) => {
                for i in items {
                    s.push_str(i);
                    s.push('\n');
                }
            }
            Block::Image { .. } => {}
        }
    }
    s
}

fn exif_date(bytes: &[u8]) -> Option<String> {
    let ex = exif::Reader::new().read_from_container(&mut Cursor::new(bytes)).ok()?;
    for tag in [exif::Tag::DateTimeOriginal, exif::Tag::DateTimeDigitized, exif::Tag::DateTime] {
        if let Some(f) = ex.get_field(tag, exif::In::PRIMARY) {
            if let exif::Value::Ascii(v) = &f.value {
                let s = String::from_utf8_lossy(v.first()?);
                let y = s.get(0..4)?.parse().ok()?;
                let m = s.get(5..7)?.parse().ok()?;
                let d = s.get(8..10)?.parse().ok()?;
                if util::valid_date(y, m, d) {
                    return Some(fmt_date(y, m, d));
                }
            }
        }
    }
    None
}

// ---------- matching ----------

fn norm_text(s: &str) -> Vec<char> {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect()
}

fn shingles(c: &[char]) -> HashSet<u64> {
    use std::hash::{Hash, Hasher};
    let k = 3.min(c.len().max(1));
    c.windows(k)
        .map(|w| {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            w.hash(&mut h);
            h.finish()
        })
        .collect()
}

/// (jaccard, containment of `a` in `b`)
fn similarity(a: &[char], b: &[char]) -> (f32, f32) {
    if a.is_empty() || b.is_empty() {
        return (0.0, 0.0);
    }
    let (sa, sb) = (shingles(a), shingles(b));
    let inter = sa.intersection(&sb).count() as f32;
    let union = (sa.len() + sb.len()) as f32 - inter;
    (inter / union.max(1.0), inter / sa.len() as f32)
}

impl Core {
    pub fn import_analyze(&self, p: &Value) -> Result<Analysis> {
        let tz_min = p.get("tzOffsetMin").and_then(|v| v.as_i64()).unwrap_or(0);
        let files = std::mem::take(&mut self.imports.lock().unwrap().files);
        if files.is_empty() {
            bail!("没有可导入的文件");
        }
        let nfiles = files.len();
        let mut skipped = Vec::new();
        let srcs = expand(&files, tz_min, &mut skipped);
        drop(files);

        let mut images: HashMap<String, Img> = HashMap::new();
        let by_path: HashMap<String, usize> = srcs.iter().enumerate().map(|(i, s)| (s.path.clone(), i)).collect();
        let mut used_images: HashSet<usize> = HashSet::new();
        let mut raws: Vec<(Raw, Vec<Block>, String)> = Vec::new();

        let add_image = |idx: usize, images: &mut HashMap<String, Img>| -> Option<Block> {
            let s = &srcs[idx];
            let hash = blake3::hash(&s.bytes).to_hex().to_string();
            let (w, h) = imagesize::blob_size(&s.bytes).map(|d| (d.width as u32, d.height as u32)).unwrap_or((0, 0));
            images.entry(hash.clone()).or_insert_with(|| Img { bytes: s.bytes.clone(), mime: mime_of(&s.path) });
            Some(Block::Image { hash, w, h })
        };

        for (i, src) in srcs.iter().enumerate() {
            let kind = kind_of(&src.path);
            if !matches!(kind, Kind::Text | Kind::Markdown | Kind::Json) {
                continue;
            }
            let dir = src.path.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
            let fname = src.path.rsplit('/').next().unwrap_or(&src.path);
            let text = decode_text(&src.bytes);
            if kind == Kind::Json {
                match self.dayone(&text, dir, tz_min, &by_path, &mut used_images, &mut |idx, imgs| add_image(idx, imgs), &mut images) {
                    Ok(mut v) => {
                        for r in v.iter_mut() {
                            r.2 = src.path.clone();
                        }
                        raws.extend(v)
                    }
                    Err(e) => skipped.push(format!("{}（{e}）", src.path)),
                }
                let _ = i;
                continue;
            }
            let name_date = date_in_name(fname);
            let stem = fname.rsplit_once('.').map(|(s, _)| s).unwrap_or(fname);
            let file_title = {
                let n = normalize(stem);
                let mut t = n.clone();
                for (j, _) in n.char_indices() {
                    if let Some(f) = date_at_start(&n[j..]) {
                        t = format!("{}{}", &n[..j], &n[j + f.len..]);
                        break;
                    }
                }
                let t = clean_heading_rest(&t);
                if ["日记", "diary", "journal", "notes", "note", "未命名", "新建文本文档"].contains(&t.to_lowercase().as_str()) {
                    String::new()
                } else {
                    t
                }
            };
            let fallback = match (name_date, &src.mdate) {
                (Some((y, m, d)), _) => (fmt_date(y, m, d), "filename"),
                (None, Some(md)) => (md.clone(), "modified"),
                _ => (today(), "today"),
            };
            let ctx = Ctx { fallback, name_year: name_date.map(|d| d.0), file_title, markdown: kind == Kind::Markdown, dir };
            for raw in split_entries(&text, &ctx) {
                let mut resolve = |target: &str| -> Option<Block> {
                    let path = join_path(ctx.dir, target);
                    let idx = *by_path.get(&path)?;
                    used_images.insert(idx);
                    add_image(idx, &mut images)
                };
                let blocks = to_blocks(&raw.lines, &ctx, &mut resolve);
                raws.push((raw, blocks, src.path.clone()));
            }
        }

        // Loose photos: one entry per day.
        let mut photo_days: std::collections::BTreeMap<String, (Vec<Block>, &'static str, Vec<String>)> = Default::default();
        let mut loose: Vec<usize> = (0..srcs.len()).filter(|i| kind_of(&srcs[*i].path) == Kind::Image && !used_images.contains(i)).collect();
        loose.sort_by(|a, b| srcs[*a].path.cmp(&srcs[*b].path));
        for idx in loose {
            let s = &srcs[idx];
            let fname = s.path.rsplit('/').next().unwrap_or(&s.path);
            let (date, how) = match exif_date(&s.bytes) {
                Some(d) => (d, "exif"),
                None => match (date_in_name(fname), &s.mdate) {
                    (Some((y, m, d)), _) => (fmt_date(y, m, d), "filename"),
                    (None, Some(md)) => (md.clone(), "modified"),
                    _ => (today(), "today"),
                },
            };
            if let Some(b) = add_image(idx, &mut images) {
                let e = photo_days.entry(date).or_insert_with(|| (Vec::new(), how, Vec::new()));
                e.0.push(b);
                e.2.push(fname.to_string());
            }
        }
        for (date, (blocks, how, names)) in photo_days {
            let src = if names.len() == 1 { names[0].clone() } else { format!("{} 等 {} 张照片", names[0], names.len()) };
            raws.push((Raw { date, date_source: how, title: String::new(), lines: vec![] }, blocks, src));
        }

        // Build items + match against existing entries.
        let mut items = Vec::new();
        let mut seen: HashMap<(String, Vec<char>), String> = HashMap::new();
        let st = self.lock();
        for (n, (raw, blocks, source)) in raws.into_iter().enumerate() {
            let body = blocks_text(&blocks);
            if body.trim().is_empty() && raw.title.is_empty() && !blocks.iter().any(|b| matches!(b, Block::Image { .. })) {
                continue;
            }
            let hashes: Vec<String> = blocks.iter().filter_map(|b| if let Block::Image { hash, .. } = b { Some(hash.clone()) } else { None }).collect();
            let nt = norm_text(&format!("{}{}", raw.title, body));
            let mut item = Item {
                key: format!("i{n}"),
                date: raw.date.clone(),
                date_source: raw.date_source,
                title: raw.title.clone(),
                preview: body.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(120).collect(),
                words: doc::count_words(&raw.title) + doc::count_words(&body),
                images: hashes.len(),
                blocks,
                source,
                status: "new",
                match_id: None,
                match_title: None,
                score: 0.0,
                decision: "new",
            };
            let fingerprint = if nt.is_empty() { hashes.iter().flat_map(|h| h.chars()).collect() } else { nt.clone() };
            if let Some(prev) = seen.get(&(raw.date.clone(), fingerprint.clone())) {
                item.status = "duplicate";
                item.match_title = Some(format!("本次导入中的重复项（{prev}）"));
                item.score = 1.0;
            } else {
                seen.insert((raw.date.clone(), fingerprint), item.key.clone());
                let existing = st.store.entries_on(&raw.date)?;
                let mut best: Option<(f32, String, String)> = None;
                for (id, title, ebody) in &existing {
                    let en = norm_text(&format!("{title}{ebody}"));
                    let score = if !nt.is_empty() && en == nt {
                        1.0
                    } else if nt.is_empty() {
                        let imgs: String = st.store.conn.query_row("SELECT images FROM entries WHERE id=?", [id], |r| r.get(0))?;
                        if !hashes.is_empty() && hashes.iter().all(|h| imgs.contains(h.as_str())) { 1.0 } else { 0.0 }
                    } else {
                        let (jac, contain) = similarity(&nt, &en);
                        jac.max(if contain >= 0.9 { contain * 0.95 } else { 0.0 })
                    };
                    if best.as_ref().map(|b| score > b.0).unwrap_or(true) {
                        best = Some((score, id.clone(), if title.is_empty() { ebody.chars().take(24).collect() } else { title.clone() }));
                    }
                }
                if let Some((score, id, title)) = best {
                    item.match_id = Some(id);
                    item.match_title = Some(title);
                    item.score = score;
                    (item.status, item.decision) = if score >= 0.999 {
                        ("duplicate", "skip")
                    } else if score >= 0.6 {
                        ("similar", "skip")
                    } else {
                        ("sameDay", "new")
                    };
                }
            }
            if item.status == "duplicate" {
                item.decision = "skip";
            }
            items.push(item);
        }
        drop(st);
        items.sort_by(|a, b| b.date.cmp(&a.date));
        let plan_id = util::new_id();
        let analysis = Analysis { plan_id: plan_id.clone(), items: items.clone(), files: nfiles, skipped };
        self.imports.lock().unwrap().plans.insert(plan_id, Plan { items, images });
        Ok(analysis)
    }

    #[allow(clippy::too_many_arguments)]
    fn dayone(
        &self,
        text: &str,
        dir: &str,
        tz_min: i64,
        by_path: &HashMap<String, usize>,
        used: &mut HashSet<usize>,
        add_image: &mut dyn FnMut(usize, &mut HashMap<String, Img>) -> Option<Block>,
        images: &mut HashMap<String, Img>,
    ) -> Result<Vec<(Raw, Vec<Block>, String)>> {
        let v: Value = serde_json::from_str(text).map_err(|_| anyhow!("不是可识别的 JSON"))?;
        let entries = v.get("entries").and_then(|e| e.as_array()).ok_or_else(|| anyhow!("不是 Day One 导出格式"))?;
        let mut out = Vec::new();
        for e in entries {
            let created = e.get("creationDate").and_then(|d| d.as_str()).unwrap_or("");
            let date = parse_rfc3339_ms(created).map(|ms| util::date_from_ms(ms + tz_min * 60_000)).unwrap_or_else(today);
            let mut photos: HashMap<String, String> = HashMap::new();
            for ph in e.get("photos").and_then(|p| p.as_array()).into_iter().flatten() {
                if let (Some(id), Some(md5)) = (ph.get("identifier").and_then(|x| x.as_str()), ph.get("md5").and_then(|x| x.as_str())) {
                    let ty = ph.get("type").and_then(|x| x.as_str()).unwrap_or("jpeg");
                    photos.insert(id.to_string(), join_path(dir, &format!("photos/{md5}.{ty}")));
                }
            }
            let body = e.get("text").and_then(|t| t.as_str()).unwrap_or("").replace("\\.", ".").replace("\\-", "-").replace("\\!", "!");
            let ctx = Ctx { fallback: (date.clone(), "heading"), name_year: None, file_title: String::new(), markdown: true, dir };
            let mut lines: Vec<String> = body.lines().map(String::from).collect();
            let mut title = String::new();
            if let Some(i) = lines.iter().position(|l| !l.trim().is_empty()) {
                if let Some(h) = lines[i].trim().strip_prefix("# ") {
                    title = h.trim().to_string();
                    lines.remove(i);
                }
            }
            let mut resolve = |target: &str| -> Option<Block> {
                let path = match target.strip_prefix("dayone-moment://") {
                    Some(id) => photos.get(id)?.clone(),
                    None => join_path(dir, target),
                };
                let idx = *by_path.get(&path)?;
                used.insert(idx);
                add_image(idx, images)
            };
            let blocks = to_blocks(&lines, &ctx, &mut resolve);
            out.push((Raw { date, date_source: "heading", title, lines: vec![] }, blocks, String::new()));
        }
        Ok(out)
    }

    pub fn import_commit(&self, p: &Value) -> Result<Value> {
        let plan_id = p.get("planId").and_then(|v| v.as_str()).ok_or_else(|| anyhow!("missing planId"))?;
        let plan = self.imports.lock().unwrap().plans.remove(plan_id).ok_or_else(|| anyhow!("导入计划已失效，请重新分析"))?;
        let decisions = p.get("decisions").cloned().unwrap_or(json!({}));
        let batch = util::new_id();
        let origin = format!("import:{batch}");
        let (mut created, mut appended, mut skipped) = (0, 0, 0);
        let mut log = Vec::new();
        for item in &plan.items {
            let decision = decisions.get(&item.key).and_then(|d| d.as_str()).unwrap_or(item.decision);
            if decision == "skip" {
                skipped += 1;
                continue;
            }
            {
                let st = self.lock();
                for b in &item.blocks {
                    if let Block::Image { hash, .. } = b {
                        if let Some(img) = plan.images.get(hash) {
                            st.store.put_blob(&img.bytes, &img.mime, false)?;
                        }
                    }
                }
            }
            match (decision, &item.match_id) {
                ("append", Some(target)) => {
                    let mut blocks = Vec::new();
                    if !item.title.is_empty() {
                        blocks.push(Block::Heading(3, item.title.clone()));
                    }
                    blocks.extend(item.blocks.iter().cloned());
                    let mut st = self.lock();
                    let d = self.doc_hot(&mut st, target)?;
                    let nodes = doc::append_blocks(&d, &blocks, &origin)?;
                    self.persist_local(&st, target, &d)?;
                    drop(st);
                    self.emit("doc-changed", json!({ "id": target }));
                    log.push(json!({ "entry": target, "action": "append", "nodes": nodes }));
                    appended += 1;
                }
                _ => {
                    let sum = self.create_entry(&item.date, &item.title, &item.blocks)?;
                    log.push(json!({ "entry": sum.id, "action": "new" }));
                    created += 1;
                }
            }
        }
        let summary = format!("新建 {created} 篇，追加 {appended} 篇，跳过 {skipped} 篇");
        self.lock().store.conn.execute(
            "INSERT INTO imports(id,created,summary,items) VALUES(?,?,?,?)",
            rusqlite::params![batch, now_ms(), summary, serde_json::to_string(&log)?],
        )?;
        self.emit("entries-changed", json!({}));
        self.request_sync(true);
        Ok(json!({ "id": batch, "created": created, "appended": appended, "skipped": skipped, "summary": summary }))
    }

    pub fn import_history(&self) -> Result<Value> {
        let st = self.lock();
        let mut stmt = st.store.conn.prepare("SELECT id,created,summary,undone FROM imports ORDER BY created DESC LIMIT 50")?;
        let rows = stmt.query_map([], |r| {
            Ok(json!({ "id": r.get::<_, String>(0)?, "created": r.get::<_, i64>(1)?, "summary": r.get::<_, String>(2)?, "undone": r.get::<_, i64>(3)? != 0 }))
        })?;
        Ok(Value::Array(rows.collect::<rusqlite::Result<_>>()?))
    }

    pub fn import_undo(&self, id: &str) -> Result<Value> {
        let items: String = {
            let st = self.lock();
            let (items, undone): (String, i64) = st.store.conn.query_row("SELECT items,undone FROM imports WHERE id=?", [id], |r| Ok((r.get(0)?, r.get(1)?)))?;
            if undone != 0 {
                bail!("这次导入已经撤销过了");
            }
            items
        };
        let log: Vec<Value> = serde_json::from_str(&items)?;
        let mut n = 0;
        for it in log {
            let entry = it["entry"].as_str().unwrap_or_default().to_string();
            let mut st = self.lock();
            let Ok(d) = self.doc_hot(&mut st, &entry) else { continue };
            if it["action"] == "new" {
                doc::set_deleted(&d, true)?;
            } else {
                let nodes: Vec<String> = serde_json::from_value(it["nodes"].clone()).unwrap_or_default();
                doc::remove_blocks(&d, &nodes)?;
            }
            self.persist_local(&st, &entry, &d)?;
            drop(st);
            self.emit("doc-changed", json!({ "id": entry }));
            n += 1;
        }
        self.lock().store.conn.execute("UPDATE imports SET undone=1 WHERE id=?", [id])?;
        self.emit("entries-changed", json!({}));
        self.request_sync(true);
        Ok(json!({ "reverted": n }))
    }
}

/// "2020-01-02T03:04:05Z" / "+08:00" offsets → epoch ms.
fn parse_rfc3339_ms(s: &str) -> Option<i64> {
    let (y, m, d) = util::parse_iso_date(s)?;
    let t = s.get(11..19)?;
    let hh: i64 = t.get(0..2)?.parse().ok()?;
    let mm: i64 = t.get(3..5)?.parse().ok()?;
    let ss: i64 = t.get(6..8)?.parse().ok()?;
    let mut ms = (util::days_from_civil(y, m, d) * 86400 + hh * 3600 + mm * 60 + ss) * 1000;
    let tail = s[19..].trim_start_matches(|c: char| c == '.' || c.is_ascii_digit());
    if let Some(off) = tail.strip_prefix('+').map(|o| (1, o)).or_else(|| tail.strip_prefix('-').map(|o| (-1, o))) {
        let (sign, o) = off;
        let oh: i64 = o.get(0..2)?.parse().ok()?;
        let om: i64 = o.get(3..5).or_else(|| o.get(2..4)).and_then(|x| x.parse().ok()).unwrap_or(0);
        ms -= sign * (oh * 3600 + om * 60) * 1000;
    }
    Some(ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx(markdown: bool) -> Ctx<'static> {
        Ctx { fallback: ("2020-01-01".into(), "today"), name_year: None, file_title: String::new(), markdown, dir: "" }
    }

    #[test]
    fn splits_chinese_diary() {
        let txt = "我的日记本\n\n2023年5月1日 星期一 晴\n今天去了公园。\n\n心情不错\n2023年5月2日 周二 跑步\n跑了5公里\n2023年5月1日那天我说过的话不该被切开\n";
        let r = split_entries(txt, &ctx(false));
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].date, "2023-05-01");
        assert_eq!(r[0].title, "");
        assert!(r[0].lines.iter().any(|l| l.contains("我的日记本")));
        assert_eq!(r[1].date, "2023-05-02");
        assert_eq!(r[1].title, "跑步");
        assert!(r[1].lines.iter().any(|l| l.contains("那天我说过")));
    }

    #[test]
    fn infers_year_and_rollover() {
        let txt = "12月30日\n年末\n1月2日\n新年\n";
        let c = Ctx { name_year: Some(2022), ..ctx(false) };
        let r = split_entries(txt, &c);
        assert_eq!(r[0].date, "2022-12-30");
        assert_eq!(r[1].date, "2023-01-02");
    }

    #[test]
    fn markdown_blocks() {
        let lines: Vec<String> = "# 标题\n**加粗**文字\n- a\n- b\n> 引用\n![x](img/a.png)\n".lines().map(String::from).collect();
        let mut asked = Vec::new();
        let b = to_blocks(&lines, &ctx(true), &mut |t| {
            asked.push(t.to_string());
            Some(Block::Image { hash: "h".into(), w: 1, h: 1 })
        });
        assert_eq!(b[0], Block::Heading(1, "标题".into()));
        assert_eq!(b[1], Block::Para("加粗文字".into()));
        assert_eq!(b[2], Block::Bullets(vec!["a".into(), "b".into()]));
        assert_eq!(b[3], Block::Quote("引用".into()));
        assert!(matches!(b[4], Block::Image { .. }));
        assert_eq!(asked, vec!["img/a.png"]);
        assert_eq!(join_path("notes/2023", "../img/a%20b.png"), "notes/img/a b.png");
    }

    #[test]
    fn decodes_gbk_and_utf16() {
        let (gbk, _, _) = encoding_rs::GBK.encode("今天天气很好，我们去公园散步吧。晚上吃火锅。");
        assert_eq!(decode_text(&gbk), "今天天气很好，我们去公园散步吧。晚上吃火锅。");
        let mut u16 = vec![0xFF, 0xFE];
        for c in "日记".encode_utf16() {
            u16.extend_from_slice(&c.to_le_bytes());
        }
        assert_eq!(decode_text(&u16), "日记");
    }

    #[test]
    fn similarity_scores() {
        let a = norm_text("今天去公园散步，看到了很多花");
        let b = norm_text("今天去公园散步，看到了很多花。晚上回家吃饭");
        let (j, c) = similarity(&a, &b);
        assert!(c > 0.95, "containment {c}");
        assert!(j > 0.4 && j < 1.0, "jaccard {j}");
        assert_eq!(similarity(&a, &a).0, 1.0);
    }

    #[test]
    fn rfc3339() {
        assert_eq!(parse_rfc3339_ms("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_rfc3339_ms("1970-01-01T08:00:00+08:00"), Some(0));
        assert_eq!(parse_rfc3339_ms("2020-01-01T00:00:00.123Z").map(util::date_from_ms), Some("2020-01-01".into()));
    }
}
