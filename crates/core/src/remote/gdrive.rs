//! Google Drive remote (REST v3, `drive.file` scope — the app only sees files it created).
//!
//! Drive has no real paths, so all vault files live flat inside one folder and the
//! vault-relative path is the file name ("devices/<id>/log/0000000001.bin").
//! Drive also tolerates duplicate names; sync files are immutable so a duplicate is harmless.

use super::{http_agent, http_err, Remote, RemoteEntry};
use anyhow::{anyhow, bail, Result};
use base64::Engine;
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};
use std::io::{Read, Write};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const API: &str = "https://www.googleapis.com/drive/v3";
const UPLOAD: &str = "https://www.googleapis.com/upload/drive/v3";
const TOKEN: &str = "https://oauth2.googleapis.com/token";
pub const SCOPE: &str = "https://www.googleapis.com/auth/drive.file";

pub struct GDrive {
    client_id: String,
    client_secret: String,
    refresh_token: String,
    folder_name: String,
    agent: ureq::Agent,
    token: Mutex<Option<(String, Instant)>>,
    folder_id: Mutex<Option<String>>,
    index: Mutex<Option<HashMap<String, String>>>,
}

impl GDrive {
    pub fn new(client_id: &str, client_secret: &str, refresh_token: &str, folder: &str) -> Result<Self> {
        if refresh_token.is_empty() {
            bail!("尚未完成 Google 授权");
        }
        Ok(Self {
            client_id: client_id.into(),
            client_secret: client_secret.into(),
            refresh_token: refresh_token.into(),
            folder_name: if folder.is_empty() { "DiaryVault".into() } else { folder.into() },
            agent: http_agent(),
            token: Mutex::new(None),
            folder_id: Mutex::new(None),
            index: Mutex::new(None),
        })
    }

    fn access_token(&self) -> Result<String> {
        if let Some((t, exp)) = self.token.lock().unwrap().as_ref() {
            if Instant::now() < *exp {
                return Ok(t.clone());
            }
        }
        let mut form = vec![("grant_type", "refresh_token"), ("refresh_token", self.refresh_token.as_str()), ("client_id", self.client_id.as_str())];
        if !self.client_secret.is_empty() {
            form.push(("client_secret", self.client_secret.as_str()));
        }
        let v: Value = self.agent.post(TOKEN).send_form(&form).map_err(|e| http_err(e, "Google 刷新令牌"))?.into_json()?;
        let tok = v["access_token"].as_str().ok_or_else(|| anyhow!("Google 未返回 access_token"))?.to_string();
        let ttl = v["expires_in"].as_u64().unwrap_or(3600).saturating_sub(120);
        *self.token.lock().unwrap() = Some((tok.clone(), Instant::now() + Duration::from_secs(ttl)));
        Ok(tok)
    }

    fn get_json(&self, url: &str) -> Result<Value> {
        Ok(self.agent.get(url).set("Authorization", &format!("Bearer {}", self.access_token()?)).call().map_err(|e| http_err(e, "Google Drive"))?.into_json()?)
    }

    fn folder(&self) -> Result<String> {
        if let Some(id) = self.folder_id.lock().unwrap().clone() {
            return Ok(id);
        }
        let q = format!("name='{}' and mimeType='application/vnd.google-apps.folder' and trashed=false", self.folder_name.replace('\'', "\\'"));
        let url = format!("{API}/files?q={}&fields=files(id)&spaces=drive", enc(&q));
        let v = self.get_json(&url)?;
        let id = match v["files"].as_array().and_then(|a| a.first()).and_then(|f| f["id"].as_str()) {
            Some(id) => id.to_string(),
            None => {
                let v: Value = self
                    .agent
                    .post(&format!("{API}/files?fields=id"))
                    .set("Authorization", &format!("Bearer {}", self.access_token()?))
                    .send_json(json!({"name": self.folder_name, "mimeType": "application/vnd.google-apps.folder"}))
                    .map_err(|e| http_err(e, "Google Drive 创建文件夹"))?
                    .into_json()?;
                v["id"].as_str().ok_or_else(|| anyhow!("no folder id"))?.to_string()
            }
        };
        *self.folder_id.lock().unwrap() = Some(id.clone());
        Ok(id)
    }

