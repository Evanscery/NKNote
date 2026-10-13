//! diary-core: the shared Rust core used by every shell (Tauri Android/Windows, dev server, later wasm).
//!
//! Hosts talk to it through two narrow channels:
//!   * `call(method, json)`  → json        — everything structured
//!   * `bin(method, json, bytes)` → bytes  — Loro updates, images, exports
//! and receive push notifications through an [`EventSink`].

pub mod crypto;
pub mod doc;
pub mod export;
pub mod importer;
pub mod remote;
pub mod search;
pub mod store;
pub mod sync;
pub mod util;

use anyhow::{anyhow, bail, Result};
use loro::{ExportMode, LoroDoc, VersionVector};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use store::Store;

pub trait EventSink: Send + Sync {
    fn emit(&self, event: &str, payload: Value);
}

pub struct NoEvents;
impl EventSink for NoEvents {
    fn emit(&self, _: &str, _: Value) {}
}

pub struct Inner {
    pub store: Store,
    /// Documents currently open in an editor; kept hot so pushes are cheap.
    pub docs: HashMap<String, LoroDoc>,
}

pub struct Core {
    inner: Mutex<Inner>,
    events: Box<dyn EventSink>,
    sync_running: Mutex<bool>,
    sync_wake: (Mutex<Option<bool>>, Condvar),
    imports: Mutex<importer::Staging>,
    default_name: String,
}

fn s<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v.get(k).and_then(|x| x.as_str()).ok_or_else(|| anyhow!("missing parameter `{k}`"))
}

impl Core {
    pub fn open(dir: &Path, device_name: &str, events: Box<dyn EventSink>) -> Result<Arc<Core>> {
        let store = Store::open(dir)?;
        Ok(Arc::new(Core {
            inner: Mutex::new(Inner { store, docs: HashMap::new() }),
            events,
            sync_running: Mutex::new(false),
            sync_wake: (Mutex::new(None), Condvar::new()),
            imports: Mutex::new(importer::Staging::default()),
            default_name: device_name.to_string(),
        }))
    }

    pub(crate) fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub(crate) fn emit(&self, ev: &str, payload: Value) {
        self.events.emit(ev, payload);
    }

    pub(crate) fn device_name(&self, store: &Store) -> String {
        store.kv("device.name").ok().flatten().unwrap_or_else(|| self.default_name.clone())
    }

    /// Cached doc, or a transient copy loaded from its snapshot.
    pub(crate) fn doc_ro(&self, st: &Inner, id: &str) -> Result<Option<LoroDoc>> {
        if let Some(d) = st.docs.get(id) {
            return Ok(Some(d.clone()));
        }
        Ok(match st.store.snapshot(id)? {
            Some(snap) => Some(LoroDoc::from_snapshot(&snap)?),
            None => None,
        })
    }

    fn doc_hot(&self, st: &mut Inner, id: &str) -> Result<LoroDoc> {
        if let Some(d) = st.docs.get(id) {
            return Ok(d.clone());
        }
        let snap = st.store.snapshot(id)?.ok_or_else(|| anyhow!("日记不存在: {id}"))?;
        let doc = LoroDoc::from_snapshot(&snap)?;
        st.docs.insert(id.to_string(), doc.clone());
        Ok(doc)
    }

    /// Writes a locally modified doc back to the store and schedules a push.
    pub(crate) fn persist_local(&self, st: &Inner, id: &str, doc: &LoroDoc) -> Result<store::EntrySummary> {
        let ix = doc::extract(doc);
        st.store.save_entry(id, &ix, &doc.export(ExportMode::Snapshot)?, true, false)?;
        st.store.get_summary(id)?.ok_or_else(|| anyhow!("save failed"))
    }

    pub fn create_entry(&self, date: &str, title: &str, blocks: &[doc::Block]) -> Result<store::EntrySummary> {
        let id = util::new_id();
        let d = doc::new_entry_doc(date, title, blocks, util::now_ms())?;
        let st = self.lock();
        let sum = self.persist_local(&st, &id, &d)?;
        drop(st);
        self.request_sync(true);
        Ok(sum)
    }

