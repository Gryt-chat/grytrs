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
    let (shared_by, imported_from, received_at) = (text("sharedBy"), text("importedFrom"), message["receivedAt"].as_i64());
    let record = Record { scope: scope.clone(), conversation_id: conversation_id.clone(), message_id: message_id.clone(), sent_at, message };
    // A linked device's record leaves these two out, and without them somebody else's copy would pass for your own message.
    let mut archived = Archived { shared_by, imported_from, ..from_record(&record)? };
    // A shared copy's time is only what its sender said, so it goes no later than when it came, as Archive::apply does.
    if archived.shared_by.is_some()
        && let Some(at) = received_at
    {
        archived.sent_at = archived.sent_at.min(at);
    }
    Some(archived)
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: [u8; 32] = [7; 32];
    const NONCE: [u8; 12] = [9; 12];

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02X}")).collect()
    }

    fn row(sent_at: i64, body: Value) -> Row {
        let aad = format!("gryt-archive-v1:message:{}", json!(["a.example", "dm_1", "m1", sent_at]));
        let ct = Aes256Gcm::new(&KEY.into()).encrypt(&NONCE.into(), Payload { msg: body.to_string().as_bytes(), aad: aad.as_bytes() }).unwrap();
        ["a.example".into(), "dm_1".into(), "m1".into(), sent_at.to_string(), hex(&NONCE), hex(&ct)]
    }

    #[test]
    fn a_shared_copy_goes_no_later_than_when_it_came_and_your_own_keeps_its_time() {
        let shared = json!({ "senderId": "u2", "text": "hi", "attachments": {}, "sharedBy": "u2", "receivedAt": 500 });
        assert_eq!(open_row(&KEY, &row(9_000, shared.clone())).unwrap().sent_at, 500);
        assert_eq!(open_row(&KEY, &row(100, shared)).unwrap().sent_at, 100);
        let own = json!({ "senderId": "u1", "text": "hi", "attachments": {}, "receivedAt": 500 });
        assert_eq!(open_row(&KEY, &row(9_000, own)).unwrap().sent_at, 9_000);
    }
}
