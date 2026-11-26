//! `storage.ts`: uploads on disk at `DATA_DIR/<S3_BUCKET>/<key>`, each with a `.meta` file
//! holding its content type, as the server writes them.

use std::io::Read;
use std::path::{Component, Path, PathBuf};

pub struct Store {
    root: PathBuf,
}

impl Store {
    pub fn from_env() -> Store {
        let named = std::env::var("STORAGE_BACKEND").unwrap_or_default().trim().to_ascii_lowercase();
        if (!named.is_empty() && named != "filesystem") || !std::env::var("S3_ENDPOINT").unwrap_or_default().trim().is_empty() {
            eprintln!("S3 settings are set but ignored: uploads are read from and written to DATA_DIR.");
        }
        let bucket = std::env::var("S3_BUCKET").ok().filter(|b| !b.trim().is_empty()).unwrap_or_else(|| "gryt".into());
        Store::new(Path::new(&std::env::var("DATA_DIR").unwrap_or_else(|_| "./data".into())).join(bucket))
    }

    pub fn new(root: PathBuf) -> Store {
        Store { root }
    }

    /// Keys come from the database, but one that climbs out of the folder is still refused.
    fn path(&self, key: &str) -> Result<PathBuf, String> {
        let p = Path::new(key);
        if key.is_empty() || p.components().any(|c| !matches!(c, Component::Normal(_))) {
            return Err(format!("Bad object key: {key}"));
        }
        Ok(self.root.join(p))
    }

    /// The whole object, or an error past `cap` bytes rather than reading on.
    pub fn get(&self, key: &str, cap: usize) -> Result<Vec<u8>, String> {
        let f = std::fs::File::open(self.path(key)?).map_err(|_| format!("Object not found: {key}"))?;
        let mut b = Vec::new();
        f.take(cap as u64 + 1).read_to_end(&mut b).map_err(|e| e.to_string())?;
        if b.len() > cap {
            return Err("File is too large to process".into());
        }
        Ok(b)
    }

    /// A copy at `dest`, which must not exist yet.
    pub fn copy_to(&self, key: &str, dest: &Path) -> Result<(), String> {
        let mut from = std::fs::File::open(self.path(key)?).map_err(|_| format!("Object not found: {key}"))?;
        let mut to = std::fs::OpenOptions::new().write(true).create_new(true).open(dest).map_err(|e| e.to_string())?;
        std::io::copy(&mut from, &mut to).map(|_| ()).map_err(|e| e.to_string())
    }

    pub fn put(&self, key: &str, body: &[u8], mime: &str) -> Result<(), String> {
        let p = self.path(key)?;
        if let Some(dir) = p.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        std::fs::write(&p, body).map_err(|e| e.to_string())?;
        let mut meta = p.into_os_string();
        meta.push(".meta");
        std::fs::write(meta, serde_json::json!({ "contentType": mime }).to_string()).map_err(|e| e.to_string())
    }

    pub fn delete(&self, key: &str) -> Result<(), String> {
        let p = self.path(key)?;
        if let Err(e) = std::fs::remove_file(&p)
            && e.kind() != std::io::ErrorKind::NotFound
        {
            return Err(e.to_string());
        }
        let mut meta = p.into_os_string();
        meta.push(".meta");
        let _ = std::fs::remove_file(meta);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn refuses_keys_outside_the_folder() {
        let s = super::Store::new("/nonexistent".into());
        for k in ["../gryt.db", "/etc/passwd", "a/../../b", ""] {
            assert!(s.get(k, 10).unwrap_err().starts_with("Bad object key"), "{k}");
        }
    }
}
