//! Plain folder remote — works with Syncthing, a mounted drive, or any desktop sync client.

use super::{Remote, RemoteEntry};
use anyhow::{bail, Result};
use std::path::{Component, Path, PathBuf};

pub struct FolderRemote {
    root: PathBuf,
}

impl FolderRemote {
    pub fn new(path: &str) -> Result<Self> {
        let root = PathBuf::from(path);
        if path.trim().is_empty() {
            bail!("请填写文件夹路径");
        }
        std::fs::create_dir_all(&root)?;
        Ok(Self { root })
    }

    fn resolve(&self, rel: &str) -> Result<PathBuf> {
        let p = Path::new(rel);
        if p.components().any(|c| !matches!(c, Component::Normal(_))) {
            bail!("invalid remote path {rel}");
        }
        Ok(self.root.join(p))
    }
}

impl Remote for FolderRemote {
    fn list(&self, dir: &str) -> Result<Vec<RemoteEntry>> {
        let path = if dir.is_empty() { self.root.clone() } else { self.resolve(dir.trim_end_matches('/'))? };
        let rd = match std::fs::read_dir(&path) {
            Ok(rd) => rd,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
            Err(e) => return Err(e.into()),
        };
        let mut out = Vec::new();
        for e in rd {
            let e = e?;
            let name = e.file_name().to_string_lossy().into_owned();
            if name.ends_with(".tmp") {
                continue;
            }
            out.push(RemoteEntry { name, is_dir: e.file_type()?.is_dir() });
        }
        Ok(out)
    }

    fn get(&self, path: &str) -> Result<Option<Vec<u8>>> {
        match std::fs::read(self.resolve(path)?) {
            Ok(b) => Ok(Some(b)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    fn put(&self, path: &str, data: &[u8]) -> Result<()> {
        let p = self.resolve(path)?;
        std::fs::create_dir_all(p.parent().unwrap())?;
        let tmp = p.with_extension(format!("{}.tmp", crate::util::new_id()));
        std::fs::write(&tmp, data)?;
        std::fs::rename(&tmp, &p)?;
        Ok(())
    }

    fn delete(&self, path: &str) -> Result<()> {
        match std::fs::remove_file(self.resolve(path)?) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }
}
