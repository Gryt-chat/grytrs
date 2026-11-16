//! `useLinkPreview`: the server's unfurl of a link, cached across cards.
//!
//! The same shape as `images`, and for the same reason: the fetch goes through
//! `gryt_core::http` on a background thread, because GPUI's default
//! `HttpClient` refuses everything. A failure takes `linkPreviewRetry.ts`'s
//! next step, from Core's `preview_retry`.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex, OnceLock};

use gryt_core::links::Preview;
use gryt_core::preview_retry::{next_preview_step, Failure, Step, PREVIEW_REQUEST_TIMEOUT_MS};

/// The base, the token, the URL, and which try this is.
type Ask = (String, String, String, u32);

/// `Math.random()` for the jitter: a screenful of cards only needs spreading out.
fn random() -> f64 {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos());
    f64::from(nanos % 1_000_000) / 1_000_000.0
}

/// A card's worth of JSON. Generous: a description can be long and the server
/// sends the image's dimensions with it.
const CAP: usize = 256 * 1024;

type Held = Arc<Mutex<HashMap<String, Option<Preview>>>>;

pub struct Previews {
    /// None means the server refused it, so it is not asked again. A missing
    /// key means nobody has asked.
    held: Held,
    asked: Mutex<HashSet<String>>,
    tx: Sender<Ask>,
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
        let (tx, rx) = channel::<Ask>();
        let again = tx.clone();
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("runtime");
            let timeout = std::time::Duration::from_millis(PREVIEW_REQUEST_TIMEOUT_MS as u64);
            // One at a time. The server fetches the page itself, so these are
            // slow, and a message with four links would otherwise open four.
            while let Ok((base, token, url, attempt)) = rx.recv() {
                let endpoint = format!("{base}/api/link-preview?url={}", escape(&url));
                let got = rt.block_on(async { tokio::time::timeout(timeout, gryt_core::http::get_with(&endpoint, CAP, Some(&token))).await });
                let failure = match got {
                    Ok(Ok(r)) if r.status == 200 => {
                        let preview = serde_json::from_slice::<Preview>(&r.body)
                            .map_err(|e| eprintln!("preview  unreadable answer for {url}: {e}"))
                            .ok();
                        into.lock().expect("previews").insert(url, preview);
                        continue;
                    }
                    Ok(Ok(r)) => {
                        let body: Option<serde_json::Value> = serde_json::from_slice(&r.body).ok();
                        let retry_after_ms = body.as_ref().and_then(|b| b.get("retryAfterMs")).and_then(serde_json::Value::as_f64);
                        Failure::Status { status: r.status, retry_after: r.retry_after, retry_after_ms }
                    }
                    Ok(Err(e)) => {
                        eprintln!("preview  {e} for {url}");
                        Failure::Network
                    }
                    Err(_) => Failure::Network,
                };
                match next_preview_step(&failure, attempt, random(), crate::now_ms() as f64) {
                    Step::Retry { delay_ms } => {
                        eprintln!("preview  try {} for {url} failed, again in {delay_ms} ms", attempt + 1);
                        let again = again.clone();
                        std::thread::spawn(move || {
                            std::thread::sleep(std::time::Duration::from_millis(delay_ms as u64));
                            let _ = again.send((base, token, url, attempt + 1));
                        });
                    }
                    // A 4xx is the server's verdict, and a give-up stops the skeleton too.
                    Step::Refuse | Step::GiveUp => {
                        into.lock().expect("previews").insert(url, None);
                    }
                }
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
            let _ = self.tx.send((base.to_string(), token.to_string(), url.to_string(), 0));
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
