use gryt_core::dm_preview::{self, DmPreview};
use serde_json::Value;

fn unhex<const N: usize>(v: &Value) -> [u8; N] {
    let s = v.as_str().unwrap();
    std::array::from_fn(|i| u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).unwrap())
}

fn unhex_vec(v: &Value) -> Vec<u8> {
    let s = v.as_str().unwrap();
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

fn rows(kind: &str) -> Vec<Value> {
    let rows: Vec<Value> = include_str!("dm_preview_fixtures.jsonl").lines().map(|l| serde_json::from_str(l).unwrap()).filter(|r: &Value| r["kind"] == kind).collect();
    assert!(!rows.is_empty(), "no {kind} rows");
    rows
}

#[test]
fn seals_the_same_bytes() {
    for r in rows("seal") {
        let preview: DmPreview = serde_json::from_value(r["preview"].clone()).unwrap();
        let blob = dm_preview::seal_with(&unhex(&r["recipient"]), r["deviceId"].as_str().unwrap(), &preview, unhex(&r["ephemeral"]), unhex(&r["nonce"])).unwrap();
        assert_eq!(blob, r["blob"], "{r}");
    }
}

#[test]
fn opens_what_gryt_opens() {
    for r in rows("open") {
        let opened = dm_preview::open(&unhex(&r["recipientPrivate"]), r["deviceId"].as_str().unwrap(), r["blob"].as_str().unwrap());
        assert_eq!(serde_json::to_value(opened).unwrap(), r["opened"], "{}", r["label"]);
    }
}

#[test]
fn signs_and_verifies_preview_keys_the_same() {
    for r in rows("sign") {
        assert_eq!(dm_preview::sign_key(&unhex(&r["signKey"]), r["deviceId"].as_str().unwrap(), &unhex(&r["previewKey"])), r["signature"]);
    }
    for r in rows("verify") {
        let valid = dm_preview::verify_key(&unhex(&r["leaf"]), r["deviceId"].as_str().unwrap(), &unhex_vec(&r["previewKey"]), r["signature"].as_str().unwrap());
        assert_eq!(valid, r["valid"], "{}", r["label"]);
    }
}

#[test]
fn a_fresh_pair_round_trips() {
    let pair = dm_preview::generate_key_pair(&mut rand_core::OsRng);
    let preview = DmPreview { t: "Kari".into(), b: "hei".into(), o: Some("dm_1".into()), m: None };
    assert_eq!(dm_preview::open(&pair.private_key, "dev", &dm_preview::seal(&pair.public_key, "dev", &preview).unwrap()), Some(preview));
}
