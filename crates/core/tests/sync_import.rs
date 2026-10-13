use diary_core::doc::{self, Block};
use diary_core::{Core, NoEvents};
use loro::{ExportMode, LoroDoc};
use serde_json::{json, Value};
use std::io::Write;
use std::sync::Arc;

fn core(dir: &std::path::Path, name: &str) -> Arc<Core> {
    Core::open(&dir.join(name), name, Box::new(NoEvents)).unwrap()
}

fn folder(remote: &std::path::Path) -> Value {
    json!({ "config": { "kind": "folder", "path": remote.to_str().unwrap() }, "password": "correct horse" })
}

/// Simulates the editor: load snapshot, edit locally, push the delta back.
fn edit(c: &Core, id: &str, f: impl FnOnce(&LoroDoc)) {
    let snap = c.bin("doc.load", &json!({"id": id}), &[]).unwrap();
    let d = LoroDoc::from_snapshot(&snap).unwrap();
    let vv = d.oplog_vv();
    f(&d);
    d.commit();
    c.bin("doc.push", &json!({"id": id}), &d.export(ExportMode::updates(&vv)).unwrap()).unwrap();
}

fn text_of(c: &Core, id: &str) -> String {
    let snap = c.bin("doc.load", &json!({"id": id}), &[]).unwrap();
    doc::extract(&LoroDoc::from_snapshot(&snap).unwrap()).text
}

fn list(c: &Core) -> Vec<Value> {
    c.call("entries.list", &json!({})).unwrap().as_array().unwrap().clone()
}

#[test]
fn two_devices_converge_through_folder() {
    let tmp = tempfile::tempdir().unwrap();
    let remote = tmp.path().join("remote");
    let a = core(tmp.path(), "a");
    let b = core(tmp.path(), "b");

    // A creates the vault and an entry with an image.
    let r = a.call("sync.connect", &folder(&remote)).unwrap();
    assert_eq!(r["created"], true);
    let code = r["recoveryCode"].as_str().unwrap().to_string();
    let img = b"\x89PNG\r\n\x1a\n fake image bytes";
    let hash = String::from_utf8(a.bin("blob.put", &json!({"mime": "image/png"}), img).unwrap()).unwrap();
    let e = a.call("entries.create", &json!({"date": "2024-03-01", "title": "春"})).unwrap();
    let id = e["id"].as_str().unwrap().to_string();
    edit(&a, &id, |d| {
        doc::append_blocks(d, &[Block::Para("hello from A".into()), Block::Image { hash: hash.clone(), w: 1, h: 1 }], "t").unwrap();
    });
    a.run_sync().expect("sync a");

    // Wrong password is rejected; right one joins.
    let mut bad = folder(&remote);
    bad["password"] = json!("nope nope");
    assert!(b.call("sync.connect", &bad).is_err());
    assert_eq!(b.call("sync.connect", &folder(&remote)).unwrap()["created"], false);
    b.run_sync().expect("sync b");
    let lb = list(&b);
    assert_eq!(lb.len(), 1);
    assert_eq!(lb[0]["title"], "春");
    assert!(text_of(&b, &id).contains("hello from A"));
    assert_eq!(b.read_blob(&hash).unwrap().0, img, "image travelled end-to-end encrypted");

    // Concurrent offline edits on both devices merge without loss.
    edit(&a, &id, |d| {
        doc::append_blocks(d, &[Block::Para("A offline".into())], "t").unwrap();
    });
    edit(&b, &id, |d| {
        doc::append_blocks(d, &[Block::Para("B offline".into())], "t").unwrap();
    });
    a.run_sync().unwrap();
    b.run_sync().unwrap();
    a.run_sync().unwrap();
    let (ta, tb) = (text_of(&a, &id), text_of(&b, &id));
    assert_eq!(ta, tb);
    assert!(ta.contains("A offline") && ta.contains("B offline"));
    assert_eq!(list(&a)[0]["merged"], true, "concurrent edit is flagged for review");

    // Remote files are opaque.
    let any_log = walk(&remote).into_iter().find(|p| p.contains("/log/")).unwrap();
    let raw = std::fs::read(&any_log).unwrap();
    assert!(!String::from_utf8_lossy(&raw).contains("hello"));

    // Deletion propagates.
    a.call("entries.delete", &json!({"id": id})).unwrap();
    a.run_sync().unwrap();
    b.run_sync().unwrap();
    assert!(list(&b).is_empty());
    assert_eq!(b.call("entries.list", &json!({"deleted": true})).unwrap().as_array().unwrap().len(), 1);

    // Recovery code resets the password and still opens the vault.
    let c = core(tmp.path(), "c");
    let mut rec = folder(&remote);
    rec["password"] = json!("brand new pass");
    rec["recovery"] = json!(code);
    c.call("sync.connect", &rec).unwrap();
    let r = c.run_sync().unwrap_or_else(|| panic!("{}", c.call("sync.status", &json!({})).unwrap()));
    eprintln!("C sync: {r} status {} live {:?}", c.call("sync.status", &json!({})).unwrap(), list(&c));
    assert_eq!(c.call("entries.list", &json!({"deleted": true})).unwrap().as_array().unwrap().len(), 1);
}

