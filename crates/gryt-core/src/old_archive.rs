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

// Its `mls` table's device row for one server (scope, and hex of the iv and ciphertext), down to the leaf's private key.
pub fn open_mls_device(key: &[u8; 32], [scope, iv, ct]: &[String; 3]) -> Option<[u8; 32]> {
    let nonce: [u8; 12] = unhex(iv)?.try_into().ok()?;
    let aad = format!("gryt-archive-v1:mls:{}", json!([scope, "device", ""]));
    let plain = Aes256Gcm::new(key.into()).decrypt(&nonce.into(), Payload { msg: &unhex(ct)?, aad: aad.as_bytes() }).ok()?;
    let record: Value = serde_json::from_slice(&plain).ok()?;
    crate::server_pins::base64url_decode(record["signKey"]["$bytes"].as_str()?)?.try_into().ok()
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
    fn the_old_apps_device_key_opens_only_under_its_own_server() {
        let aad = format!("gryt-archive-v1:mls:{}", json!(["a.example", "device", ""]));
        let record = json!({ "deviceId": "d1", "signKey": { "$bytes": crate::identity::b64url(&[5; 32]) } });
        let ct = Aes256Gcm::new(&KEY.into()).encrypt(&NONCE.into(), Payload { msg: record.to_string().as_bytes(), aad: aad.as_bytes() }).unwrap();
        let row = |scope: &str| [scope.to_string(), hex(&NONCE), hex(&ct)];
        assert_eq!(open_mls_device(&KEY, &row("a.example")), Some([5; 32]));
        assert_eq!(open_mls_device(&KEY, &row("b.example")), None);
        assert_eq!(open_mls_device(&[8; 32], &row("a.example")), None);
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
