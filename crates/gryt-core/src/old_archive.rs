use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::Aes256Gcm;
use serde_json::{json, Value};

use crate::dm_archive::Archived;
use crate::history_chunks::Record;
use crate::pairing_history::from_record;

// A row of the React Native app's `messages` table as text: scope, conversation, message, sent at, and hex of the iv and ciphertext.
pub type Row = [String; 6];

pub fn unhex(s: &str) -> Option<Vec<u8>> {
    if !s.is_ascii() || !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect()
}

// None when the row wasn't sealed with this key, or not for these ids.
pub fn open_row(key: &[u8; 32], [scope, conversation_id, message_id, sent_at, iv, ct]: &Row) -> Option<Archived> {
    let sent_at: i64 = sent_at.parse().ok()?;
    let nonce: [u8; 12] = unhex(iv)?.try_into().ok()?;
    let aad = format!("gryt-archive-v1:message:{}", json!([scope, conversation_id, message_id, sent_at]));
    let plain = Aes256Gcm::new(key.into()).decrypt(&nonce.into(), Payload { msg: &unhex(ct)?, aad: aad.as_bytes() }).ok()?;
    let message: Value = serde_json::from_slice(&plain).ok()?;
    let text = |k: &str| message[k].as_str().map(String::from);
    let (shared_by, imported_from) = (text("sharedBy"), text("importedFrom"));
    let record = Record { scope: scope.clone(), conversation_id: conversation_id.clone(), message_id: message_id.clone(), sent_at, message };
    // A linked device's record leaves these two out, and without them somebody else's copy would pass for your own message.
    Some(Archived { shared_by, imported_from, ..from_record(&record)? })
}
