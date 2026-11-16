//! `zip_fixtures.json` comes from Gryt's dev Electron over CDP. 120 deflate
//! streams from Chrome's `CompressionStream` and fflate at levels 0 to 9, some
//! flipped, cut, zeroed or with junk after them, as Chrome's
//! `DecompressionStream` reads them. And 90 zips from fflate's `zipSync`, some
//! damaged, as the client's own `zipReader.ts` opens and reads them.

use base64::Engine;
use gryt_core::zip::{inflate, Zip, ZipError};
use serde_json::Value;
use sha2::{Digest, Sha256};

fn bytes(v: &Value) -> Vec<u8> {
    base64::engine::general_purpose::STANDARD.decode(v.as_str().unwrap()).unwrap()
}

#[test]
fn inflate_matches_chrome() {
    let f: Value = serde_json::from_str(include_str!("zip_fixtures.json")).unwrap();
    for (n, c) in f["inflates"].as_array().unwrap().iter().enumerate() {
        let got = inflate(&bytes(&c["packed"]));
        let what = format!("case {n}, {} {}", c["how"], c["damage"]);
        match c["out"]["ok"].as_str() {
            Some(hash) => {
                let out = got.unwrap_or_else(|_| panic!("{what}: refused"));
                assert_eq!(out.len() as u64, c["out"]["len"].as_u64().unwrap(), "{what}");
                let hex: String = Sha256::digest(&out).iter().map(|b| format!("{b:02x}")).collect();
                assert_eq!(hex, hash, "{what}");
            }
            None => assert!(got.is_err(), "{what}: Chrome refused it"),
        }
    }
}

fn same_error(e: &ZipError, kind: &str, message: &str) -> bool {
    match kind {
        "RangeError" => *e == ZipError::Truncated,
        "TypeError" => *e == ZipError::Inflate,
        _ => e.to_string() == message,
    }
}

#[test]
fn a_file_reads_like_its_bytes() {
    let f: Value = serde_json::from_str(include_str!("zip_fixtures.json")).unwrap();
    let path = std::env::temp_dir().join(format!("gryt-zip-test-{}.zip", std::process::id()));
    let mut checked = 0;
    for c in f["zips"].as_array().unwrap().iter().filter(|c| c["names"].as_array().is_some_and(|n| n.len() > 1)) {
        let raw = bytes(&c["zip"]);
        std::fs::write(&path, &raw).unwrap();
        let from_file = Zip::open(Box::new(std::fs::File::open(&path).unwrap())).unwrap();
        let from_bytes = Zip::open(raw.into_boxed_slice()).unwrap();
        assert_eq!(from_file.names(), from_bytes.names());
        for name in from_bytes.names() {
            assert_eq!(from_file.read(name), from_bytes.read(name), "{name}");
        }
        checked += 1;
    }
    let _ = std::fs::remove_file(&path);
    assert!(checked > 5);
}

#[test]
fn zips_match_gryt() {
    let f: Value = serde_json::from_str(include_str!("zip_fixtures.json")).unwrap();
    for (n, c) in f["zips"].as_array().unwrap().iter().enumerate() {
        let file: Box<[u8]> = bytes(&c["zip"]).into_boxed_slice();
        let what = format!("zip {n}, {}", c["damage"]);
        let zip = match Zip::open(file) {
            Ok(z) => z,
            Err(e) => {
                assert!(same_error(&e, c["kind"].as_str().unwrap_or(""), c["err"].as_str().unwrap_or("")), "{what}: {e:?} vs {}", c["err"]);
                continue;
            }
        };
        assert!(c.get("err").is_none(), "{what}: Gryt refused it with {}", c["err"]);
        let names: Vec<String> = serde_json::from_value(c["names"].clone()).unwrap();
        assert_eq!(zip.names(), names, "{what}");
        for r in c["reads"].as_array().unwrap() {
            let name = r["name"].as_str().unwrap();
            match (zip.read(name), r["text"].as_str()) {
                (Ok(text), Some(want)) => assert_eq!(text, want, "{what}: {name}"),
                (Err(e), None) => assert!(same_error(&e, r["kind"].as_str().unwrap(), r["err"].as_str().unwrap()), "{what}: {name}: {e:?} vs {}", r["err"]),
                (got, _) => panic!("{what}: {name}: {got:?} vs {r}"),
            }
        }
    }
}
