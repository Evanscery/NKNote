//! Local persistence: SQLite (entries, index, sync bookkeeping) + content-addressed blob files.

use anyhow::{Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::path::{Path, PathBuf};

use crate::doc::EntryIndex;
use crate::search;
use crate::util::now_ms;

pub struct Store {
    pub conn: Connection,
    pub dir: PathBuf,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EntrySummary {
    pub id: String,
    pub date: String,
    pub title: String,
    pub preview: String,
    pub cover: Option<String>,
    pub images: usize,
    pub words: i64,
    pub mood: Option<String>,
    pub updated: i64,
    pub merged: bool,
    pub deleted: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct BlobMeta {
    pub hash: String,
    pub mime: String,
    pub size: i64,
    pub w: Option<i64>,
    pub h: Option<i64>,
}

const SCHEMA: &str = r#"
PRAGMA journal_mode=WAL;
PRAGMA synchronous=NORMAL;
CREATE TABLE IF NOT EXISTS kv(k TEXT PRIMARY KEY, v TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS entries(
  id TEXT PRIMARY KEY,
  date TEXT NOT NULL,
  title TEXT NOT NULL DEFAULT '',
  preview TEXT NOT NULL DEFAULT '',
  body TEXT NOT NULL DEFAULT '',
  cover TEXT,
  images TEXT NOT NULL DEFAULT '[]',
  words INTEGER NOT NULL DEFAULT 0,
  mood TEXT,
  deleted INTEGER NOT NULL DEFAULT 0,
  created INTEGER NOT NULL DEFAULT 0,
  updated INTEGER NOT NULL DEFAULT 0,
  merged INTEGER NOT NULL DEFAULT 0,
  dirty INTEGER NOT NULL DEFAULT 0,
  synced_vv BLOB,
  snapshot BLOB NOT NULL
);
CREATE INDEX IF NOT EXISTS entries_date ON entries(date);
CREATE VIRTUAL TABLE IF NOT EXISTS fts USING fts5(id UNINDEXED, content, tokenize='unicode61 remove_diacritics 2');
CREATE TABLE IF NOT EXISTS blobs(
  hash TEXT PRIMARY KEY,
  mime TEXT NOT NULL,
  size INTEGER NOT NULL,
  w INTEGER, h INTEGER,
  uploaded INTEGER NOT NULL DEFAULT 0,
  created INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS pending(doc_id TEXT NOT NULL, data BLOB NOT NULL);
CREATE INDEX IF NOT EXISTS pending_doc ON pending(doc_id);
CREATE TABLE IF NOT EXISTS peers(device TEXT PRIMARY KEY, seq INTEGER NOT NULL, name TEXT, seen INTEGER);
CREATE TABLE IF NOT EXISTS imports(id TEXT PRIMARY KEY, created INTEGER NOT NULL, summary TEXT NOT NULL, items TEXT NOT NULL, undone INTEGER NOT NULL DEFAULT 0);
"#;

const SUMMARY_COLS: &str = "id, date, title, preview, cover, images, words, mood, updated, merged, deleted";

fn summary(r: &rusqlite::Row) -> rusqlite::Result<EntrySummary> {
    let images: String = r.get(5)?;
    Ok(EntrySummary {
        id: r.get(0)?,
        date: r.get(1)?,
        title: r.get(2)?,
        preview: r.get(3)?,
        cover: r.get(4)?,
        images: serde_json::from_str::<Vec<String>>(&images).map(|v| v.len()).unwrap_or(0),
        words: r.get(6)?,
        mood: r.get(7)?,
        updated: r.get(8)?,
        merged: r.get::<_, i64>(9)? != 0,
        deleted: r.get::<_, i64>(10)? != 0,
    })
}

impl Store {
    pub fn open(dir: &Path) -> Result<Store> {
        std::fs::create_dir_all(dir.join("blobs")).with_context(|| format!("create {}", dir.display()))?;
        let conn = Connection::open(dir.join("diary.db"))?;
        conn.execute_batch(SCHEMA)?;
        Ok(Store { conn, dir: dir.to_path_buf() })
    }

    // ---------- kv ----------
    pub fn kv(&self, k: &str) -> Result<Option<String>> {
        Ok(self.conn.query_row("SELECT v FROM kv WHERE k=?", [k], |r| r.get(0)).optional()?)
    }
    pub fn set_kv(&self, k: &str, v: &str) -> Result<()> {
        self.conn.execute("INSERT INTO kv(k,v) VALUES(?,?) ON CONFLICT(k) DO UPDATE SET v=excluded.v", [k, v])?;
        Ok(())
    }
    pub fn del_kv(&self, k: &str) -> Result<()> {
        self.conn.execute("DELETE FROM kv WHERE k=?", [k])?;
        Ok(())
    }

    // ---------- entries ----------
    pub fn snapshot(&self, id: &str) -> Result<Option<Vec<u8>>> {
        Ok(self.conn.query_row("SELECT snapshot FROM entries WHERE id=?", [id], |r| r.get(0)).optional()?)
    }

    /// Persists a document snapshot and refreshes the derived index.
    /// `local` marks it dirty (needs push); `merged` flags concurrent remote edits.
    pub fn save_entry(&self, id: &str, ix: &EntryIndex, snapshot: &[u8], local: bool, merged: bool) -> Result<()> {
        let images = serde_json::to_string(&ix.images)?;
        self.conn.execute(
            "INSERT INTO entries(id,date,title,preview,body,cover,images,words,mood,deleted,created,updated,merged,dirty,snapshot)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)
             ON CONFLICT(id) DO UPDATE SET date=excluded.date,title=excluded.title,preview=excluded.preview,body=excluded.body,
               cover=excluded.cover,images=excluded.images,words=excluded.words,mood=excluded.mood,deleted=excluded.deleted,
               created=excluded.created,updated=excluded.updated,merged=MAX(entries.merged,excluded.merged),
               dirty=MAX(entries.dirty,excluded.dirty),snapshot=excluded.snapshot",
            params![id, ix.date, ix.title, ix.preview, ix.text, ix.cover, images, ix.words, ix.mood, ix.deleted as i64, ix.created, now_ms(), merged as i64, local as i64, snapshot],
        )?;
        self.conn.execute("DELETE FROM fts WHERE id=?", [id])?;
        if !ix.deleted {
            let content = search::index_text(&format!("{}\n{}", ix.title, ix.text));
            self.conn.execute("INSERT INTO fts(id,content) VALUES(?,?)", params![id, content])?;
        }
        Ok(())
    }

    pub fn list(&self, deleted: bool) -> Result<Vec<EntrySummary>> {
        let sql = format!("SELECT {SUMMARY_COLS} FROM entries WHERE deleted=? ORDER BY date DESC, created DESC");
        let mut st = self.conn.prepare(&sql)?;
        let rows = st.query_map([deleted as i64], summary)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn get_summary(&self, id: &str) -> Result<Option<EntrySummary>> {
        let sql = format!("SELECT {SUMMARY_COLS} FROM entries WHERE id=?");
        Ok(self.conn.query_row(&sql, [id], summary).optional()?)
    }

    pub fn search(&self, q: &str) -> Result<Vec<EntrySummary>> {
        let cols = SUMMARY_COLS.split(", ").map(|c| format!("e.{c}")).collect::<Vec<_>>().join(",");
        let mut out = Vec::new();
        if let Some(expr) = search::match_expr(q) {
            let sql = format!("SELECT {cols} FROM fts JOIN entries e ON e.id=fts.id WHERE fts MATCH ? AND e.deleted=0 ORDER BY e.date DESC LIMIT 200");
            let mut st = self.conn.prepare(&sql)?;
            for r in st.query_map([expr], summary)? {
                out.push(r?);
            }
        } else {
            let like = format!("%{}%", q.trim().replace('%', "").replace('_', ""));
            let sql = format!("SELECT {cols} FROM entries e WHERE e.deleted=0 AND (e.title LIKE ?1 OR e.body LIKE ?1) ORDER BY e.date DESC LIMIT 200");
            let mut st = self.conn.prepare(&sql)?;
            for r in st.query_map([like], summary)? {
                out.push(r?);
            }
        }
        Ok(out)
    }

    pub fn ids(&self) -> Result<Vec<String>> {
        let mut st = self.conn.prepare("SELECT id FROM entries")?;
        let rows = st.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// (id, title, body) of live entries on a date — used for import de-duplication.
    pub fn entries_on(&self, date: &str) -> Result<Vec<(String, String, String)>> {
        let mut st = self.conn.prepare("SELECT id,title,body FROM entries WHERE date=? AND deleted=0")?;
        let rows = st.query_map([date], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn dirty(&self) -> Result<Vec<(String, Option<Vec<u8>>)>> {
        let mut st = self.conn.prepare("SELECT id, synced_vv FROM entries WHERE dirty=1")?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn is_dirty(&self, id: &str) -> Result<bool> {
        Ok(self.conn.query_row("SELECT dirty FROM entries WHERE id=?", [id], |r| r.get::<_, i64>(0)).optional()?.unwrap_or(0) != 0)
    }

    pub fn mark_synced(&self, id: &str, vv: &[u8], still_dirty: bool) -> Result<()> {
        self.conn.execute("UPDATE entries SET synced_vv=?, dirty=? WHERE id=?", params![vv, still_dirty as i64, id])?;
        Ok(())
    }

    pub fn clear_merged(&self, id: &str) -> Result<()> {
        self.conn.execute("UPDATE entries SET merged=0 WHERE id=?", [id])?;
        Ok(())
    }

    pub fn mark_all_dirty(&self) -> Result<()> {
        self.conn.execute("UPDATE entries SET dirty=1, synced_vv=NULL", [])?;
        self.conn.execute("UPDATE blobs SET uploaded=0", [])?;
        Ok(())
    }

    // ---------- blobs ----------
    pub fn blob_path(&self, hash: &str) -> PathBuf {
        let safe: String = hash.chars().filter(|c| c.is_ascii_hexdigit()).collect();
        self.dir.join("blobs").join(safe.get(..2).unwrap_or("00")).join(&safe)
    }

    pub fn has_blob(&self, hash: &str) -> bool {
        self.blob_path(hash).exists()
    }

    pub fn put_blob(&self, bytes: &[u8], mime: &str, uploaded: bool) -> Result<String> {
        let hash = blake3::hash(bytes).to_hex().to_string();
        let path = self.blob_path(&hash);
        if !path.exists() {
            std::fs::create_dir_all(path.parent().unwrap())?;
            let tmp = path.with_extension("tmp");
            std::fs::write(&tmp, bytes)?;
            std::fs::rename(&tmp, &path)?;
        }
        let dims = imagesize::blob_size(bytes).ok();
        self.conn.execute(
            "INSERT INTO blobs(hash,mime,size,w,h,uploaded,created) VALUES(?,?,?,?,?,?,?)
             ON CONFLICT(hash) DO UPDATE SET uploaded=MAX(blobs.uploaded, excluded.uploaded)",
            params![hash, mime, bytes.len() as i64, dims.map(|d| d.width as i64), dims.map(|d| d.height as i64), uploaded as i64, now_ms()],
        )?;
        Ok(hash)
    }

    pub fn blob_meta(&self, hash: &str) -> Result<Option<BlobMeta>> {
        Ok(self
            .conn
            .query_row("SELECT hash,mime,size,w,h FROM blobs WHERE hash=?", [hash], |r| {
                Ok(BlobMeta { hash: r.get(0)?, mime: r.get(1)?, size: r.get(2)?, w: r.get(3)?, h: r.get(4)? })
            })
            .optional()?)
    }

    pub fn read_blob(&self, hash: &str) -> Result<Option<(Vec<u8>, String)>> {
        let path = self.blob_path(hash);
        if !path.exists() {
            return Ok(None);
        }
        let mime = self.blob_meta(hash)?.map(|m| m.mime).unwrap_or_else(|| "application/octet-stream".into());
        Ok(Some((std::fs::read(path)?, mime)))
    }

    pub fn pending_blobs(&self) -> Result<Vec<String>> {
        let mut st = self.conn.prepare("SELECT hash FROM blobs WHERE uploaded=0")?;
        let rows = st.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn mark_blob_uploaded(&self, hash: &str) -> Result<()> {
        self.conn.execute("UPDATE blobs SET uploaded=1 WHERE hash=?", [hash])?;
        Ok(())
    }

    /// Image hashes referenced by entries but missing on disk.
    pub fn missing_blobs(&self) -> Result<Vec<String>> {
        let mut st = self.conn.prepare("SELECT images FROM entries WHERE images != '[]'")?;
        let mut out = Vec::new();
        for row in st.query_map([], |r| r.get::<_, String>(0))? {
            for h in serde_json::from_str::<Vec<String>>(&row?).unwrap_or_default() {
                if !self.has_blob(&h) && !out.contains(&h) {
                    out.push(h);
                }
            }
        }
        Ok(out)
    }

    // ---------- out-of-order remote updates ----------
    /// Updates whose causal dependencies have not arrived yet (e.g. device C's edit
    /// on top of B's change, pulled before B's log). Re-imported on every later apply.
    pub fn pending_updates(&self, id: &str) -> Result<Vec<Vec<u8>>> {
        let mut st = self.conn.prepare("SELECT data FROM pending WHERE doc_id=?")?;
        let rows = st.query_map([id], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
    pub fn set_pending(&self, id: &str, updates: &[Vec<u8>]) -> Result<()> {
        self.conn.execute("DELETE FROM pending WHERE doc_id=?", [id])?;
        for u in updates {
            self.conn.execute("INSERT INTO pending(doc_id,data) VALUES(?,?)", params![id, u])?;
        }
        Ok(())
    }

    // ---------- peers ----------
    pub fn peer_seq(&self, device: &str) -> Result<u64> {
        Ok(self.conn.query_row("SELECT seq FROM peers WHERE device=?", [device], |r| r.get::<_, i64>(0)).optional()?.unwrap_or(0) as u64)
    }
    pub fn set_peer(&self, device: &str, seq: u64, name: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO peers(device,seq,name,seen) VALUES(?,?,?,?) ON CONFLICT(device) DO UPDATE SET seq=excluded.seq,name=excluded.name,seen=excluded.seen",
            params![device, seq as i64, name, now_ms()],
        )?;
        Ok(())
    }
    pub fn peers(&self) -> Result<Vec<(String, u64, String, i64)>> {
        let mut st = self.conn.prepare("SELECT device,seq,COALESCE(name,''),COALESCE(seen,0) FROM peers ORDER BY seen DESC")?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? as u64, r.get(2)?, r.get(3)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
    pub fn clear_peers(&self) -> Result<()> {
        self.conn.execute("DELETE FROM peers", [])?;
        Ok(())
    }
}
