//! `attachments.ts` from `@gryt/crypto`: a file the server stores and can't read. Each file has
//! its own AES-256-GCM key, bound to the conversation and to an id the sender makes up.

use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};
use serde::{Deserialize, Serialize};

use crate::identity::b64url;
use crate::server_pins::base64url_decode;

pub const SEALED_ATTACHMENT_TYPE: &str = "gryt-sealed-attachment";

/// `SealedAttachmentKey`: what a reader needs to open one file. `name` and `mime` are the
/// sender's words, unverified.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SealedAttachmentKey {
    pub id: String,
    pub key: String,
    pub iv: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
}

fn context(conversation_id: &str, id: &str) -> Vec<u8> {
    format!("{SEALED_ATTACHMENT_TYPE}/v1/{conversation_id}/{id}").into_bytes()
}

fn random<const N: usize>() -> [u8; N] {
    use rand_core::RngCore as _;
    let mut out = [0u8; N];
    rand_core::OsRng.fill_bytes(&mut out);
    out
}

/// `sealAttachment`: the bytes to upload, and the key that goes inside the message.
pub fn seal(bytes: &[u8], conversation_id: &str, name: Option<&str>, mime: Option<&str>, size: Option<(u32, u32)>) -> (Vec<u8>, SealedAttachmentKey) {
    let id = b64url(&random::<16>());
    let key = random::<32>();
    let iv = random::<12>();
    let mut buf = bytes.to_vec();
    LessSafeKey::new(UnboundKey::new(&AES_256_GCM, &key).expect("a 32-byte key"))
        .seal_in_place_append_tag(Nonce::assume_unique_for_key(iv), Aad::from(context(conversation_id, &id)), &mut buf)
        .expect("AES-GCM seals");
    let meta = SealedAttachmentKey {
        id,
        key: b64url(&key),
        iv: b64url(&iv),
        name: name.map(String::from),
        mime: mime.map(String::from),
        size: Some(bytes.len() as u64),
        width: size.map(|s| s.0),
        height: size.map(|s| s.1),
    };
    (buf, meta)
}

/// `openAttachment`. Unlike a message there's no ordinary reason for this to fail.
pub fn open(ciphertext: &[u8], conversation_id: &str, meta: &SealedAttachmentKey) -> Result<Vec<u8>, String> {
    const BROKEN: &str = "This file is damaged and can't be opened.";
    let key = base64url_decode(&meta.key).ok_or(BROKEN)?;
    let iv: [u8; 12] = base64url_decode(&meta.iv).and_then(|v| v.try_into().ok()).ok_or(BROKEN)?;
    let key = UnboundKey::new(&AES_256_GCM, &key).map_err(|_| BROKEN)?;
    let mut buf = ciphertext.to_vec();
    let plain = LessSafeKey::new(key)
        .open_in_place(Nonce::assume_unique_for_key(iv), Aad::from(context(conversation_id, &meta.id)), &mut buf)
        .map_err(|_| BROKEN)?;
    Ok(plain.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine as _;

    #[test]
    fn opens_a_file_sealed_by_gryt_crypto() {
        // From `sealAttachment` in @gryt/crypto, conversation "dm_abc".
        let ct = base64::engine::general_purpose::STANDARD.decode("IC6aH6/kqx7ny6ZK1/Yh7h4bx0cPwWNLzqWiI6TNhyNxg/T6AA==").unwrap();
        let meta: SealedAttachmentKey = serde_json::from_str(
            r#"{"id":"ldKwskUqphnuwqzyCArQlg","key":"5dcACIyY9WeAfGJg7HVPBPa-6b3JKi1kvOW2OCTH1lc","iv":"Coiu2MzKuvXAs81h","size":21,"name":"hei.txt","mime":"text/plain"}"#,
        )
        .unwrap();
        assert_eq!(open(&ct, "dm_abc", &meta).unwrap(), b"hei fra weben, en fil");
        assert!(open(&ct, "dm_other", &meta).is_err());
    }

    #[test]
    fn seals_what_it_opens_and_writes_the_web_shape() {
        let (ct, meta) = seal(b"bytes", "dm_x", Some("a.png"), Some("image/png"), Some((4, 3)));
        assert_eq!(open(&ct, "dm_x", &meta).unwrap(), b"bytes");
        let json = serde_json::to_value(&meta).unwrap();
        assert_eq!((json["size"].as_u64(), json["width"].as_u64(), json["mime"].as_str()), (Some(5), Some(4), Some("image/png")));
        assert_eq!(base64url_decode(&meta.id).unwrap().len(), 16);
    }
}
