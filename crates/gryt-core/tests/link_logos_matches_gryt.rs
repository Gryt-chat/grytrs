use gryt_core::link_logos::{provider_logo, LOGOS, VIEW_BOX};
use serde_json::Value;

#[test]
fn link_logos_match_gryt() {
    let f: Value = serde_json::from_str(include_str!("link_logos_fixtures.json")).unwrap();
    assert_eq!(VIEW_BOX, f["viewBox"].as_str().unwrap());
    let want = f["logos"].as_object().unwrap();
    assert_eq!(LOGOS.len(), want.len());
    for (id, d) in LOGOS {
        assert_eq!(Some(*d), want.get(*id).and_then(Value::as_str), "{id}");
    }
    for p in f["probes"].as_array().unwrap() {
        assert_eq!(provider_logo(p[0].as_str().unwrap()), p[1].as_str(), "{}", p[0]);
    }
}
