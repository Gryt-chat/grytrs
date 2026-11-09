//! `useLinkPreview`: the server's unfurl of a link, cached across cards.
//!
//! The same shape as `images`, and for the same reason: the fetch goes through
//! `gryt_core::http` on a background thread, because GPUI's default
//! `HttpClient` refuses everything.
//!
//! The retry ladder in `linkPreviewRetry.ts` is not here. A 4xx is the
//! server's verdict and is remembered as a refusal, the way mobile's
//! `fetchLinkPreview` does it; a 5xx is simply not cached, so the next frame
//! that wants the card asks again.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex, OnceLock};

use gryt_core::links::Preview;

/// A card's worth of JSON. Generous: a description can be long and the server
/// sends the image's dimensions with it.
const CAP: usize = 256 * 1024;

type Held = Arc<Mutex<HashMap<String, Option<Preview>>>>;

pub struct Previews {
    /// None means the server refused it, so it is not asked again. A missing
    /// key means nobody has asked.
    held: Held,
    asked: Mutex<HashSet<String>>,
    tx: Sender<(String, String, String)>,
}

pub fn cache() -> &'static Previews {
    static PREVIEWS: OnceLock<Previews> = OnceLock::new();
    PREVIEWS.get_or_init(Previews::new)
}

/// Percent-encoding for a query value, which is all `encodeURIComponent` is
/// doing to the URL here.
fn escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

impl Previews {
    fn new() -> Self {
        let held: Held = Arc::new(Mutex::new(HashMap::new()));
        let into = held.clone();
        let (tx, rx) = channel::<(String, String, String)>();
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("runtime");
            // One at a time. The server fetches the page itself, so these are
            // slow, and a message with four links would otherwise open four.
            while let Ok((base, token, url)) = rx.recv() {
                let endpoint = format!("{base}/api/link-preview?url={}", escape(&url));
                let got = rt.block_on(gryt_core::http::get_with(&endpoint, CAP, Some(&token)));
                let preview = match got {
                    Ok(r) if r.status == 200 => match serde_json::from_slice::<Preview>(&r.body) {
                        Ok(p) => Some(p),
                        Err(e) => {
                            eprintln!("preview  unreadable answer for {url}: {e}");
                            None
                        }
                    },
                    Ok(r) if (400..500).contains(&r.status) => {
                        // The server's verdict, and it will not change.
                        None
                    }
                    Ok(r) => {
                        eprintln!("preview  {} for {url}", r.status);
                        // Worth another go, so it is not remembered.
                        into.lock().expect("previews").remove(&url);
                        continue;
                    }
                    Err(e) => {
                        eprintln!("preview  {e} for {url}");
                        into.lock().expect("previews").remove(&url);
                        continue;
                    }
                };
                into.lock().expect("previews").insert(url, preview);
            }
        });
        Self { held, asked: Mutex::new(HashSet::new()), tx }
    }

    /// The preview if it is here. The first call for a URL asks for it and
    /// answers None, so the card draws its skeleton and a later frame has the
    /// card.
    pub fn get(&self, base: &str, token: &str, url: &str) -> Option<Preview> {
        if let Some(slot) = self.held.lock().expect("previews").get(url) {
            return slot.clone();
        }
        if token.is_empty() {
            return None;
        }
        if self.asked.lock().expect("previews").insert(url.to_string()) {
            let _ = self.tx.send((base.to_string(), token.to_string(), url.to_string()));
        }
        None
    }

    /// Whether this URL has been asked about and came back with nothing, so a
    /// card can stop drawing a skeleton that will never fill.
    pub fn refused(&self, url: &str) -> bool {
        matches!(self.held.lock().expect("previews").get(url), Some(None))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_url_is_escaped_the_way_a_query_value_must_be() {
        assert_eq!(
            escape("https://gryt.chat/a b?x=1&y=2"),
            "https%3A%2F%2Fgryt.chat%2Fa%20b%3Fx%3D1%26y%3D2"
        );
        assert_eq!(escape("plain-word_1.0~x"), "plain-word_1.0~x");
    }
}
