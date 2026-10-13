//! WebDAV remote (坚果云 / Nextcloud / 群晖 / any RFC 4918 server).

use super::{http_agent, http_err, Remote, RemoteEntry};
use anyhow::{bail, Result};
use std::collections::HashSet;
use std::io::Read;
use std::sync::Mutex;

pub struct WebDav {
    base: String,
    base_path: String,
    auth: String,
    agent: ureq::Agent,
    made_dirs: Mutex<HashSet<String>>,
}

impl WebDav {
    pub fn new(url: &str, user: &str, pass: &str) -> Result<Self> {
        let mut base = url.trim().to_string();
        if !base.starts_with("http://") && !base.starts_with("https://") {
            bail!("WebDAV 地址需以 http:// 或 https:// 开头");
        }
        if !base.ends_with('/') {
            base.push('/');
        }
        let base_path = url::Url::parse(&base)?.path().to_string();
        let auth = format!("Basic {}", crate::util::b64(format!("{user}:{pass}").as_bytes()));
        Ok(Self { base, base_path, auth, agent: http_agent(), made_dirs: Mutex::new(HashSet::new()) })
    }

    fn url(&self, rel: &str) -> String {
        let enc: Vec<String> = rel.split('/').map(|s| url::form_urlencoded::byte_serialize(s.as_bytes()).collect::<String>().replace('+', "%20")).collect();
        format!("{}{}", self.base, enc.join("/"))
    }

    fn req(&self, method: &str, rel: &str) -> ureq::Request {
        self.agent.request(method, &self.url(rel)).set("Authorization", &self.auth)
    }

    fn mkcol_parents(&self, path: &str) -> Result<()> {
        let parts: Vec<&str> = path.split('/').collect();
        let mut cur = String::new();
        // Ensure the vault root itself exists too.
        let mut dirs = vec![String::new()];
        for p in &parts[..parts.len().saturating_sub(1)] {
            cur.push_str(p);
            cur.push('/');
            dirs.push(cur.clone());
        }
        for d in dirs {
            if self.made_dirs.lock().unwrap().contains(&d) {
                continue;
            }
            match self.req("MKCOL", &d).call() {
                Ok(_) => {}
                // 405: already exists; 301/302 some servers redirect to slash form.
                Err(ureq::Error::Status(405 | 301 | 302 | 409, _)) => {}
                Err(e) => return Err(http_err(e, "WebDAV 创建目录")),
            }
            self.made_dirs.lock().unwrap().insert(d);
        }
        Ok(())
    }

    /// Verifies credentials and that the base folder is reachable (creating it if needed).
    pub fn check(&self) -> Result<()> {
        self.mkcol_parents("x")?;
        self.list("")?;
        Ok(())
    }
}

impl Remote for WebDav {
    fn list(&self, dir: &str) -> Result<Vec<RemoteEntry>> {
        let rel = if dir.is_empty() || dir.ends_with('/') { dir.to_string() } else { format!("{dir}/") };
        let body = r#"<?xml version="1.0" encoding="utf-8"?><d:propfind xmlns:d="DAV:"><d:prop><d:resourcetype/></d:prop></d:propfind>"#;
        let resp = match self.req("PROPFIND", &rel).set("Depth", "1").set("Content-Type", "application/xml; charset=utf-8").send_string(body) {
            Ok(r) => r,
            Err(ureq::Error::Status(404, _)) => return Ok(vec![]),
            Err(e) => return Err(http_err(e, "WebDAV 列目录")),
        };
        let xml = resp.into_string()?;
        let self_path = format!("{}{}", self.base_path, rel);
        Ok(parse_multistatus(&xml, &self_path))
    }

    fn get(&self, path: &str) -> Result<Option<Vec<u8>>> {
        match self.req("GET", path).call() {
            Ok(r) => {
                let mut buf = Vec::new();
                r.into_reader().read_to_end(&mut buf)?;
                Ok(Some(buf))
            }
            Err(ureq::Error::Status(404, _)) => Ok(None),
            Err(e) => Err(http_err(e, "WebDAV 下载")),
        }
    }

