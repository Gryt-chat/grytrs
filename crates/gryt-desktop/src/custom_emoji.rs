//! Custom and server emoji: the ones a server holds itself, as images rather
//! than glyphs.
//!
//! `GET /api/emojis` answers `[{name, file_id}]` and needs no token — the
//! web client's `fetchCustomEmojis` sends none — and
//! `/api/emojis/img/:name` is the picture.
//!
//! What is not here: a custom emoji **inside a message**. `MarkdownRenderer`
//! swaps `:name:` for an `<img>` in the middle of a line, and a GPUI text run
//! takes no inline picture. A row of elements per line would do it and would
//! break wrapping at every element boundary, which `GPUI.md` records as the
//! reason the Markdown renderer is one text element per line in the first
//! place. So a custom shortcode stays as `:name:` in a message, and the
//! picker and the shortcode list are where they show.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex, OnceLock};

enum Picture {
    Asked,
    Got(String),
    Failed,
}

static PICTURES: Mutex<Option<HashMap<String, Picture>>> = Mutex::new(None);

/// `server:<name>` from the list at `base`, as a PNG data URL once it has been fetched.
pub fn data_url(base: &str, id: &str) -> Option<String> {
    let name = id.strip_prefix("server:")?;
    let url = cache().get(base).into_iter().find(|c| c.name == name)?.url;
    let mut held = PICTURES.lock().expect("emoji pictures");
    let held = held.get_or_insert_with(HashMap::new);
    match held.get(&url) {
        Some(Picture::Got(data)) => return Some(data.clone()),
        Some(_) => return None,
        None => {}
    }
    held.insert(url.clone(), Picture::Asked);
    std::thread::spawn(move || {
        let got = (|| {
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().ok()?;
            let r = rt.block_on(gryt_core::http::get(&url, 4 * 1024 * 1024)).ok()?;
            let picture = image::load_from_memory(&r.body).ok().filter(|_| (200..300).contains(&r.status))?;
            let mut png = Vec::new();
            picture.thumbnail(128, 128).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).ok()?;
            use base64::Engine as _;
            Some(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(png)))
        })();
        if got.is_none() {
            eprintln!("emoji    no picture for {url}");
        }
        PICTURES.lock().expect("emoji pictures").get_or_insert_with(HashMap::new).insert(url, got.map_or(Picture::Failed, Picture::Got));
        crate::wake();
    });
    None
}

/// A server's list is small: a few hundred names at most.
const CAP: usize = 512 * 1024;

#[derive(Debug, Clone, PartialEq)]
pub struct Custom {
    pub name: String,
    /// `getCustomEmojiUrl`.
    pub url: String,
}

type Held = Arc<Mutex<HashMap<String, Vec<Custom>>>>;

pub struct Emojis {
    held: Held,
    asked: Mutex<HashSet<String>>,
    tx: Sender<String>,
}

pub fn cache() -> &'static Emojis {
    static EMOJIS: OnceLock<Emojis> = OnceLock::new();
    EMOJIS.get_or_init(Emojis::new)
}

/// Percent-encoding for a name in a path. `EMOJI_NAME_RE` allows letters,
/// digits and underscores, so this only ever has work to do on a name from an
/// older server.
pub fn escape(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for byte in name.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

impl Emojis {
    fn new() -> Self {
        let held: Held = Arc::new(Mutex::new(HashMap::new()));
        let into = held.clone();
        let (tx, rx) = channel::<String>();
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("runtime");
            while let Ok(base) = rx.recv() {
                let url = format!("{base}/api/emojis");
                let got = rt.block_on(gryt_core::http::get(&url, CAP));
                let list = match got {
                    Ok(r) if r.status == 200 => {
                        match serde_json::from_slice::<serde_json::Value>(&r.body) {
                            Ok(serde_json::Value::Array(rows)) => rows
                                .iter()
                                .filter_map(|row| {
                                    let name = row.get("name")?.as_str()?.to_string();
                                    let url =
                                        format!("{base}/api/emojis/img/{}", escape(&name));
                                    Some(Custom { name, url })
                                })
                                .collect(),
                            _ => {
                                eprintln!("emoji    unreadable list from {url}");
                                Vec::new()
                            }
                        }
                    }
                    Ok(r) => {
                        // Keep the list we have, the way fetchCustomEmojis does.
                        eprintln!("emoji    {} for {url}", r.status);
                        continue;
                    }
                    Err(e) => {
                        eprintln!("emoji    {e} for {url}");
                        continue;
                    }
                };
                into.lock().expect("emojis").insert(base, list);
                crate::wake();
            }
        });
        Self { held, asked: Mutex::new(HashSet::new()), tx }
    }

    /// `refresh()` after a delete or a rename. Drops what is held so the next
    /// `get` asks again, rather than drawing a name that is gone.
    pub fn refresh(&self, base: &str) {
        self.held.lock().expect("emojis").remove(base);
        self.asked.lock().expect("emojis").remove(base);
    }

    /// This server's custom emoji. The first call asks and answers empty, so
    /// the picker draws what it has and a later frame has the rest.
    pub fn get(&self, base: &str) -> Vec<Custom> {
        if let Some(list) = self.held.lock().expect("emojis").get(base) {
            return list.clone();
        }
        if base.is_empty() {
            return Vec::new();
        }
        if self.asked.lock().expect("emojis").insert(base.to_string()) {
            let _ = self.tx.send(base.to_string());
        }
        Vec::new()
    }
}

/// `EMOJI_NAME_RE`, which both the server and the rename box check against.
pub fn valid_name(name: &str) -> bool {
    (2..=32).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// `filterEmojiItems` over a custom list: the name is all there is to match
/// on, since a custom emoji carries no tags or aliases.
pub fn filter<'a>(list: &'a [Custom], query: &str) -> Vec<&'a Custom> {
    if query.is_empty() {
        return list.iter().collect();
    }
    let q = query.to_lowercase();
    let mut prefix: Vec<&Custom> = Vec::new();
    let mut substring: Vec<&Custom> = Vec::new();
    for c in list {
        let name = c.name.to_lowercase();
        if name.starts_with(&q) {
            prefix.push(c);
        } else if name.contains(&q) {
            substring.push(c);
        }
    }
    prefix.extend(substring);
    prefix
}

#[cfg(test)]
mod tests {
    use super::*;

    fn custom(name: &str) -> Custom {
        Custom { name: name.into(), url: format!("http://x/api/emojis/img/{name}") }
    }

    #[test]
    fn a_name_is_escaped_for_the_path() {
        assert_eq!(escape("partyparrot"), "partyparrot");
        assert_eq!(escape("party parrot"), "party%20parrot");
        assert_eq!(escape("a/b"), "a%2Fb");
    }

    #[test]
    fn the_name_is_all_there_is_to_match_on() {
        let list = vec![custom("parrot"), custom("partyparrot"), custom("cat")];
        let hits = filter(&list, "par");
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].name, "parrot", "a prefix beats a substring");
        // And a substring still matches.
        let hits = filter(&list, "ypar");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].name, "partyparrot");
    }

    #[test]
    fn an_empty_query_is_the_whole_list() {
        let list = vec![custom("a"), custom("b")];
        assert_eq!(filter(&list, "").len(), 2);
    }
}
