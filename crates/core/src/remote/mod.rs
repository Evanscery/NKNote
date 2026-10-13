//! "Dumb storage" abstraction. The sync protocol only needs list/get/put/delete,
//! which every cloud drive, WebDAV server and plain folder can provide.

use anyhow::Result;
use serde::{Deserialize, Serialize};

pub mod fs;
pub mod gdrive;
pub mod webdav;

#[derive(Debug, Clone)]
pub struct RemoteEntry {
    pub name: String,
    pub is_dir: bool,
}

pub trait Remote: Send + Sync {
    /// Direct children of `dir` ("" = vault root). Missing dir → empty list.
    fn list(&self, dir: &str) -> Result<Vec<RemoteEntry>>;
    /// Missing file → None.
    fn get(&self, path: &str) -> Result<Option<Vec<u8>>>;
    /// Creates parent directories as needed; overwrites.
    fn put(&self, path: &str, data: &[u8]) -> Result<()>;
    /// Missing file is not an error.
    fn delete(&self, path: &str) -> Result<()>;
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum RemoteConfig {
    Folder { path: String },
    Webdav { url: String, username: String, password: String },
    Gdrive { client_id: String, client_secret: String, refresh_token: String, folder: String },
}

impl RemoteConfig {
    pub fn open(&self) -> Result<Box<dyn Remote>> {
        Ok(match self {
            RemoteConfig::Folder { path } => Box::new(fs::FolderRemote::new(path)?),
            RemoteConfig::Webdav { url, username, password } => Box::new(webdav::WebDav::new(url, username, password)?),
            RemoteConfig::Gdrive { client_id, client_secret, refresh_token, folder } => {
                Box::new(gdrive::GDrive::new(client_id, client_secret, refresh_token, folder)?)
            }
        })
    }

    /// Human label without secrets.
    pub fn label(&self) -> String {
        match self {
            RemoteConfig::Folder { path } => format!("本地文件夹 · {path}"),
            RemoteConfig::Webdav { url, username, .. } => format!("WebDAV · {username}@{}", url::Url::parse(url).ok().and_then(|u| u.host_str().map(String::from)).unwrap_or_default()),
            RemoteConfig::Gdrive { folder, .. } => format!("Google Drive · {folder}"),
        }
    }
}

pub(crate) fn http_agent() -> ureq::Agent {
    ureq::AgentBuilder::new().timeout_connect(std::time::Duration::from_secs(15)).timeout(std::time::Duration::from_secs(120)).build()
}

/// Maps ureq errors to readable messages, keeping the HTTP status visible.
pub(crate) fn http_err(e: ureq::Error, what: &str) -> anyhow::Error {
    match e {
        ureq::Error::Status(code, resp) => {
            let body: String = resp.into_string().unwrap_or_default().chars().take(300).collect();
            let hint = match code {
                401 | 403 => "（认证失败，请检查账号/密码或授权）",
                404 => "（路径不存在）",
                507 => "（网盘空间不足）",
                _ => "",
            };
            anyhow::anyhow!("{what}: HTTP {code}{hint} {body}")
        }
        ureq::Error::Transport(t) => anyhow::anyhow!("{what}: 网络错误 {t}"),
    }
}