    fn put(&self, path: &str, data: &[u8]) -> Result<()> {
        let attempt = || self.req("PUT", path).set("Content-Type", "application/octet-stream").send_bytes(data);
        match attempt() {
            Ok(_) => Ok(()),
            Err(ureq::Error::Status(409 | 404 | 403, _)) => {
                self.mkcol_parents(path)?;
                attempt().map(|_| ()).map_err(|e| http_err(e, "WebDAV 上传"))
            }
            Err(e) => Err(http_err(e, "WebDAV 上传")),
        }
    }

    fn delete(&self, path: &str) -> Result<()> {
        match self.req("DELETE", path).call() {
            Ok(_) | Err(ureq::Error::Status(404, _)) => Ok(()),
            Err(e) => Err(http_err(e, "WebDAV 删除")),
        }
    }
}

fn percent_decode(s: &str) -> String {
    url::form_urlencoded::parse(format!("x={}", s.replace('+', "%2B")).as_bytes()).next().map(|(_, v)| v.into_owned()).unwrap_or_default()
}

/// Namespace-agnostic scan of a 207 Multi-Status body.
pub(crate) fn parse_multistatus(xml: &str, self_path: &str) -> Vec<RemoteEntry> {
    let mut out = Vec::new();
    let (mut href, mut is_dir, mut in_resp) = (String::new(), false, false);
    let mut i = 0;
    let b = xml.as_bytes();
    while let Some(off) = xml[i..].find('<') {
        let start = i + off + 1;
        let Some(end_off) = xml[start..].find('>') else { break };
        let tag = &xml[start..start + end_off];
        i = start + end_off + 1;
        if tag.starts_with('?') || tag.starts_with('!') {
            continue;
        }
        let closing = tag.starts_with('/');
        let name = tag.trim_start_matches('/').split(|c: char| c.is_whitespace() || c == '/').next().unwrap_or("");
        let local = name.rsplit(':').next().unwrap_or("").to_ascii_lowercase();
        match (local.as_str(), closing) {
            ("response", false) => {
                in_resp = true;
                href.clear();
                is_dir = false;
            }
            ("response", true) => {
                if in_resp && !href.is_empty() {
                    let path = percent_decode(href.trim());
                    let path = match url::Url::parse(&path) {
                        Ok(u) => u.path().to_string(),
                        Err(_) => path,
                    };
                    let norm = |p: &str| p.trim_end_matches('/').to_string();
                    if norm(&path) != norm(self_path) {
                        if let Some(name) = path.trim_end_matches('/').rsplit('/').next() {
                            if !name.is_empty() {
                                out.push(RemoteEntry { name: name.to_string(), is_dir: is_dir || path.ends_with('/') });
                            }
                        }
                    }
                }
                in_resp = false;
            }
            ("href", false) if in_resp => {
                let text_end = xml[i..].find('<').map(|o| i + o).unwrap_or(b.len());
                href = xml[i..text_end].to_string();
            }
            ("collection", false) if in_resp => is_dir = true,
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_prefixed_and_default_ns() {
        let xml = r#"<?xml version="1.0"?><D:multistatus xmlns:D="DAV:">
<D:response><D:href>/dav/Vault/devices/</D:href><D:propstat><D:prop><D:resourcetype><D:collection/></D:resourcetype></D:prop></D:propstat></D:response>
<D:response><D:href>/dav/Vault/devices/ab%20c/</D:href><D:propstat><D:prop><D:resourcetype><D:collection/></D:resourcetype></D:prop></D:propstat></D:response>
<D:response><D:href>https://h.example/dav/Vault/devices/head.bin</D:href><D:propstat><D:prop><D:resourcetype/></D:prop></D:propstat></D:response>
</D:multistatus>"#;
        let v = parse_multistatus(xml, "/dav/Vault/devices/");
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].name, "ab c");
        assert!(v[0].is_dir);
        assert_eq!(v[1].name, "head.bin");
        assert!(!v[1].is_dir);
        let xml2 = r#"<multistatus xmlns="DAV:"><response><href>/r/x.bin</href><propstat><prop><resourcetype/></prop></propstat></response></multistatus>"#;
        let v = parse_multistatus(xml2, "/r/");
        assert_eq!(v[0].name, "x.bin");
    }
}
