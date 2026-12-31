use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex, OnceLock};

use gryt_core::links::Preview;
use gryt_core::preview_retry::{next_preview_step, Failure, Step, PREVIEW_REQUEST_TIMEOUT_MS};

type Ask = (String, String, String, u32);

fn random() -> f64 {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos());
    f64::from(nanos % 1_000_000) / 1_000_000.0
}

const CAP: usize = 256 * 1024;
const WORKERS: usize = 4;

type Held = Arc<Mutex<HashMap<String, Option<Preview>>>>;

pub struct Previews {
    held: Held,
    asked: Mutex<HashSet<String>>,
    tx: Sender<Ask>,
}

// Each server fetches its own preview, so one server's answer is never shown for another.
fn key(base: &str, url: &str) -> String {
    format!("{base} {url}")
}

pub fn cache() -> &'static Previews {
    static PREVIEWS: OnceLock<Previews> = OnceLock::new();
    PREVIEWS.get_or_init(Previews::new)
}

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
        let (tx, rx) = channel::<Ask>();
        let rx = Arc::new(Mutex::new(rx));
        for _ in 0..WORKERS {
            let (rx, into, again) = (rx.clone(), held.clone(), tx.clone());
            std::thread::spawn(move || {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("runtime");
                let timeout = std::time::Duration::from_millis(PREVIEW_REQUEST_TIMEOUT_MS as u64);
                loop {
                    let Ok((base, token, url, attempt)) = rx.lock().expect("previews").recv() else { break };
                    let endpoint = format!("{base}/api/link-preview?url={}", escape(&url));
                    let got = rt.block_on(async { tokio::time::timeout(timeout, gryt_core::http::get_with(&endpoint, CAP, Some(&token))).await });
                    let failure = match got {
                        Ok(Ok(r)) if r.status == 200 => {
                            let preview = serde_json::from_slice::<Preview>(&r.body)
                                .map_err(|e| eprintln!("preview  unreadable answer for {}: {e}", crate::log_capture::host(&url)))
                                .ok();
                            into.lock().expect("previews").insert(key(&base, &url), preview);
                            crate::wake();
                            continue;
                        }
                        Ok(Ok(r)) => {
                            let body: Option<serde_json::Value> = serde_json::from_slice(&r.body).ok();
                            let retry_after_ms = body.as_ref().and_then(|b| b.get("retryAfterMs")).and_then(serde_json::Value::as_f64);
                            Failure::Status { status: r.status, retry_after: r.retry_after, retry_after_ms }
                        }
                        Ok(Err(e)) => {
                            eprintln!("preview  {e} for {}", crate::log_capture::host(&url));
                            Failure::Network
                        }
                        Err(_) => Failure::Network,
                    };
                    match next_preview_step(&failure, attempt, random(), crate::now_ms() as f64) {
                        Step::Retry { delay_ms } => {
                            eprintln!("preview  try {} for {} failed, again in {delay_ms} ms", attempt + 1, crate::log_capture::host(&url));
                            let again = again.clone();
                            std::thread::spawn(move || {
                                std::thread::sleep(std::time::Duration::from_millis(delay_ms as u64));
                                let _ = again.send((base, token, url, attempt + 1));
                            });
                        }
                        Step::Refuse | Step::GiveUp => {
                            into.lock().expect("previews").insert(key(&base, &url), None);
                            crate::wake();
                        }
                    }
                }
            });
        }
        Self { held, asked: Mutex::new(HashSet::new()), tx }
    }

    // What's known already, so the server isn't asked.
    pub fn put(&self, base: &str, url: &str, data: Preview) {
        self.held.lock().expect("previews").insert(key(base, url), Some(data));
    }

    pub fn get(&self, base: &str, token: &str, url: &str) -> Option<Preview> {
        if let Some(slot) = self.held.lock().expect("previews").get(&key(base, url)) {
            return slot.clone();
        }
        if token.is_empty() {
            return None;
        }
        if self.asked.lock().expect("previews").insert(key(base, url)) {
            let _ = self.tx.send((base.to_string(), token.to_string(), url.to_string(), 0));
        }
        None
    }

    pub fn landed(&self) -> usize {
        self.held.lock().expect("previews").len()
    }

    pub fn refused(&self, base: &str, url: &str) -> bool {
        matches!(self.held.lock().expect("previews").get(&key(base, url)), Some(None))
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
