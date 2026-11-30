use gryt_core::qr::art_of;
use serde_json::Value;

#[test]
fn qr_art_matches_gryt() {
    let mut cases = 0;
    for line in include_str!("qr_art_fixtures.jsonl").lines() {
        let c: Value = serde_json::from_str(line).unwrap();
        let size = c["size"].as_u64().unwrap() as usize;
        let bits = c["bits"].as_str().unwrap().as_bytes();
        let got = art_of(size, |x, y| bits[y * size + x] == b'1', c["logo"].as_bool().unwrap());
        let want = &c["art"];
        assert_eq!(got.size as u64, want["size"].as_u64().unwrap(), "case {cases} size");
        assert_eq!(got.dots, want["dots"].as_str().unwrap(), "case {cases} dots");
        assert_eq!(got.finders, want["finders"].as_str().unwrap(), "case {cases} finders");
        match (&got.logo, &want["logo"]) {
            (None, Value::Null) => {}
            (Some(l), w) => {
                assert_eq!((l.x, l.y, l.size), (w["x"].as_f64().unwrap(), w["y"].as_f64().unwrap(), w["size"].as_f64().unwrap()), "case {cases} logo");
            }
            _ => panic!("case {cases} logo presence"),
        }
        cases += 1;
    }
    assert_eq!(cases, 14);
}
