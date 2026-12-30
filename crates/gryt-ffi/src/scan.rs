use gryt_core::lang::tr;
use gryt_core::pairing::qr_from_link;
use gryt_core::pairing_crypto::{parse_qr, QrRefusal};
use gryt_core::seed::words_to_seed;
use serde_json::{json, Value};

pub fn judge(command: &Value) -> Value {
    let text = command.get("text").and_then(Value::as_str).unwrap_or_default();
    let want = if command.get("want").and_then(Value::as_str) == Some("words") { "words" } else { "link" };
    let refused = match want {
        "words" => words_to_seed(text).err().map(|_| tr("That isn't a Gryt recovery code.")),
        _ => match parse_qr(&qr_from_link(text)) {
            Ok(_) => None,
            Err(QrRefusal::NewerVersion) => Some(tr("This code comes from a newer version of Gryt. Update this app to link that device.")),
            Err(_) => Some(tr("That isn't a Gryt link code.")),
        },
    };
    json!({ "type": "scanned", "want": want, "ok": refused.is_none(), "text": refused })
}

#[cfg(test)]
mod tests {
    use super::*;
    use gryt_core::pairing::link_url;
    use gryt_core::pairing_crypto::{format_qr, Qr, KEY_BYTES, SESSION_ID_BYTES};

    #[test]
    fn link_codes_pass_and_other_codes_say_why() {
        let qr = format_qr(&Qr { session_id: vec![7; SESSION_ID_BYTES], public_key: vec![9; KEY_BYTES], relay_origin: None }).unwrap();
        for text in [qr.clone(), link_url(&qr)] {
            assert_eq!(judge(&json!({ "text": text })), json!({ "type": "scanned", "want": "link", "ok": true, "text": null }));
        }
        let other = judge(&json!({ "text": "https://example.com" }));
        assert_eq!((other["ok"].as_bool(), other["text"].as_str()), (Some(false), Some("That isn't a Gryt link code.")));
        let newer = judge(&json!({ "text": "*GRYT*999*a*b" }));
        assert!(newer["text"].as_str().unwrap().contains("newer version"));
    }

    #[test]
    fn words_pass_only_when_they_make_a_seed_and_never_come_back() {
        let words = gryt_core::seed::seed_to_words(&core::array::from_fn::<u8, 32, _>(|i| i as u8)).unwrap();
        let ok = judge(&json!({ "want": "words", "text": words }));
        assert_eq!(ok, json!({ "type": "scanned", "want": "words", "ok": true, "text": null }));
        assert_eq!(judge(&json!({ "want": "words", "text": "owl owl" }))["ok"], false);
    }
}