fn walk(p: &std::path::Path) -> Vec<String> {
    let mut out = vec![];
    for e in std::fs::read_dir(p).unwrap() {
        let e = e.unwrap();
        if e.file_type().unwrap().is_dir() {
            out.extend(walk(&e.path()));
        } else {
            out.push(e.path().to_string_lossy().into_owned());
        }
    }
    out
}

#[test]
fn compaction_and_bootstrap_from_snapshot() {
    let tmp = tempfile::tempdir().unwrap();
    let remote = tmp.path().join("remote");
    let a = core(tmp.path(), "a");
    a.call("sync.connect", &folder(&remote)).unwrap();
    let id = a.call("entries.create", &json!({"date": "2024-01-01"})).unwrap()["id"].as_str().unwrap().to_string();
    for i in 0..100 {
        edit(&a, &id, |d| {
            doc::append_blocks(d, &[Block::Para(format!("line {i}"))], "t").unwrap();
        });
        a.run_sync().unwrap();
    }
    let files = walk(&remote);
    let logs = files.iter().filter(|f| f.contains("/log/")).count();
    let snaps = files.iter().filter(|f| f.contains("/snap/")).count();
    assert!(logs < 60, "old logs were garbage-collected ({logs} left)");
    assert_eq!(snaps, 1);

    let b = core(tmp.path(), "b");
    b.call("sync.connect", &folder(&remote)).unwrap();
    b.run_sync().unwrap();
    let t = text_of(&b, &id);
    assert!(t.contains("line 0") && t.contains("line 99"), "bootstrapped from snapshot + tail logs");
}

#[test]
fn clone_detection_rotates_device() {
    let tmp = tempfile::tempdir().unwrap();
    let remote = tmp.path().join("remote");
    let a = core(tmp.path(), "a");
    a.call("sync.connect", &folder(&remote)).unwrap();
    a.call("entries.create", &json!({"date": "2024-01-01"})).unwrap();
    a.run_sync().unwrap();
    drop(a);
    // Restore an old backup of A's data dir, then let the original advance.
    let backup = tmp.path().join("a-backup");
    copy_dir(&tmp.path().join("a"), &backup);
    let a = core(tmp.path(), "a");
    a.call("entries.create", &json!({"date": "2024-01-02"})).unwrap();
    a.run_sync().unwrap();
    let dev_before = a.call("sync.status", &json!({})).unwrap()["device"].clone();

    let clone = Core::open(&backup, "clone", Box::new(NoEvents)).unwrap();
    clone.call("entries.create", &json!({"date": "2024-01-03"})).unwrap();
    clone.run_sync().unwrap();
    let dev_clone = clone.call("sync.status", &json!({})).unwrap()["device"].clone();
    assert_ne!(dev_before, dev_clone, "clone took a fresh device id instead of overwriting A's log");
    a.run_sync().unwrap();
    assert_eq!(list(&a).len(), 3);
    assert_eq!(list(&clone).len(), 3);
}

fn copy_dir(from: &std::path::Path, to: &std::path::Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        if e.file_type().unwrap().is_dir() {
            copy_dir(&e.path(), &to.join(e.file_name()));
        } else {
            std::fs::copy(e.path(), to.join(e.file_name())).unwrap();
        }
    }
}

