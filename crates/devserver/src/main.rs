//! Development host: exposes diary-core over HTTP so the UI can run in any browser
//! (Vite proxies /api and /blob here). Same API surface as the Tauri shell.
//!
//!   cargo run -p diary-devserver -- [data_dir] [port]

use diary_core::{Core, EventSink};
use serde_json::{json, Value};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;
use tiny_http::{Header, Method, Request, Response, Server};

#[derive(Default)]
struct Queue {
    seq: u64,
    items: Vec<(u64, String, Value)>,
}

struct Events(Arc<(Mutex<Queue>, Condvar)>);

impl EventSink for Events {
    fn emit(&self, event: &str, payload: Value) {
        let (m, cv) = &*self.0;
        let mut q = m.lock().unwrap();
        q.seq += 1;
        let s = q.seq;
        q.items.push((s, event.to_string(), payload));
        if q.items.len() > 500 {
            q.items.drain(..100);
        }
        cv.notify_all();
    }
}

fn header(k: &str, v: &str) -> Header {
    Header::from_bytes(k.as_bytes(), v.as_bytes()).unwrap()
}

fn json_resp(v: Value) -> Response<std::io::Cursor<Vec<u8>>> {
    Response::from_data(v.to_string().into_bytes()).with_header(header("Content-Type", "application/json; charset=utf-8"))
}

fn query(url: &str) -> Vec<(String, String)> {
    url.split_once('?').map(|(_, q)| url_decode_pairs(q)).unwrap_or_default()
}

fn url_decode_pairs(q: &str) -> Vec<(String, String)> {
    q.split('&')
        .filter_map(|kv| {
            let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
            Some((pct(k), pct(v)))
        })
        .collect()
}

fn pct(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' if i + 2 < b.len() => {
                let h = u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("00"), 16).unwrap_or(b'?');
                out.push(h);
                i += 3;
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn handle(core: &Arc<Core>, events: &Arc<(Mutex<Queue>, Condvar)>, mut req: Request) {
    let url = req.url().to_string();
    let path = url.split('?').next().unwrap_or("").to_string();
    let mut body = Vec::new();
    let _ = req.as_reader().read_to_end(&mut body);
    let resp = match (req.method(), path.as_str()) {
        (Method::Post, "/api/call") => {
            let v: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
            let method = v["method"].as_str().unwrap_or("");
            match core.call(method, &v["params"]) {
                Ok(data) => json_resp(json!({ "ok": true, "data": data })),
                Err(e) => json_resp(json!({ "ok": false, "error": format!("{e:#}") })),
            }
        }
        (Method::Post, "/api/bin") => {
            let q = query(&url);
            let method = q.iter().find(|(k, _)| k == "method").map(|(_, v)| v.clone()).unwrap_or_default();
            let params: Value = q.iter().find(|(k, _)| k == "params").and_then(|(_, v)| serde_json::from_str(v).ok()).unwrap_or(json!({}));
            match core.bin(&method, &params, &body) {
                Ok(bytes) => Response::from_data(bytes).with_header(header("Content-Type", "application/octet-stream")),
                Err(e) => Response::from_data(format!("{e:#}").into_bytes()).with_status_code(500),
            }
        }
        (Method::Post, "/api/sync-run") => json_resp(json!(core.run_sync())),
        (Method::Post, "/api/gdrive-auth") => {
            let v: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
            let (cid, secret) = (v["clientId"].as_str().unwrap_or("").to_string(), v["clientSecret"].as_str().unwrap_or("").to_string());
            match diary_core::remote::gdrive::begin_auth(&cid) {
                Ok(session) => {
                    let url = session.url.clone();
                    let ev = Events(events.clone());
                    std::thread::spawn(move || {
                        let r = session.finish(&cid, &secret);
                        ev.emit("gdrive-auth", match r {
                            Ok(t) => json!({ "ok": true, "refreshToken": t }),
                            Err(e) => json!({ "ok": false, "error": format!("{e:#}") }),
                        });
                    });
                    json_resp(json!({ "ok": true, "data": url }))
                }
                Err(e) => json_resp(json!({ "ok": false, "error": format!("{e:#}") })),
            }
        }
        (Method::Get, "/api/events") => {
            let since: u64 = query(&url).iter().find(|(k, _)| k == "since").and_then(|(_, v)| v.parse().ok()).unwrap_or(0);
            let (m, cv) = &**events;
            let q = m.lock().unwrap();
            let (q, _) = cv.wait_timeout_while(q, Duration::from_secs(25), |q| q.seq <= since).unwrap();
            let items: Vec<Value> = q.items.iter().filter(|(s, _, _)| *s > since).map(|(s, e, p)| json!({ "seq": s, "event": e, "payload": p })).collect();
            json_resp(json!({ "seq": q.seq, "events": items }))
        }
        (Method::Get, p) if p.starts_with("/blob/") => {
            let hash = &p[6..];
            match core.read_blob(hash) {
                Some((bytes, mime)) => Response::from_data(bytes).with_header(header("Content-Type", &mime)).with_header(header("Cache-Control", "public, max-age=31536000, immutable")),
                None => Response::from_data(b"not found".to_vec()).with_status_code(404),
            }
        }
        _ => Response::from_data(b"not found".to_vec()).with_status_code(404),
    };
    let _ = req.respond(resp);
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let dir = args.get(1).cloned().unwrap_or_else(|| ".devdata".into());
    let port = args.get(2).cloned().unwrap_or_else(|| "8787".into());
    let events = Arc::new((Mutex::new(Queue::default()), Condvar::new()));
    let core = Core::open(std::path::Path::new(&dir), "Dev Browser", Box::new(Events(events.clone())))?;
    core.spawn_sync_worker();
    let server = Arc::new(Server::http(format!("127.0.0.1:{port}")).map_err(|e| anyhow::anyhow!("{e}"))?);
    eprintln!("diary devserver on http://127.0.0.1:{port}  data={dir}");
    let mut threads = Vec::new();
    for _ in 0..8 {
        let (server, core, events) = (server.clone(), core.clone(), events.clone());
        threads.push(std::thread::spawn(move || {
            while let Ok(req) = server.recv() {
                handle(&core, &events, req);
            }
        }));
    }
    for t in threads {
        let _ = t.join();
    }
    Ok(())
}
