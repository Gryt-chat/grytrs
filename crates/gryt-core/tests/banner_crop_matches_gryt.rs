//! `banner_crop_fixtures.json` is what the client's own `bannerCrop.ts` gives in
//! Gryt's dev Electron, over CDP: 400 crops over pictures and frames of every
//! size, zero included, and `isStillPicture` on real `File`s with WebP headers.
//! NaN and the infinities are written as strings so they stay apart.

use gryt_core::banner_crop::{clamp_crop, cover_scale, initial_crop, is_still_picture, source_rect, zoom_about, Crop, BANNER_H, BANNER_W, MAX_ZOOM};
use serde_json::Value;

fn num(v: &Value) -> f64 {
    match v.as_str() {
        Some("NaN") => f64::NAN,
        Some("Infinity") => f64::INFINITY,
        Some("-Infinity") => f64::NEG_INFINITY,
        Some(s) => panic!("{s}"),
        None => v.as_f64().unwrap(),
    }
}

fn same(got: f64, want: &Value) -> bool {
    let w = num(want);
    if w.is_nan() {
        got.is_nan()
    } else {
        got == w
    }
}

fn crop(v: &Value) -> Crop {
    Crop { zoom: num(&v["zoom"]), x: num(&v["x"]), y: num(&v["y"]) }
}

fn same_crop(got: Crop, want: &Value) -> bool {
    same(got.zoom, &want["zoom"]) && same(got.x, &want["x"]) && same(got.y, &want["y"])
}

#[test]
fn banner_crops_match_gryt() {
    let f: Value = serde_json::from_str(include_str!("banner_crop_fixtures.json")).unwrap();
    assert_eq!([num(&f["box"][0]), num(&f["box"][1]), num(&f["box"][2])], [BANNER_W, BANNER_H, MAX_ZOOM]);
    for (n, k) in f["crops"].as_array().unwrap().iter().enumerate() {
        let (iw, ih, fw, fh) = (num(&k["iw"]), num(&k["ih"]), num(&k["fw"]), num(&k["fh"]));
        let c = crop(&k["c"]);
        assert!(same(cover_scale(iw, ih, fw, fh), &k["cover"]), "cover {n}");
        assert!(same_crop(clamp_crop(c, iw, ih, fw, fh), &k["clamp"]), "clamp {n}");
        assert!(same_crop(initial_crop(iw, ih, fw, fh), &k["initial"]), "initial {n}");
        let z = zoom_about(c, num(&k["nz"]), num(&k["px"]), num(&k["py"]), iw, ih, fw, fh);
        assert!(same_crop(z, &k["zoomed"]), "zoomAbout {n}: {z:?} vs {}", k["zoomed"]);
        let r = source_rect(c, iw, ih, fw, fh);
        let w = &k["rect"];
        assert!(same(r.sx, &w["sx"]) && same(r.sy, &w["sy"]) && same(r.sw, &w["sw"]) && same(r.sh, &w["sh"]), "rect {n}");
    }
}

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