#[test]
fn smart_import_dedupe_undo_and_export() {
    let tmp = tempfile::tempdir().unwrap();
    let c = core(tmp.path(), "a");

    // An existing entry that the import partially duplicates.
    let existing = c.create_entry("2023-05-01", "", &[Block::Para("今天去了公园。".into()), Block::Para("心情不错".into())]).unwrap();

    // Single GBK txt containing three dated entries.
    let txt = "2023年5月1日 星期一 晴\n今天去了公园。\n心情不错\n\n2023年5月2日 周二 跑步\n跑了5公里\n\n5月3日\n下雨了，在家看书\n";
    let (gbk, _, _) = encoding_rs::GBK.encode(txt);
    c.bin("import.add", &json!({"name": "我的日记2023.txt"}), &gbk).unwrap();

    // A zip with GBK-encoded names: markdown + its image, and a loose photo.
    let png = make_png();
    let mut zw = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default();
    zw.start_file("notes/2023-06-01 旅行.md", opts).unwrap();
    zw.write_all("# 去海边\n\n**阳光**很好\n\n![](../img/sea.png)\n\n- 贝壳\n- 沙滩\n".as_bytes()).unwrap();
    zw.start_file("img/sea.png", opts).unwrap();
    zw.write_all(&png).unwrap();
    zw.start_file("photos/IMG_20230702_101010.png", opts).unwrap();
    zw.write_all(&png[..png.len()]).unwrap();
    zw.start_file("readme.pdf", opts).unwrap();
    zw.write_all(b"%PDF").unwrap();
    let zip_bytes = zw.finish().unwrap().into_inner();
    c.bin("import.add", &json!({"name": "export.zip"}), &zip_bytes).unwrap();

    let plan = c.call("import.analyze", &json!({"tzOffsetMin": 480})).unwrap();
    let items = plan["items"].as_array().unwrap();
    let by_date = |d: &str| items.iter().find(|i| i["date"] == d).cloned().unwrap_or_else(|| panic!("no item for {d}: {plan:#}"));
    assert_eq!(by_date("2023-05-01")["status"], "duplicate");
    assert_eq!(by_date("2023-05-01")["matchId"], existing.id.as_str());
    assert_eq!(by_date("2023-05-02")["title"], "跑步");
    assert_eq!(by_date("2023-05-03")["dateSource"], "heading", "year inferred from file name");
    let sea = by_date("2023-06-01");
    assert_eq!(sea["title"], "去海边");
    assert_eq!(sea["images"], 1);
    let photo = by_date("2023-07-02");
    assert_eq!(photo["images"], 1);
    assert_eq!(photo["dateSource"], "filename");
    assert!(plan["skipped"].as_array().unwrap().iter().any(|s| s.as_str().unwrap().contains("readme.pdf")));

    // Append the 05-02 entry into... nothing (new); keep defaults otherwise.
    let res = c.call("import.commit", &json!({"planId": plan["planId"], "decisions": {}})).unwrap();
    assert_eq!(res["created"], 4);
    assert_eq!(res["skipped"], 1);
    assert_eq!(list(&c).len(), 5);
    let sea_entry = list(&c).into_iter().find(|e| e["date"] == "2023-06-01").unwrap();
    let sea_text = text_of(&c, sea_entry["id"].as_str().unwrap());
    assert_eq!(sea_text, "阳光很好\n贝壳\n沙滩");
    assert!(sea_entry["cover"].is_string());

    // Search works for CJK bigrams and single characters.
    assert_eq!(c.call("entries.search", &json!({"q": "公里"})).unwrap().as_array().unwrap().len(), 1);
    assert_eq!(c.call("entries.search", &json!({"q": "雨"})).unwrap().as_array().unwrap().len(), 1);
    assert_eq!(c.call("entries.search", &json!({"q": "贝壳 沙滩"})).unwrap().as_array().unwrap().len(), 1);

    // Re-importing the same txt now detects every entry as a duplicate.
    c.bin("import.add", &json!({"name": "我的日记2023.txt"}), &gbk).unwrap();
    let again = c.call("import.analyze", &json!({})).unwrap();
    assert!(again["items"].as_array().unwrap().iter().all(|i| i["status"] == "duplicate"), "{again:#}");

    // Append mode + undo.
    c.bin("import.add", &json!({"name": "add.txt"}), "2023年5月1日\n补充一句晚上的事情，和白天完全不同的内容\n".as_bytes()).unwrap();
    let p3 = c.call("import.analyze", &json!({})).unwrap();
    let it = &p3["items"][0];
    assert_eq!(it["status"], "sameDay");
    let key = it["key"].as_str().unwrap();
    let r3 = c.call("import.commit", &json!({"planId": p3["planId"], "decisions": { key: "append" }})).unwrap();
    assert_eq!(r3["appended"], 1);
    assert!(text_of(&c, &existing.id).contains("补充一句"));
    c.call("import.undo", &json!({"id": r3["id"]})).unwrap();
    assert!(!text_of(&c, &existing.id).contains("补充一句"));
    c.call("import.undo", &json!({"id": res["id"]})).unwrap();
    assert_eq!(list(&c).len(), 1);

    // Export produces markdown + assets.
    let zip = c.bin("export.markdown", &json!({}), &[]).unwrap();
    let za = zip::ZipArchive::new(std::io::Cursor::new(zip)).unwrap();
    let names: Vec<_> = za.file_names().map(String::from).collect();
    assert!(names.iter().any(|n| n == "2023/2023-05-01.md"), "{names:?}");
}

fn make_png() -> Vec<u8> {
    // 1x1 PNG
    vec![
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
        0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0xF8, 0xCF, 0xC0, 0xF0, 0x1F, 0x00, 0x05, 0x00, 0x01, 0xFF, 0x89, 0x99, 0x3D, 0x1D, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
        0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ]
}
