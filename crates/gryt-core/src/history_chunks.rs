//! `history-chunks.ts` from `@gryt/crypto`: the format a device link sends old messages in.
//! Records are planned into chunks, each compressed, sealed under its own key and listed in a
//! manifest that travels separately, so nothing can be swapped in. pairing-design.md section 5.

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::Aes256Gcm;
use base64::Engine as _;
use hkdf::Hkdf;
use rand_core::{OsRng, RngCore};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

pub const KEY_BYTES: usize = 32;
pub const MAX_RECORDS: usize = 1000;
/// Sealed, which is the relay's limit on one chunk.
pub const MAX_BYTES: usize = 2 * 1024 * 1024;
/// Before compression, leaving room for DEFLATE's worst case so a sealed chunk always fits.
pub const MAX_RAW_BYTES: usize = MAX_BYTES - 64 * 1024;
const LABEL: &str = "gryt-history-chunk-v1";
const ID_BYTES: usize = 16;
const NONCE_BYTES: usize = 12;
const DAY_MS: i64 = 24 * 60 * 60 * 1000;
/// `Number.MAX_SAFE_INTEGER`: times past it aren't the same number on the other side.
const MAX_SAFE: i64 = (1 << 53) - 1;

/// One archived message. `message` is the decrypted message as the archive keeps it.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    pub scope: String,
    pub conversation_id: String,
    pub message_id: String,
    pub sent_at: i64,
    pub message: Value,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Entry {
    pub id: String,
    pub scope: String,
    pub first: i64,
    pub last: i64,
    pub count: usize,
    pub bytes: usize,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Manifest {
    pub chunks: Vec<Entry>,
}

impl Manifest {
    pub fn to_json(&self) -> Value {
        json!({ "v": 1, "chunks": self.chunks })
    }
}

fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

fn unb64(text: &str) -> Option<Vec<u8>> {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(text).ok()
}

/// One spelling per value, so two entries can't name the same chunk differently.
fn canonical(text: &str, len: usize) -> bool {
    unb64(text).is_some_and(|b| b.len() == len && b64(&b) == text)
}

fn text(v: &Value) -> Option<String> {
    v.as_str().filter(|s| !s.is_empty()).map(str::to_string)
}

/// `Number.isSafeInteger(v) && v >= 0`.
fn time(v: &Value) -> Option<i64> {
    let f = v.as_f64()?;
    (f.fract() == 0.0 && (0.0..=MAX_SAFE as f64).contains(&f)).then_some(f as i64)
}

fn day(sent_at: i64) -> i64 {
    sent_at.div_euclid(DAY_MS)
}

pub fn check_record(v: &Value) -> Result<Record, String> {
    let (Some(scope), Some(conversation_id), Some(message_id)) = (text(&v["scope"]), text(&v["conversationId"]), text(&v["messageId"])) else {
        return Err("A history record needs a scope, a conversation id and a message id.".into());
    };
    let (Some(sent_at), Some(message)) = (time(&v["sentAt"]), v.get("message")) else {
        return Err("A history record needs a time and a message.".into());
    };
    Ok(Record { scope, conversation_id, message_id, sent_at, message: message.clone() })
}

fn size_of(r: &Record) -> usize {
    serde_json::to_vec(r).map_or(usize::MAX, |b| b.len()) + 1
}

/// Records into chunks, newest UTC day first across all servers, then by scope. A chunk ends at
/// 1,000 records, a new day, a new scope, or the raw size limit, whichever comes first.
pub fn plan(records: &[Record]) -> Result<Vec<Vec<Record>>, String> {
    let mut sorted = records.to_vec();
    sorted.sort_by(|a, b| {
        day(b.sent_at).cmp(&day(a.sent_at)).then_with(|| a.scope.cmp(&b.scope)).then_with(|| b.sent_at.cmp(&a.sent_at)).then_with(|| a.message_id.cmp(&b.message_id))
    });
    let (mut chunks, mut current, mut size) = (Vec::new(), Vec::<Record>::new(), 2usize);
    for record in sorted {
        let record_size = size_of(&record);
        if record_size.saturating_add(2) > MAX_RAW_BYTES {
            return Err("One history record is too big for a chunk.".into());
        }
        if let Some(head) = current.first() {
            if current.len() == MAX_RECORDS || head.scope != record.scope || day(head.sent_at) != day(record.sent_at) || size + record_size > MAX_RAW_BYTES {
                chunks.push(std::mem::take(&mut current));
                size = 2;
            }
        }
        size += record_size;
        current.push(record);
    }
    if !current.is_empty() {
        chunks.push(current);
    }
    Ok(chunks)
}

fn chunk_cipher(history_key: &[u8], id: &[u8]) -> Result<Aes256Gcm, String> {
    if history_key.len() != KEY_BYTES {
        return Err("A history key is 32 bytes.".into());
    }
    let mut key = [0u8; 32];
    Hkdf::<Sha256>::new(Some(LABEL.as_bytes()), history_key).expand(id, &mut key).map_err(|_| "hkdf")?;
    Ok(Aes256Gcm::new(&key.into()))
}

fn aad(id: &[u8], scope: &str) -> Vec<u8> {
    let mut out = Vec::new();
    for part in [LABEL.as_bytes(), id, scope.as_bytes()] {
        out.extend_from_slice(&(part.len() as u16).to_be_bytes());
        out.extend_from_slice(part);
    }
    out
}

/// A fresh key for one transfer.
pub fn new_key() -> [u8; KEY_BYTES] {
    let mut key = [0u8; KEY_BYTES];
    OsRng.fill_bytes(&mut key);
    key
}

/// Compresses and seals one chunk under a fresh id and nonce.
pub fn seal(history_key: &[u8], records: &[Record]) -> Result<(Entry, Vec<u8>), String> {
    let Some(head) = records.first() else { return Err("A history chunk holds 1 to 1000 records.".into()) };
    if records.len() > MAX_RECORDS {
        return Err("A history chunk holds 1 to 1000 records.".into());
    }
    if records.iter().any(|r| r.scope != head.scope || day(r.sent_at) != day(head.sent_at)) {
        return Err("A history chunk holds one scope and one UTC day.".into());
    }
    let raw = serde_json::to_vec(records).map_err(|e| e.to_string())?;
    if raw.len() > MAX_RAW_BYTES {
        return Err("That history chunk is too big.".into());
    }
    let (mut id, mut nonce) = ([0u8; ID_BYTES], [0u8; NONCE_BYTES]);
    OsRng.fill_bytes(&mut id);
    OsRng.fill_bytes(&mut nonce);
    let compressed = miniz_oxide::deflate::compress_to_vec(&raw, 6);
    let body = chunk_cipher(history_key, &id)?.encrypt(&nonce.into(), Payload { msg: &compressed, aad: &aad(&id, &head.scope) }).map_err(|_| "seal")?;
    let sealed = [&nonce[..], &body].concat();
    let times = records.iter().map(|r| r.sent_at);
    let entry = Entry {
        id: b64(&id),
        scope: head.scope.clone(),
        first: times.clone().min().unwrap_or(0),
        last: times.max().unwrap_or(0),
        count: records.len(),
        bytes: sealed.len(),
        sha256: b64(&Sha256::digest(&sealed)),
    };
    Ok((entry, sealed))
}

/// The records back, or an error. The hash, seal, size, scope, count and times all have to
/// match the manifest entry.
pub fn open(history_key: &[u8], entry: &Entry, sealed: &[u8]) -> Result<Vec<Record>, String> {
    if sealed.len() != entry.bytes || b64(&Sha256::digest(sealed)) != entry.sha256 {
        return Err("That history chunk isn't the one the manifest lists.".into());
    }
    let id = unb64(&entry.id).ok_or("That history chunk didn't open.")?;
    let didnt = || "That history chunk didn't open.".to_string();
    let (nonce, body) = sealed.split_at(NONCE_BYTES.min(sealed.len()));
    let nonce: [u8; NONCE_BYTES] = nonce.try_into().map_err(|_| didnt())?;
    let compressed = chunk_cipher(history_key, &id)?.decrypt(&nonce.into(), Payload { msg: body, aad: &aad(&id, &entry.scope) }).map_err(|_| didnt())?;
    // One byte of room past the limit: filling it means the chunk was too big, not truncated.
    let raw = miniz_oxide::inflate::decompress_to_vec_with_limit(&compressed, MAX_RAW_BYTES + 1).map_err(|e| {
        if matches!(e.status, miniz_oxide::inflate::TINFLStatus::HasMoreOutput) { "That history chunk is too big.".to_string() } else { didnt() }
    })?;
    if raw.len() > MAX_RAW_BYTES {
        return Err("That history chunk is too big.".into());
    }
    let parsed: Value = serde_json::from_slice(&raw).map_err(|_| "That history chunk isn't readable.")?;
    let records = parsed.as_array().ok_or("That history chunk isn't readable.")?.iter().map(check_record).collect::<Result<Vec<_>, _>>()?;
    let times = records.iter().map(|r| r.sent_at);
    if records.len() != entry.count || records.iter().any(|r| r.scope != entry.scope) || times.clone().min() != Some(entry.first) || times.max() != Some(entry.last) {
        return Err("That history chunk doesn't match its manifest entry.".into());
    }
    Ok(records)
}

pub fn parse_entry(v: &Value) -> Result<Entry, String> {
    let bad = || "A history manifest entry isn't valid.".to_string();
    let (id, scope, sha256) = (text(&v["id"]).ok_or_else(bad)?, text(&v["scope"]).ok_or_else(bad)?, text(&v["sha256"]).ok_or_else(bad)?);
    let (first, last) = (time(&v["first"]).ok_or_else(bad)?, time(&v["last"]).ok_or_else(bad)?);
    let int_in = |v: &Value, lo: i64, hi: i64| time(v).filter(|n| (lo..=hi).contains(n));
    let count = int_in(&v["count"], 1, MAX_RECORDS as i64).ok_or_else(bad)? as usize;
    let bytes = int_in(&v["bytes"], NONCE_BYTES as i64 + 1, MAX_BYTES as i64).ok_or_else(bad)? as usize;
    if first > last || !canonical(&id, ID_BYTES) || !canonical(&sha256, 32) {
        return Err(bad());
    }
    Ok(Entry { id, scope, first, last, count, bytes, sha256 })
}

/// The manifest from the pairing envelope's `history.manifest`. Ids have to be unique.
pub fn parse_manifest(v: &Value) -> Result<Manifest, String> {
    let chunks = match (v.get("v").and_then(Value::as_f64), v.get("chunks").and_then(Value::as_array)) {
        (Some(1.0), Some(chunks)) => chunks.iter().map(parse_entry).collect::<Result<Vec<_>, _>>()?,
        _ => return Err("That history manifest isn't valid.".into()),
    };
    let ids: std::collections::HashSet<&str> = chunks.iter().map(|c| c.id.as_str()).collect();
    if ids.len() != chunks.len() {
        return Err("A history manifest lists one chunk twice.".into());
    }
    Ok(Manifest { chunks })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixtures() -> Value {
        serde_json::from_str(include_str!("../tests/history_chunk_fixtures.json")).unwrap()
    }

    fn unhex(s: &str) -> Vec<u8> {
        (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
    }

    /// The records `hist.ts` planned, made the same way.
    fn records() -> Vec<Record> {
        let mut out: Vec<Record> = (0..2300i64)
            .map(|i| Record {
                scope: if i % 3 == 0 { "srv-a" } else { "srv-b" }.into(),
                conversation_id: format!("dm-{}", i % 4),
                message_id: format!("m{i:05}"),
                sent_at: 1_760_000_000_000 + (i / 1700) * DAY_MS + i * 1000,
                message: json!({ "text": format!("hi {i}"), "n": i, "nested": { "ok": i % 2 == 0 } }),
            })
            .collect();
        out.push(Record { scope: "srv-a".into(), conversation_id: "c".into(), message_id: "z".into(), sent_at: 5, message: json!("plain") });
        out
    }

    #[test]
    fn plans_the_chunks_grytss_does() {
        let got: Vec<Vec<String>> = plan(&records()).unwrap().into_iter().map(|c| c.into_iter().map(|r| r.message_id).collect()).collect();
        let want: Vec<Vec<String>> = serde_json::from_value(fixtures()["plan"].clone()).unwrap();
        assert_eq!(got, want);
    }

    #[test]
    fn opens_grytss_chunks_and_its_own() {
        let f = fixtures();
        let key = unhex(f["key"].as_str().unwrap());
        let manifest = parse_manifest(&f["manifest"]).unwrap();
        for (s, entry) in f["sealed"].as_array().unwrap().iter().zip(&manifest.chunks) {
            let sealed = unhex(s["sealed"].as_str().unwrap());
            let want: Vec<Record> = s["records"].as_array().unwrap().iter().map(|r| check_record(r).unwrap()).collect();
            assert_eq!(open(&key, entry, &sealed).unwrap(), want);
            let mut changed = sealed.clone();
            *changed.last_mut().unwrap() ^= 1;
            assert!(open(&key, entry, &changed).is_err());
            assert!(open(&[7; 32], entry, &sealed).is_err());
            let (ours, ours_sealed) = seal(&key, &want).unwrap();
            assert_eq!(open(&key, &ours, &ours_sealed).unwrap(), want);
            assert_eq!(parse_entry(&serde_json::to_value(&ours).unwrap()).unwrap(), ours);
        }
        let twice = json!({ "v": 1, "chunks": [f["manifest"]["chunks"][0], f["manifest"]["chunks"][0]] });
        assert!(parse_manifest(&twice).is_err());
        assert!(seal(&key, &[]).is_err());
    }
}
