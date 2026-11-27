//! `dashboard.ts`: the built Vite app, served by the service that owns the data. If it was never
//! built, nothing here answers and the plain pages stay.

use std::path::{Component, Path, PathBuf};

use crate::http::HttpError;

type Headers = Vec<(&'static str, String)>;

const CSP: &str = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; font-src 'self' data:; img-src 'self' data:; connect-src 'self'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'";

pub struct Dashboard {
    root: PathBuf,
}

/// `path.resolve(dir)`.
fn resolve(dir: &str) -> PathBuf {
    let start = std::env::current_dir().unwrap_or_default();
    let mut out = PathBuf::new();
    for c in start.join(dir).components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            c => out.push(c),
        }
    }
    out
}

fn content_type(file: &Path) -> &'static str {
    let name = file.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    let ext = name.rfind('.').filter(|i| *i > 0).map_or("", |i| &name[i..]);
    match ext {
        ".html" => "text/html; charset=utf-8",
        ".js" => "text/javascript; charset=utf-8",
        ".css" => "text/css; charset=utf-8",
        ".svg" => "image/svg+xml",
        ".png" => "image/png",
        ".jpg" => "image/jpeg",
        ".webp" => "image/webp",
        ".woff2" => "font/woff2",
        ".woff" => "font/woff",
        ".json" | ".map" => "application/json; charset=utf-8",
        ".ico" => "image/x-icon",
        _ => "application/octet-stream",
    }
}

impl Dashboard {
    pub fn open(dir: &str) -> Option<Dashboard> {
        let root = resolve(dir);
        if root.join("index.html").exists() {
            eprintln!("[dashboard] Serving the built dashboard from {}", root.display());
            Some(Dashboard { root })
        } else {
            eprintln!("[dashboard] Not built — /admin serves the plain pages");
            None
        }
    }

    /// `asset`: a file by path, or none. The path is resolved and checked to be inside the root, which is the whole guard.
    pub fn asset(&self, pathname: &str) -> Result<Option<(Headers, Vec<u8>)>, HttpError> {
        let mut parts: Vec<&str> = Vec::new();
        for seg in pathname.strip_prefix("/admin/").unwrap_or(pathname).split('/') {
            match seg {
                "" | "." => {}
                ".." if parts.last().is_some_and(|p| *p != "..") => {
                    parts.pop();
                }
                s => parts.push(s),
            }
        }
        let skip = parts.iter().take_while(|p| **p == "..").count();
        let file = self.root.join(parts[skip..].join("/"));
        if file == self.root || !file.starts_with(&self.root) {
            return Ok(None);
        }
        let Ok(meta) = std::fs::metadata(&file) else { return Ok(None) };
        if !meta.is_file() {
            return Ok(None);
        }
        let body = std::fs::read(&file).map_err(|_| HttpError::internal())?;
        let cache = if file.to_string_lossy().ends_with("index.html") { "no-store" } else { "private, max-age=31536000, immutable" };
        let headers = vec![("content-type", content_type(&file).into()), ("cache-control", cache.into()), ("x-content-type-options", "nosniff".into())];
        Ok(Some((headers, body)))
    }

    /// `shell`: the page for any route the dashboard owns.
    pub fn shell(&self) -> Result<(Headers, Vec<u8>), HttpError> {
        let body = std::fs::read(self.root.join("index.html")).map_err(|_| HttpError::internal())?;
        let headers = vec![
            ("content-type", "text/html; charset=utf-8".into()),
            ("cache-control", "no-store".into()),
            ("content-security-policy", CSP.into()),
            ("referrer-policy", "no-referrer".into()),
            ("x-content-type-options", "nosniff".into()),
        ];
        Ok((headers, body))
    }
}
