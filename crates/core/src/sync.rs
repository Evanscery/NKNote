//! Serverless sync over dumb storage.
//!
//! Remote layout (everything except vault.json is end-to-end encrypted):
//!   vault.json                       key slots + KDF params
//!   devices/<dev>/head.bin           {seq, snap, name, ts}
//!   devices/<dev>/log/<seq>.bin      bundle of Loro updates (immutable)
//!   devices/<dev>/snap/<seq>.bin     bundle of full snapshots covering seq ≤ n
//!   blobs/<hmac(hash)>               images
//!
//! Each device only ever writes inside its own directory, so the storage layer never
//! sees write conflicts. Loro merges are commutative and idempotent, so the order in
//! which logs from different devices are applied does not matter.

use anyhow::{anyhow, bail, Context, Result};
use loro::{ExportMode, LoroDoc, VersionVector};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::crypto::{self, Keys, VaultHeader};
use crate::remote::{Remote, RemoteConfig};
use crate::util::{b64, b64_decode, new_id, now_ms};
use crate::Core;

const SNAP_EVERY: u64 = 48;

#[derive(Serialize, Deserialize, Default)]
struct Head {
    seq: u64,
    snap: u64,
    name: String,
    ts: i64,
}

pub fn dev_dir(dev: &str) -> String {
    format!("devices/{dev}")
}
fn log_path(dev: &str, seq: u64) -> String {
    format!("devices/{dev}/log/{seq:010}.bin")
}
fn snap_path(dev: &str, seq: u64) -> String {
    format!("devices/{dev}/snap/{seq:010}.bin")
}
fn head_path(dev: &str) -> String {
    format!("devices/{dev}/head.bin")
}

// ---------- bundle codec ----------