    fn refresh_index(&self) -> Result<HashMap<String, String>> {
        let folder = self.folder()?;
        let mut map = HashMap::new();
        let mut page: Option<String> = None;
        loop {
            let q = format!("'{folder}' in parents and trashed=false");
            let mut url = format!("{API}/files?q={}&fields=nextPageToken,files(id,name)&pageSize=1000&spaces=drive", enc(&q));
            if let Some(p) = &page {
                url.push_str(&format!("&pageToken={}", enc(p)));
            }
            let v = self.get_json(&url)?;
            for f in v["files"].as_array().into_iter().flatten() {
                if let (Some(n), Some(id)) = (f["name"].as_str(), f["id"].as_str()) {
                    map.entry(n.to_string()).or_insert_with(|| id.to_string());
                }
            }
            page = v["nextPageToken"].as_str().map(String::from);
            if page.is_none() {
                break;
            }
        }
        *self.index.lock().unwrap() = Some(map.clone());
        Ok(map)
    }

    fn lookup(&self, path: &str) -> Result<Option<String>> {
        if let Some(ix) = self.index.lock().unwrap().as_ref() {
            if let Some(id) = ix.get(path) {
                return Ok(Some(id.clone()));
            }
        }
        Ok(self.refresh_index()?.get(path).cloned())
    }
}

