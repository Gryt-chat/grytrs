//! `discord/assets.ts`: a message's pictures and files from Discord's CDN, downloaded into a
//! folder of their own before its row is built, and removed with it.

use std::collections::HashMap;
use std::path::PathBuf;

use serde_json::Value;

const HOSTS: [&str; 2] = ["cdn.discordapp.com", "media.discordapp.net"];

/// Only Discord's own CDN, so a crafted embed can't make the server fetch anything else.
fn is_cdn(r: &str) -> bool {
    url::Url::parse(r).is_ok_and(|u| u.scheme() == "https" && u.host_str().is_some_and(|h| HOSTS.contains(&h)))
}

/// `path.extname` of the URL's path, cut to ten characters as TS cuts it.
fn extension(key: &str) -> String {
    let path = url::Url::parse(key).map(|u| u.path().to_string()).unwrap_or_default();
    let base = path.rsplit('/').next().unwrap_or_default();
    let ext = match base.rfind('.') {
        Some(i) if i > 0 => &base[i..],
        _ => "",
    };
    crate::js::slice(ext, 10).to_string()
}

pub(crate) struct Cdn {
    dir: PathBuf,
    files: HashMap<String, Option<PathBuf>>,
}

impl Cdn {
    /// Each CDN link once, capped at `max` bytes; one that fails is remembered as missing.
    pub(crate) async fn fetch(dir: PathBuf, max: u64, refs: impl IntoIterator<Item = String>) -> Self {
        let mut files = HashMap::new();
        for r in refs {
            if !is_cdn(&r) {
                continue;
            }
            let key = r.split('?').next().unwrap_or_default().to_string();
            if files.contains_key(&key) {
                continue;
            }
            let path = dir.join(format!("{}{}", crate::db::members::random_uuid(), extension(&key)));
            let got = crate::safe_fetch::get(&r, "*/*", crate::safe_fetch::Limit::Refuse(max as usize)).await;
            let saved = match got {
                Ok(reply) if (200..300).contains(&reply.status) => std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&path, &reply.body)).is_ok(),
                _ => false,
            };
            files.insert(key, saved.then_some(path));
        }
        Self { dir, files }
    }

    pub(crate) fn resolve(&self, r: &str) -> Option<(PathBuf, String)> {
        if !is_cdn(r) {
            return None;
        }
        let key = r.split('?').next().unwrap_or_default().to_string();
        self.files.get(&key)?.clone().map(|p| (p, key))
    }
}

impl Drop for Cdn {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Every link a row could store from, in a message's export shape.
pub(crate) fn refs(m: &Value) -> Vec<String> {
    let mut out = Vec::new();
    let mut put = |v: &Value| {
        if let Some(s) = v.as_str() {
            out.push(s.to_string());
        }
    };
    put(&m["author"]["avatarUrl"]);
    for list in ["attachments"] {
        for a in m[list].as_array().into_iter().flatten() {
            put(&a["url"]);
        }
    }
    for a in m["forwardedMessage"]["attachments"].as_array().into_iter().flatten() {
        put(&a["url"]);
    }
    for s in m["stickers"].as_array().into_iter().flatten() {
        put(&s["sourceUrl"]);
    }
    for e in m["embeds"].as_array().into_iter().flatten() {
        put(&e["author"]["iconUrl"]);
        put(&e["image"]["url"]);
        put(&e["images"][0]["url"]);
        put(&e["thumbnail"]["url"]);
        put(&e["footer"]["iconUrl"]);
    }
    for r in m["reactions"].as_array().into_iter().flatten() {
        put(&r["emoji"]["imageUrl"]);
    }
    for e in m["inlineEmojis"].as_array().into_iter().flatten() {
        put(&e["imageUrl"]);
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_discord_links_and_their_extensions() {
        assert!(super::is_cdn("https://cdn.discordapp.com/a/b.png?x=1") && !super::is_cdn("http://cdn.discordapp.com/a.png") && !super::is_cdn("https://evil.example/a.png"));
        assert_eq!(super::extension("https://cdn.discordapp.com/attachments/1/2/photo.JPEG"), ".JPEG");
        assert_eq!(super::extension("https://cdn.discordapp.com/attachments/1/2/.hidden"), "");
        assert_eq!(super::extension("https://cdn.discordapp.com/x/a.verylongextension"), ".verylonge");
    }
}