pub fn encode_bundle(items: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut out = b"DJB1".to_vec();
    out.extend_from_slice(&(items.len() as u32).to_le_bytes());
    for (id, data) in items {
        out.extend_from_slice(&(id.len() as u16).to_le_bytes());
        out.extend_from_slice(id.as_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(data);
    }
    out
}

pub fn decode_bundle(b: &[u8]) -> Result<Vec<(String, Vec<u8>)>> {
    let mut p = 0usize;
    let mut take = |n: usize| -> Result<&[u8]> {
        let s = b.get(p..p + n).ok_or_else(|| anyhow!("truncated bundle"))?;
        p += n;
        Ok(s)
    };
    if take(4)? != b"DJB1" {
        bail!("not a diary bundle");
    }
    let n = u32::from_le_bytes(take(4)?.try_into()?);
    let mut out = Vec::with_capacity(n as usize);
    for _ in 0..n {
        let il = u16::from_le_bytes(take(2)?.try_into()?) as usize;
        let id = String::from_utf8(take(il)?.to_vec())?;
        let dl = u32::from_le_bytes(take(4)?.try_into()?) as usize;
        out.push((id, take(dl)?.to_vec()));
    }
    Ok(out)
}

// ---------- persisted sync settings ----------

pub struct Session {
    pub config: RemoteConfig,
    pub keys: Keys,
    pub device: String,
    pub seq: u64,
    pub snap: u64,
    pub name: String,
}

impl Core {
    pub(crate) fn sync_session(&self) -> Result<Option<Session>> {
        let st = self.lock();
        let Some(cfg) = st.store.kv("sync.config")? else { return Ok(None) };
        let mk: [u8; 32] = b64_decode(&st.store.kv("sync.mk")?.ok_or_else(|| anyhow!("missing key"))?)?.try_into().map_err(|_| anyhow!("bad key"))?;
        Ok(Some(Session {
            config: serde_json::from_str(&cfg)?,
            keys: Keys::derive(mk),
            device: st.store.kv("sync.device")?.unwrap_or_default(),
            seq: st.store.kv("sync.seq")?.and_then(|s| s.parse().ok()).unwrap_or(0),
            snap: st.store.kv("sync.snap")?.and_then(|s| s.parse().ok()).unwrap_or(0),
            name: self.device_name(&st.store),
        }))
    }

    fn save_cursor(&self, s: &Session) -> Result<()> {
        let st = self.lock();
        st.store.set_kv("sync.device", &s.device)?;
        st.store.set_kv("sync.seq", &s.seq.to_string())?;
        st.store.set_kv("sync.snap", &s.snap.to_string())?;
        Ok(())
    }

    /// Connects this device to a vault, creating it on first use.
    /// Returns the recovery code when a new vault was created.
    pub fn sync_connect(&self, config: RemoteConfig, password: &str, recovery: Option<&str>) -> Result<serde_json::Value> {
        let remote = config.open()?;
        let (header, mk, code, created) = match remote.get("vault.json").context("读取 vault.json")? {
            None => {
                if remote.list("")?.iter().any(|e| e.name == "devices") {
                    bail!("该位置已有日记数据但缺少 vault.json，请换一个空文件夹");
                }
                let (h, mk, code) = crypto::create_vault(password)?;
                remote.put("vault.json", serde_json::to_string_pretty(&h)?.as_bytes())?;
                (h, mk, Some(code), true)
            }
            Some(raw) => {
                let mut h: VaultHeader = serde_json::from_slice(&raw).context("vault.json 格式错误")?;
                let mk = match recovery.filter(|r| !r.trim().is_empty()) {
                    Some(r) => {
                        let mk = crypto::unlock_with_recovery(&h, r)?;
                        crypto::rewrap_password(&mut h, &mk, password)?;
                        remote.put("vault.json", serde_json::to_string_pretty(&h)?.as_bytes())?;
                        mk
                    }
                    None => crypto::unlock_with_password(&h, password)?,
                };
                (h, mk, None, false)
            }
        };
        {
            let st = self.lock();
            st.store.set_kv("sync.config", &serde_json::to_string(&config)?)?;
            st.store.set_kv("sync.vault", &serde_json::to_string(&header)?)?;
            st.store.set_kv("sync.mk", &b64(&mk))?;
            // A fresh device id per connection: never reuse a cursor across vaults or restores.
            st.store.set_kv("sync.device", &new_id())?;
            st.store.set_kv("sync.seq", "0")?;
            st.store.set_kv("sync.snap", "0")?;
            st.store.del_kv("sync.error")?;
            st.store.clear_peers()?;
            st.store.mark_all_dirty()?;
        }
        self.request_sync(false);
        Ok(json!({ "created": created, "recoveryCode": code, "vaultId": header.vault_id }))
    }

    pub fn sync_disconnect(&self) -> Result<()> {
        let st = self.lock();
        for k in ["sync.config", "sync.vault", "sync.mk", "sync.device", "sync.seq", "sync.snap", "sync.last", "sync.error"] {
            st.store.del_kv(k)?;
        }
        st.store.clear_peers()?;
        Ok(())
    }

    pub fn sync_status(&self) -> Result<serde_json::Value> {
        let st = self.lock();
        let cfg: Option<RemoteConfig> = st.store.kv("sync.config")?.and_then(|c| serde_json::from_str(&c).ok());
        let pending: i64 = st.store.conn.query_row("SELECT COUNT(*) FROM entries WHERE dirty=1", [], |r| r.get(0))?;
        let pending_blobs: i64 = st.store.conn.query_row("SELECT COUNT(*) FROM blobs WHERE uploaded=0", [], |r| r.get(0))?;
        let peers: Vec<_> = st.store.peers()?.into_iter().map(|(id, seq, name, seen)| json!({"id": id, "seq": seq, "name": name, "seen": seen})).collect();
        Ok(json!({
            "configured": cfg.is_some(),
            "kind": cfg.as_ref().map(|c| match c { RemoteConfig::Folder{..} => "folder", RemoteConfig::Webdav{..} => "webdav", RemoteConfig::Gdrive{..} => "gdrive" }),
            "label": cfg.as_ref().map(|c| c.label()),
            "running": *self.sync_running.lock().unwrap(),
            "lastSync": st.store.kv("sync.last")?.and_then(|s| s.parse::<i64>().ok()),
            "lastError": st.store.kv("sync.error")?,
            "device": st.store.kv("sync.device")?,
            "deviceName": self.device_name(&st.store),
            "pendingEntries": pending,
            "pendingBlobs": pending_blobs,
            "peers": peers,
        }))
    }

    /// One full push + pull cycle. Safe to call repeatedly.
    pub fn sync_once(&self) -> Result<serde_json::Value> {
        let Some(mut s) = self.sync_session()? else { return Ok(json!({"skipped": true})) };
        let remote = s.config.open()?;
        let (mut pushed, mut pulled, mut blobs_up, mut blobs_down) = (0usize, 0usize, 0usize, 0usize);

        // Clone detection: someone else (a restored backup of this device) advanced our head.
        if let Some(raw) = remote.get(&head_path(&s.device))? {
            let h: Head = serde_json::from_slice(&crypto::open(&s.keys.log, &raw, head_path(&s.device).as_bytes())?)?;
            if h.seq > s.seq {
                s.device = new_id();
                s.seq = 0;
                s.snap = 0;
                self.save_cursor(&s)?;
            }
        }

        // 1. Blobs first, so a log never references an image that isn't uploaded yet.
        let pending = self.lock().store.pending_blobs()?;
        for hash in pending {
            let Some((bytes, mime)) = self.lock().store.read_blob(&hash)? else { continue };
            let path = format!("blobs/{}", s.keys.blob_name(&hash));
            let mut plain = vec![mime.len() as u8];
            plain.extend_from_slice(mime.as_bytes());
            plain.extend_from_slice(&bytes);
            remote.put(&path, &crypto::seal(&s.keys.blob, &plain, path.as_bytes()))?;
            self.lock().store.mark_blob_uploaded(&hash)?;
            blobs_up += 1;
        }

        // 2. Push local changes as one immutable log file.
        let mut items = Vec::new();
        let mut exported = Vec::new();
        {
            let st = self.lock();
            for (id, synced) in st.store.dirty()? {
                let Some(doc) = self.doc_ro(&st, &id)? else { continue };
                let from = synced.and_then(|b| VersionVector::decode(&b).ok()).unwrap_or_default();
                let bytes = doc.export(ExportMode::updates(&from))?;
                exported.push((id.clone(), doc.oplog_vv()));
                items.push((id, bytes));
            }
        }
        if !items.is_empty() {
            let seq = s.seq + 1;
            let path = log_path(&s.device, seq);
            remote.put(&path, &crypto::seal(&s.keys.log, &encode_bundle(&items), path.as_bytes()))?;
            s.seq = seq;
            self.save_cursor(&s)?;
            let st = self.lock();
            for (id, vv) in &exported {
                let now = self.doc_ro(&st, id)?.map(|d| d.oplog_vv());
                st.store.mark_synced(id, &vv.encode(), now.as_ref() != Some(vv))?;
            }
            pushed = items.len();
            self.write_head(&*remote, &s)?;
        }

        // 3. Pull everyone else.
        for dev in remote.list("devices/")?.into_iter().filter(|e| e.is_dir && e.name != s.device) {
            let hp = head_path(&dev.name);
            let Some(raw) = remote.get(&hp)? else { continue };
            let head: Head = serde_json::from_slice(&crypto::open(&s.keys.log, &raw, hp.as_bytes())?)?;
            let mut last = self.lock().store.peer_seq(&dev.name)?;
            while last < head.seq {
                let next = last + 1;
                let lp = log_path(&dev.name, next);
                if let Some(raw) = remote.get(&lp)? {
                    pulled += self.apply_bundle(&decode_bundle(&crypto::open(&s.keys.log, &raw, lp.as_bytes())?)?)?;
                    last = next;
                } else {
                    // Log compacted away: fall back to that device's newest snapshot.
                    let best = remote
                        .list(&format!("{}/snap/", dev_dir(&dev.name)))?
                        .iter()
                        .filter_map(|e| e.name.strip_suffix(".bin")?.parse::<u64>().ok())
                        .filter(|n| *n >= next)
                        .max();
                    let Some(n) = best else { break };
                    let sp = snap_path(&dev.name, n);
                    let Some(raw) = remote.get(&sp)? else { break };
                    pulled += self.apply_bundle(&decode_bundle(&crypto::open(&s.keys.log, &raw, sp.as_bytes())?)?)?;
                    last = n;
                }
                self.lock().store.set_peer(&dev.name, last, &head.name)?;
            }
            if last == head.seq {
                self.lock().store.set_peer(&dev.name, last, &head.name)?;
            }
        }

        // 4. Images referenced by pulled entries.
        let missing = self.lock().store.missing_blobs()?;
        for hash in missing {
            let path = format!("blobs/{}", s.keys.blob_name(&hash));
            let Some(raw) = remote.get(&path)? else { continue };
            let plain = crypto::open(&s.keys.blob, &raw, path.as_bytes())?;
            let ml = *plain.first().ok_or_else(|| anyhow!("empty blob"))? as usize;
            let mime = String::from_utf8_lossy(&plain[1..1 + ml]).into_owned();
            let data = &plain[1 + ml..];
            if blake3::hash(data).to_hex().as_str() != hash {
                bail!("blob {hash} failed integrity check");
            }
            self.lock().store.put_blob(data, &mime, true)?;
            blobs_down += 1;
            self.emit("blob-ready", json!({ "hash": hash }));
        }

        // 5. Compaction: a full snapshot lets old logs be deleted without coordination.
        if s.seq >= s.snap + SNAP_EVERY {
            self.compact(&*remote, &mut s)?;
        }

        {
            let st = self.lock();
            st.store.set_kv("sync.last", &now_ms().to_string())?;
            st.store.del_kv("sync.error")?;
        }
        if pulled > 0 {
            self.emit("entries-changed", json!({}));
        }
        Ok(json!({"pushed": pushed, "pulled": pulled, "blobsUp": blobs_up, "blobsDown": blobs_down, "device": s.device}))
    }

    fn write_head(&self, remote: &dyn Remote, s: &Session) -> Result<()> {
        let head = Head { seq: s.seq, snap: s.snap, name: s.name.clone(), ts: now_ms() };
        let hp = head_path(&s.device);
        remote.put(&hp, &crypto::seal(&s.keys.log, &serde_json::to_vec(&head)?, hp.as_bytes()))
    }

    fn compact(&self, remote: &dyn Remote, s: &mut Session) -> Result<()> {
        let items = {
            let st = self.lock();
            let mut items = Vec::new();
            for id in st.store.ids()? {
                if let Some(doc) = self.doc_ro(&st, &id)? {
                    items.push((id, doc.export(ExportMode::Snapshot)?));
                }
            }
            items
        };
        let sp = snap_path(&s.device, s.seq);
        remote.put(&sp, &crypto::seal(&s.keys.log, &encode_bundle(&items), sp.as_bytes()))?;
        let old = s.snap;
        s.snap = s.seq;
        self.save_cursor(s)?;
        self.write_head(remote, s)?;
        let dir = dev_dir(&s.device);
        for e in remote.list(&format!("{dir}/snap/"))? {
            if e.name.strip_suffix(".bin").and_then(|n| n.parse::<u64>().ok()).is_some_and(|n| n < s.snap) {
                remote.delete(&format!("{dir}/snap/{}", e.name))?;
            }
        }
        for e in remote.list(&format!("{dir}/log/"))? {
            if e.name.strip_suffix(".bin").and_then(|n| n.parse::<u64>().ok()).is_some_and(|n| n <= old) {
                remote.delete(&format!("{dir}/log/{}", e.name))?;
            }
        }
        Ok(())
    }

    /// Imports remote updates/snapshots. Returns how many entries changed.
    pub(crate) fn apply_bundle(&self, items: &[(String, Vec<u8>)]) -> Result<usize> {
        let mut changed = 0;
        for (id, data) in items {
            let st = self.lock();
            let cached = st.docs.get(id).cloned();
            let doc = match cached {
                Some(d) => d,
                None => match st.store.snapshot(id)? {
                    Some(snap) => LoroDoc::from_snapshot(&snap)?,
                    None => LoroDoc::new(),
                },
            };
            let before = doc.oplog_vv();
            let mut batch = st.store.pending_updates(id)?;
            let had_pending = !batch.is_empty();
            batch.push(data.clone());
            let status = doc.import_batch(&batch)?;
            if status.pending.is_some() {
                st.store.set_pending(id, &batch)?;
            } else if had_pending {
                st.store.set_pending(id, &[])?;
            }
            if doc.oplog_vv() == before {
                continue;
            }
            let was_dirty = st.store.is_dirty(id)?;
            // More than one head = edits made without seeing each other (offline on two devices).
            let merged = doc.oplog_frontiers().len() > 1;
            let ix = crate::doc::extract(&doc);
            st.store.save_entry(id, &ix, &doc.export(ExportMode::Snapshot)?, false, merged)?;
            if !was_dirty {
                st.store.mark_synced(id, &doc.oplog_vv().encode(), false)?;
            }
            changed += 1;
            drop(st);
            self.emit("doc-changed", json!({ "id": id }));
        }
        Ok(changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bundle_roundtrip() {
        let items = vec![("a".to_string(), vec![1, 2, 3]), ("bb".to_string(), vec![])];
        assert_eq!(decode_bundle(&encode_bundle(&items)).unwrap(), items);
        assert!(decode_bundle(b"DJB1\x05\0\0\0").is_err());
    }
}
