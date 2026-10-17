//! Tauri shell: hosts diary-core in-process and exposes it to the web UI.
//!   invoke("core_call", {method, params})          → JSON
//!   invoke("core_bin", bytes, {headers})           → raw bytes (Loro updates, images, exports)
//!   diary://localhost/<hash> (http://diary.localhost on Android/Windows) → image blobs
//! Core events are forwarded as Tauri events.

use diary_core::{Core, EventSink};
use serde_json::{json, Value};
use std::sync::Arc;
use tauri::ipc::{InvokeBody, Request, Response};
use tauri::{AppHandle, Emitter, Manager, State};

struct TauriEvents(AppHandle);

impl EventSink for TauriEvents {
    fn emit(&self, event: &str, payload: Value) {
        let _ = self.0.emit(event, payload);
    }
}

fn err(e: impl std::fmt::Display) -> String {
    format!("{e:#}")
}

fn pct_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[tauri::command]
async fn core_call(method: String, params: Value, core: State<'_, Arc<Core>>) -> Result<Value, String> {
    let core = core.inner().clone();
    tauri::async_runtime::spawn_blocking(move || core.call(&method, &params)).await.map_err(err)?.map_err(err)
}

#[tauri::command]
async fn core_bin(request: Request<'_>, core: State<'_, Arc<Core>>) -> Result<Response, String> {
    let h = |k: &str| request.headers().get(k).and_then(|v| v.to_str().ok()).map(pct_decode).unwrap_or_default();
    let method = h("x-method");
    let params: Value = serde_json::from_str(&h("x-params")).unwrap_or(json!({}));
    let body = match request.body() {
        InvokeBody::Raw(b) => b.clone(),
        InvokeBody::Json(_) => Vec::new(),
    };
    let core = core.inner().clone();
    let out = tauri::async_runtime::spawn_blocking(move || core.bin(&method, &params, &body)).await.map_err(err)?.map_err(err)?;
    Ok(Response::new(out))
}

#[tauri::command]
async fn sync_run(core: State<'_, Arc<Core>>) -> Result<Value, String> {
    let core = core.inner().clone();
    Ok(json!(tauri::async_runtime::spawn_blocking(move || core.run_sync()).await.map_err(err)?))
}

/// Starts the Google OAuth loopback flow; the refresh token arrives as a `gdrive-auth` event.
#[tauri::command]
fn gdrive_auth(app: AppHandle, client_id: String, client_secret: String) -> Result<String, String> {
    let session = diary_core::remote::gdrive::begin_auth(&client_id).map_err(err)?;
    let url = session.url.clone();
    std::thread::spawn(move || {
        let payload = match session.finish(&client_id, &client_secret) {
            Ok(t) => json!({ "ok": true, "refreshToken": t }),
            Err(e) => json!({ "ok": false, "error": err(e) }),
        };
        let _ = app.emit("gdrive-auth", payload);
    });
    Ok(url)
}

/// Writes the Markdown export zip somewhere the user can reach and returns its path.
#[tauri::command]
async fn export_save(app: AppHandle, core: State<'_, Arc<Core>>) -> Result<String, String> {
    let core = core.inner().clone();
    let bytes = tauri::async_runtime::spawn_blocking(move || core.bin("export.markdown", &json!({}), &[])).await.map_err(err)?.map_err(err)?;
    let (y, m, d) = diary_core::util::civil_from_days(diary_core::util::now_ms() / 86_400_000);
    let name = format!("diary-export-{y:04}{m:02}{d:02}-{}.zip", &diary_core::util::new_id()[..4]);
    let p = app.path();
    let mut candidates = Vec::new();
    if cfg!(target_os = "android") {
        candidates.push(std::path::PathBuf::from("/storage/emulated/0/Download"));
    }
    candidates.extend([p.download_dir(), p.document_dir(), p.app_data_dir()].into_iter().flatten());
    let mut last = String::new();
    for dir in candidates {
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join(&name);
        match std::fs::write(&path, &bytes) {
            Ok(_) => return Ok(path.to_string_lossy().into_owned()),
            Err(e) => last = format!("{}: {e}", path.display()),
        }
    }
    Err(format!("无法写入导出文件 {last}"))
}

fn device_name() -> String {
    match std::env::consts::OS {
        "android" => "Android 手机".into(),
        "windows" => "Windows 电脑".into(),
        "macos" => "Mac".into(),
        "ios" => "iPhone".into(),
        os => format!("{os} 设备"),
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            let core = Core::open(&dir, &device_name(), Box::new(TauriEvents(app.handle().clone())))?;
            core.spawn_sync_worker();
            core.request_sync(false);
            app.manage(core);
            Ok(())
        })
        .register_asynchronous_uri_scheme_protocol("diary", |ctx, request, responder| {
            let core = ctx.app_handle().state::<Arc<Core>>().inner().clone();
            let hash: String = request.uri().path().trim_start_matches('/').chars().filter(|c| c.is_ascii_hexdigit()).collect();
            std::thread::spawn(move || {
                let resp = match core.read_blob(&hash) {
                    Some((bytes, mime)) => tauri::http::Response::builder()
                        .header("Content-Type", mime)
                        .header("Cache-Control", "public, max-age=31536000, immutable")
                        .header("Access-Control-Allow-Origin", "*")
                        .body(bytes),
                    None => tauri::http::Response::builder().status(404).body(Vec::new()),
                };
                responder.respond(resp.expect("response"));
            });
        })
        .invoke_handler(tauri::generate_handler![core_call, core_bin, sync_run, gdrive_auth, export_save])
        .run(tauri::generate_context!())
        .expect("error while running diary app");
}
