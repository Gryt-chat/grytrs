//! `emoji_zip_fixtures.json` is what the client's own `extractImagesFromZip`
//! gives in Gryt's dev Electron over CDP: 80 zips from fflate with pictures,
//! SVGs, text, folders, `__MACOSX` copies, empty and oversized files, some cut
//! short or with a flipped bit in an entry.

use base64::Engine;
use gryt_core::emoji_files::images_from_zip;
use gryt_core::zip::Zip;
use serde_json::Value;
use sha2::{Digest, Sha256};

#[test]
fn emoji_zips_match_gryt() {
    let f: Value = serde_json::from_str(include_str!("emoji_zip_fixtures.json")).unwrap();
    let mut opened = 0;
    for (n, c) in f.as_array().unwrap().iter().enumerate() {
        let raw = base64::engine::general_purpose::STANDARD.decode(c["zip"].as_str().unwrap()).unwrap();
        let what = format!("zip {n}, {}", c["damage"]);
        let got = Zip::open(raw.into_boxed_slice()).and_then(|z| images_from_zip(&z, c["max"].as_u64().unwrap()));
        let Some(want) = c.get("images") else {
            assert!(got.is_err(), "{what}: Gryt refused it with {}", c["err"]);
            continue;
        };
        let got = got.unwrap_or_else(|e| panic!("{what}: {e}"));
        opened += 1;
        let want = want.as_array().unwrap();
        assert_eq!(got.images.len(), want.len(), "{what}");
        for (i, w) in got.images.iter().zip(want) {
            assert_eq!(i.name, w["name"].as_str().unwrap(), "{what}");
            assert_eq!(i.mime, w["type"].as_str().unwrap(), "{what}");
            assert_eq!(i.bytes.len() as u64, w["len"].as_u64().unwrap(), "{what}");
            let hex: String = Sha256::digest(&i.bytes).iter().map(|b| format!("{b:02x}")).collect();
            assert_eq!(hex, w["sha"].as_str().unwrap(), "{what}");
        }
        assert_eq!(got.skipped_non_image as u64, c["skippedNonImage"].as_u64().unwrap(), "{what}");
        assert_eq!(got.skipped_too_large as u64, c["skippedTooLarge"].as_u64().unwrap(), "{what}");
        assert_eq!(got.skipped_empty as u64, c["skippedEmpty"].as_u64().unwrap(), "{what}");
    }
    assert!(opened > 40, "{opened}");
}