    // ---------- JSON channel ----------

    pub fn call(&self, method: &str, p: &Value) -> Result<Value> {
        Ok(match method {
            "app.info" => {
                let st = self.lock();
                json!({ "version": env!("CARGO_PKG_VERSION"), "deviceName": self.device_name(&st.store), "dataDir": st.store.dir })
            }
            "entries.list" => {
                let deleted = p.get("deleted").and_then(|v| v.as_bool()).unwrap_or(false);
                json!(self.lock().store.list(deleted)?)
            }
            "entries.get" => json!(self.lock().store.get_summary(s(p, "id")?)?),
            "entries.search" => json!(self.lock().store.search(s(p, "q")?)?),
            "entries.create" => {
                let date = p.get("date").and_then(|v| v.as_str()).map(String::from).unwrap_or_else(util::today);
                if util::parse_iso_date(&date).is_none() {
                    bail!("日期格式应为 YYYY-MM-DD");
                }
                json!(self.create_entry(&date, p.get("title").and_then(|v| v.as_str()).unwrap_or(""), &[])?)
            }
            "entries.delete" | "entries.restore" => {
                let id = s(p, "id")?;
                let mut st = self.lock();
                let d = self.doc_hot(&mut st, id)?;
                doc::set_deleted(&d, method == "entries.delete")?;
                let sum = self.persist_local(&st, id, &d)?;
                drop(st);
                self.emit("doc-changed", json!({ "id": id }));
                self.request_sync(true);
                json!(sum)
            }
            "entries.ackMerged" => {
                self.lock().store.clear_merged(s(p, "id")?)?;
                json!(true)
            }
            "doc.close" => {
                self.lock().docs.remove(s(p, "id")?);
                json!(true)
            }
            "blob.meta" => json!(self.lock().store.blob_meta(s(p, "hash")?)?),
            "sync.status" => self.sync_status()?,
            "sync.connect" => {
                let cfg: remote::RemoteConfig = serde_json::from_value(p.get("config").cloned().ok_or_else(|| anyhow!("missing config"))?)?;
                self.sync_connect(cfg, s(p, "password")?, p.get("recovery").and_then(|v| v.as_str()))?
            }
            "sync.test" => {
                let cfg: remote::RemoteConfig = serde_json::from_value(p.get("config").cloned().ok_or_else(|| anyhow!("missing config"))?)?;
                let r = cfg.open()?;
                let exists = r.get("vault.json")?.is_some();
                json!({ "ok": true, "vaultExists": exists })
            }
            "sync.disconnect" => {
                self.sync_disconnect()?;
                json!(true)
            }
            "sync.now" => {
                self.request_sync(false);
                json!(true)
            }
            "sync.setDeviceName" => {
                self.lock().store.set_kv("device.name", s(p, "name")?)?;
                json!(true)
            }
            "settings.get" => {
                let st = self.lock();
                let raw = st.store.kv(&format!("ui.{}", s(p, "key")?))?;
                raw.and_then(|r| serde_json::from_str(&r).ok()).unwrap_or(Value::Null)
            }
            "settings.set" => {
                let v = p.get("value").cloned().unwrap_or(Value::Null);
                self.lock().store.set_kv(&format!("ui.{}", s(p, "key")?), &v.to_string())?;
                json!(true)
            }
            "import.reset" => {
                *self.imports.lock().unwrap() = importer::Staging::default();
                json!(true)
            }
            "import.analyze" => json!(self.import_analyze(p)?),
            "import.commit" => self.import_commit(p)?,
            "import.history" => self.import_history()?,
            "import.undo" => self.import_undo(s(p, "id")?)?,
            _ => bail!("unknown method {method}"),
        })
    }

    // ---------- binary channel ----------

