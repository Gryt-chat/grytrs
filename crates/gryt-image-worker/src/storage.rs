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
        Store::new(Path::new(&std::env::var("DATA_DIR").ok().filter(|d| !d.is_empty()).unwrap_or_else(|| "./data".into())).join(bucket))
    }

    pub fn new(root: PathBuf) -> Store {
        Store { root }
    }

    fn path(&self, key: &str) -> Result<PathBuf, String> {
        let p = Path::new(key);
        if key.is_empty() || p.components().any(|c| !matches!(c, Component::Normal(_))) {
            return Err(format!("Bad object key: {key}"));
        }
        Ok(self.root.join(p))
    }

    pub fn get(&self, key: &str, cap: usize) -> Result<Vec<u8>, String> {
        let f = std::fs::File::open(self.path(key)?).map_err(|_| format!("Object not found: {key}"))?;
        let mut b = Vec::new();
        f.take(cap as u64 + 1).read_to_end(&mut b).map_err(|e| e.to_string())?;
        if b.len() > cap {
            return Err("File is too large to process".into());
        }
        Ok(b)
    }

    pub fn copy_to(&self, key: &str, dest: &Path, cap: usize) -> Result<(), String> {
        let from = std::fs::File::open(self.path(key)?).map_err(|_| format!("Object not found: {key}"))?;
        let mut to = std::fs::OpenOptions::new().write(true).create_new(true).open(dest).map_err(|e| e.to_string())?;
        let copied = std::io::copy(&mut from.take(cap as u64 + 1), &mut to).map_err(|e| e.to_string())?;
        if copied > cap as u64 {
            drop(to);
            let _ = std::fs::remove_file(dest);
            return Err("File is too large to process".into());
        }
        Ok(())
    }

    pub fn put(&self, key: &str, body: &[u8], mime: &str) -> Result<(), String> {
        let p = self.path(key)?;
        if let Some(dir) = p.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        replace(&p, body)?;
        let mut meta = p.into_os_string();
        meta.push(".meta");
        replace(Path::new(&meta), serde_json::json!({ "contentType": mime }).to_string().as_bytes())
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

// Written beside the target and renamed over it, so a symlink already there is replaced rather than followed.
fn replace(p: &Path, body: &[u8]) -> Result<(), String> {
    let mut name = [0u8; 6];
    getrandom::fill(&mut name).map_err(|e| e.to_string())?;
    let mut tmp = p.as_os_str().to_owned();
    tmp.push(format!(".{}.tmp", name.iter().map(|b| format!("{b:02x}")).collect::<String>()));
    let tmp = PathBuf::from(tmp);
    let written = std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp).and_then(|mut f| std::io::Write::write_all(&mut f, body)).and_then(|_| std::fs::rename(&tmp, p));
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written.map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_copy_stops_at_the_cap_whatever_the_job_row_says() {
        let dir = std::env::temp_dir().join(format!("gryt-copy-cap-{}", std::process::id()));
        let s = super::Store::new(dir.join("gryt"));
        s.put("uploads/v", &[7u8; 100], "video/mp4").unwrap();
        let (fits, over) = (dir.join("fits"), dir.join("over"));
        s.copy_to("uploads/v", &fits, 100).unwrap();
        assert_eq!(std::fs::metadata(&fits).unwrap().len(), 100);
        assert_eq!(s.copy_to("uploads/v", &over, 99).unwrap_err(), "File is too large to process");
        assert!(!over.exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn refuses_keys_outside_the_folder() {
        let s = super::Store::new("/nonexistent".into());
        for k in ["../gryt.db", "/etc/passwd", "a/../../b", ""] {
            assert!(s.get(k, 10).unwrap_err().starts_with("Bad object key"), "{k}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn put_replaces_symlinks_instead_of_writing_through_them() {
        let dir = std::env::temp_dir().join(format!("gryt-put-links-{}", std::process::id()));
        let (outside, s) = (dir.join("outside"), super::Store::new(dir.join("gryt")));
        std::fs::create_dir_all(dir.join("gryt/uploads")).unwrap();
        std::fs::write(&outside, "keep").unwrap();
        for link in ["gryt/uploads/a.avif", "gryt/uploads/a.avif.meta"] {
            std::os::unix::fs::symlink(&outside, dir.join(link)).unwrap();
        }
        s.put("uploads/a.avif", b"body", "image/avif").unwrap();
        assert_eq!(std::fs::read_to_string(&outside).unwrap(), "keep");
        assert_eq!(s.get("uploads/a.avif", 10).unwrap(), b"body");
        assert!(std::fs::symlink_metadata(dir.join("gryt/uploads/a.avif.meta")).unwrap().is_file());
        assert_eq!(std::fs::read_dir(dir.join("gryt/uploads")).unwrap().count(), 2);
        let _ = std::fs::remove_dir_all(dir);
    }
}
