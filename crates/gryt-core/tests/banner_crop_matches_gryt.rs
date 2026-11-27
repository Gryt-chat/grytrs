//! `banner_crop_fixtures.json` is what the client's own `bannerCrop.ts` gives in
//! Gryt's dev Electron, over CDP: `isStillPicture` on real `File`s with WebP headers.

use gryt_core::banner_crop::is_still_picture;
use serde_json::Value;

#[test]
fn still_pictures_match_gryt() {
    let f: Value = serde_json::from_str(include_str!("banner_crop_fixtures.json")).unwrap();
    for s in f["stills"].as_array().unwrap() {
        let bytes: Vec<u8> = serde_json::from_value(s["bytes"].clone()).unwrap();
        let head = &bytes[..bytes.len().min(21)];
        let ty = s["type"].as_str().unwrap();
        assert_eq!(is_still_picture(ty, head), s["still"].as_bool().unwrap(), "{ty} {bytes:?}");
    }
}
