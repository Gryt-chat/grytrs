//! `bento_layout::compute` against `lib/bentoLayout.ts` itself.
//!
//! The bento rule is a search over a few hundred candidate splits scored by
//! summed logarithms, and a near-tie turns on the last few bits. Hand-written
//! assertions would only say the output is plausible; this says it is the same
//! output.
//!
//! `tests/fixtures/bento.json` is written by `scripts/bento-fixture.ts`, which
//! runs the real TypeScript under Node and prints what it returns. Regenerate
//! it when `bentoLayout.ts` changes:
//!
//!   node scripts/bento-fixture.ts > crates/gryt-core/tests/fixtures/bento.json

use gryt_core::bento_layout::{compute, Item, Kind};

/// Six decimals, which is what the fixture is rounded to. Anything the two
/// disagree about is a different candidate winning, not a rounding step.
const EPS: f64 = 1e-5;

fn kind_of(s: &str) -> Kind {
    match s {
        "share" => Kind::Share,
        "cam" => Kind::Cam,
        "avatar" => Kind::Avatar,
        other => panic!("unknown kind {other}"),
    }
}

#[test]
fn every_fixture_case_lands_where_the_typescript_puts_it() {
    let raw = include_str!("fixtures/bento.json");
    let cases: serde_json::Value = serde_json::from_str(raw).expect("the fixture parses");
    let cases = cases.as_object().expect("an object of cases");
    assert!(cases.len() >= 20, "the fixture lost cases: {}", cases.len());

    for (name, case) in cases {
        let width = case["w"].as_f64().expect("w");
        let height = case["h"].as_f64().expect("h");
        let gap = case["gap"].as_f64().expect("gap");
        let items: Vec<Item> = case["items"]
            .as_array()
            .expect("items")
            .iter()
            .map(|i| Item {
                id: i["id"].as_str().expect("id").to_string(),
                kind: kind_of(i["kind"].as_str().expect("kind")),
                ratio: i.get("ratio").and_then(|r| r.as_f64()),
            })
            .collect();

        let got = compute(&items, width, height, gap);
        let want = case["rects"].as_array().expect("rects");
        assert_eq!(got.len(), want.len(), "{name}: tile count");

        for (n, (g, w)) in got.iter().zip(want).enumerate() {
            assert_eq!(g.id, w["id"].as_str().expect("id"), "{name}: tile {n} order");
            for (field, mine, theirs) in [
                ("x", g.x, w["x"].as_f64().expect("x")),
                ("y", g.y, w["y"].as_f64().expect("y")),
                ("width", g.width, w["width"].as_f64().expect("width")),
                ("height", g.height, w["height"].as_f64().expect("height")),
            ] {
                assert!(
                    (mine - theirs).abs() < EPS,
                    "{name}: tile {n} ({}) {field} is {mine}, the real one says {theirs}",
                    g.id
                );
            }
        }
    }
}
