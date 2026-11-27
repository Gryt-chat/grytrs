//! `picture_crop_fixtures.json` is what Gryt's own `pictureCrop.ts` gives, from
//! `scripts/picture-crop-fixture.ts`: 400 boxes over pictures of every size, zero included.

use gryt_core::picture_crop::{best_size, initial_box, move_box, resize_box, scale_box, Box, Corner, AVATAR};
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

fn same(got: Box, want: &Value) -> bool {
    let eq = |g: f64, w: f64| if w.is_nan() { g.is_nan() } else { g == w };
    eq(got.x, num(&want["x"])) && eq(got.y, num(&want["y"])) && eq(got.w, num(&want["w"]))
}

#[test]
fn boxes_match_gryt() {
    let f: Value = serde_json::from_str(include_str!("picture_crop_fixtures.json")).unwrap();
    assert_eq!(f["bestSize"], best_size(&AVATAR));
    assert_eq!(f["hint"], AVATAR.hint);
    assert_eq!(f["title"], AVATAR.title);
    for (n, k) in f["cases"].as_array().unwrap().iter().enumerate() {
        let (w, h, a, min) = (num(&k["W"]), num(&k["H"]), num(&k["aspect"]), num(&k["min"]));
        let b = Box { x: num(&k["b"]["x"]), y: num(&k["b"]["y"]), w: num(&k["b"]["w"]) };
        let (dx, dy, by) = (num(&k["dx"]), num(&k["dy"]), num(&k["by"]));
        let corner = match k["corner"].as_str().unwrap() {
            "nw" => Corner::Nw,
            "ne" => Corner::Ne,
            "sw" => Corner::Sw,
            _ => Corner::Se,
        };
        assert!(same(initial_box(w, h, a), &k["initial"]), "initial {n}");
        assert!(same(move_box(b, dx, dy, w, h, a), &k["moved"]), "move {n}: {:?} vs {}", move_box(b, dx, dy, w, h, a), k["moved"]);
        let r = resize_box(b, corner, dx, dy, w, h, a, min);
        assert!(same(r, &k["resized"]), "resize {n}: {r:?} vs {}", k["resized"]);
        let s = scale_box(b, by, w, h, a, min);
        assert!(same(s, &k["scaled"]), "scale {n}: {s:?} vs {}", k["scaled"]);
    }
}