    pub fn bin(&self, method: &str, p: &Value, body: &[u8]) -> Result<Vec<u8>> {
        Ok(match method {
            // Full snapshot for an editor to start from.
            "doc.load" => {
                let id = s(p, "id")?;
                let mut st = self.lock();
                self.doc_hot(&mut st, id)?.export(ExportMode::Snapshot)?
            }
            // Local edits from the editor (Loro update bytes).
            "doc.push" => {
                let id = s(p, "id")?;
                let mut st = self.lock();
                let d = self.doc_hot(&mut st, id)?;
                d.import(body)?;
                let sum = self.persist_local(&st, id, &d)?;
                drop(st);
                self.emit("entry-updated", json!(sum));
                self.request_sync(true);
                Vec::new()
            }
            // Everything the editor hasn't seen yet, given its version vector.
            "doc.since" => {
                let id = s(p, "id")?;
                let mut st = self.lock();
                let d = self.doc_hot(&mut st, id)?;
                let vv = if body.is_empty() { VersionVector::default() } else { VersionVector::decode(body)? };
                d.export(ExportMode::updates(&vv))?
            }
            "blob.put" => {
                let mime = p.get("mime").and_then(|v| v.as_str()).unwrap_or("application/octet-stream");
                let hash = self.lock().store.put_blob(body, mime, false)?;
                hash.into_bytes()
            }
            "blob.get" => self.lock().store.read_blob(s(p, "hash")?)?.map(|(b, _)| b).ok_or_else(|| anyhow!("blob not found"))?,
            "import.add" => {
                let name = s(p, "name")?.to_string();
                let modified = p.get("modified").and_then(|v| v.as_i64());
                self.imports.lock().unwrap().add(name, body.to_vec(), modified);
                Vec::new()
            }
            "export.markdown" => {
                let st = self.lock();
                export::markdown_zip(self, &st)?
            }
            _ => bail!("unknown binary method {method}"),
        })
    }

    pub fn read_blob(&self, hash: &str) -> Option<(Vec<u8>, String)> {
        self.lock().store.read_blob(hash).ok().flatten()
    }

    // ---------- background sync ----------

    /// `debounce`: coalesce bursts of edits before hitting the network.
    pub fn request_sync(&self, debounce: bool) {
        let (m, cv) = &self.sync_wake;
        let mut g = m.lock().unwrap();
        *g = Some(g.unwrap_or(true) && debounce);
        cv.notify_all();
    }

    pub fn spawn_sync_worker(self: &Arc<Self>) {
        let core = Arc::clone(self);
        std::thread::Builder::new()
            .name("diary-sync".into())
            .spawn(move || loop {
                let debounce = {
                    let (m, cv) = &core.sync_wake;
                    let g = m.lock().unwrap();
                    let (mut g, _) = cv.wait_timeout_while(g, Duration::from_secs(120), |w| w.is_none()).unwrap();
                    g.take().unwrap_or(false)
                };
                if debounce {
                    std::thread::sleep(Duration::from_secs(4));
                    core.sync_wake.0.lock().unwrap().take();
                }
                core.run_sync();
            })
            .expect("spawn sync worker");
    }

    /// Runs one sync cycle now (blocking), reporting status through events.
    pub fn run_sync(&self) -> Option<Value> {
        if self.sync_session().ok().flatten().is_none() {
            return None;
        }
        {
            let mut r = self.sync_running.lock().unwrap();
            if *r {
                return None;
            }
            *r = true;
        }
        self.emit("sync-status", json!({ "running": true }));
        let res = self.sync_once();
        *self.sync_running.lock().unwrap() = false;
        let out = match res {
            Ok(v) => Some(v),
            Err(e) => {
                let msg = format!("{e:#}");
                let _ = self.lock().store.set_kv("sync.error", &msg);
                None
            }
        };
        self.emit("sync-status", self.sync_status().unwrap_or(Value::Null));
        out
    }
}