fn enc(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

impl Remote for GDrive {
    fn list(&self, dir: &str) -> Result<Vec<RemoteEntry>> {
        let prefix = if dir.is_empty() || dir.ends_with('/') { dir.to_string() } else { format!("{dir}/") };
        let ix = self.refresh_index()?;
        let mut dirs = BTreeSet::new();
        let mut out = Vec::new();
        for name in ix.keys() {
            if let Some(rest) = name.strip_prefix(&prefix) {
                match rest.split_once('/') {
                    Some((d, _)) => {
                        dirs.insert(d.to_string());
                    }
                    None if !rest.is_empty() => out.push(RemoteEntry { name: rest.to_string(), is_dir: false }),
                    None => {}
                }
            }
        }
        out.extend(dirs.into_iter().map(|name| RemoteEntry { name, is_dir: true }));
        Ok(out)
    }

    fn get(&self, path: &str) -> Result<Option<Vec<u8>>> {
        let Some(id) = self.lookup(path)? else { return Ok(None) };
        match self.agent.get(&format!("{API}/files/{id}?alt=media")).set("Authorization", &format!("Bearer {}", self.access_token()?)).call() {
            Ok(r) => {
                let mut buf = Vec::new();
                r.into_reader().read_to_end(&mut buf)?;
                Ok(Some(buf))
            }
            Err(ureq::Error::Status(404, _)) => {
                self.index.lock().unwrap().as_mut().map(|ix| ix.remove(path));
                Ok(None)
            }
            Err(e) => Err(http_err(e, "Google Drive 下载")),
        }
    }

    fn put(&self, path: &str, data: &[u8]) -> Result<()> {
        let auth = format!("Bearer {}", self.access_token()?);
        if let Some(id) = self.lookup(path)? {
            self.agent
                .request("PATCH", &format!("{UPLOAD}/files/{id}?uploadType=media"))
                .set("Authorization", &auth)
                .set("Content-Type", "application/octet-stream")
                .send_bytes(data)
                .map_err(|e| http_err(e, "Google Drive 更新"))?;
            return Ok(());
        }
        let boundary = format!("diary{}", crate::util::new_id());
        let meta = json!({"name": path, "parents": [self.folder()?]}).to_string();
        let mut body = Vec::with_capacity(data.len() + 512);
        write!(body, "--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{meta}\r\n--{boundary}\r\nContent-Type: application/octet-stream\r\n\r\n")?;
        body.extend_from_slice(data);
        write!(body, "\r\n--{boundary}--\r\n")?;
        let v: Value = self
            .agent
            .post(&format!("{UPLOAD}/files?uploadType=multipart&fields=id"))
            .set("Authorization", &auth)
            .set("Content-Type", &format!("multipart/related; boundary={boundary}"))
            .send_bytes(&body)
            .map_err(|e| http_err(e, "Google Drive 上传"))?
            .into_json()?;
        if let (Some(id), Some(ix)) = (v["id"].as_str(), self.index.lock().unwrap().as_mut()) {
            ix.insert(path.to_string(), id.to_string());
        }
        Ok(())
    }

    fn delete(&self, path: &str) -> Result<()> {
        let Some(id) = self.lookup(path)? else { return Ok(()) };
        match self.agent.delete(&format!("{API}/files/{id}")).set("Authorization", &format!("Bearer {}", self.access_token()?)).call() {
            Ok(_) | Err(ureq::Error::Status(404, _)) => {
                self.index.lock().unwrap().as_mut().map(|ix| ix.remove(path));
                Ok(())
            }
            Err(e) => Err(http_err(e, "Google Drive 删除")),
        }
    }
}

// ---------- OAuth (installed-app loopback flow with PKCE) ----------

pub struct AuthSession {
    pub url: String,
    listener: std::net::TcpListener,
    verifier: String,
    redirect: String,
    state: String,
}

pub fn begin_auth(client_id: &str) -> Result<AuthSession> {
    if client_id.trim().is_empty() {
        bail!("请填写 Google OAuth Client ID");
    }
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    let redirect = format!("http://127.0.0.1:{}", listener.local_addr()?.port());
    let b64u = base64::engine::general_purpose::URL_SAFE_NO_PAD;
    let verifier = b64u.encode(crate::util::random_bytes::<32>());
    let challenge = {
        use sha2::Digest;
        b64u.encode(sha2::Sha256::digest(verifier.as_bytes()))
    };
    let state = crate::util::new_id();
    let url = format!(
        "https://accounts.google.com/o/oauth2/v2/auth?client_id={}&redirect_uri={}&response_type=code&scope={}&code_challenge={challenge}&code_challenge_method=S256&access_type=offline&prompt=consent&state={state}",
        enc(client_id.trim()),
        enc(&redirect),
        enc(SCOPE)
    );
    Ok(AuthSession { url, listener, verifier, redirect, state })
}

impl AuthSession {
    /// Blocks until the browser redirects back (or 5 minutes pass); returns the refresh token.
    pub fn finish(self, client_id: &str, client_secret: &str) -> Result<String> {
        self.listener.set_nonblocking(true)?;
        let deadline = Instant::now() + Duration::from_secs(300);
        let (mut stream, _) = loop {
            match self.listener.accept() {
                Ok(s) => break s,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    if Instant::now() > deadline {
                        bail!("授权超时");
                    }
                    std::thread::sleep(Duration::from_millis(200));
                }
                Err(e) => return Err(e.into()),
            }
        };
        stream.set_nonblocking(false)?;
        stream.set_read_timeout(Some(Duration::from_secs(10)))?;
        let mut buf = [0u8; 8192];
        let n = stream.read(&mut buf)?;
        let req = String::from_utf8_lossy(&buf[..n]);
        let target = req.split_whitespace().nth(1).unwrap_or("/");
        let parsed = url::Url::parse(&format!("http://x{target}"))?;
        let q: HashMap<_, _> = parsed.query_pairs().into_owned().collect();
        let ok = q.get("state") == Some(&self.state) && q.contains_key("code");
        let page = if ok { "授权完成，可以返回日记应用了。" } else { "授权失败，请返回应用重试。" };
        let html = format!("<!doctype html><meta charset=utf-8><meta name=viewport content='width=device-width'><body style='font-family:sans-serif;padding:40px;text-align:center'><h3>{page}</h3></body>");
        let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{html}", html.len());
        if !ok {
            bail!("授权被拒绝或状态不匹配: {}", q.get("error").cloned().unwrap_or_default());
        }
        let mut form = vec![
            ("grant_type", "authorization_code"),
            ("code", q["code"].as_str()),
            ("client_id", client_id.trim()),
            ("code_verifier", self.verifier.as_str()),
            ("redirect_uri", self.redirect.as_str()),
        ];
        if !client_secret.trim().is_empty() {
            form.push(("client_secret", client_secret.trim()));
        }
        let v: Value = http_agent().post(TOKEN).send_form(&form).map_err(|e| http_err(e, "Google 换取令牌"))?.into_json()?;
        v["refresh_token"].as_str().map(String::from).ok_or_else(|| anyhow!("Google 未返回 refresh_token"))
    }
}
