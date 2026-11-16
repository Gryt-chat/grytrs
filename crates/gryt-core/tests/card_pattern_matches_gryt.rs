//! `card_pattern_fixtures.jsonl` is what `@gryt/ui`'s own `patternLayers`,
//! `scatter` and `seedFromId` give, written by running them under bun.

use gryt_core::card_pattern::{pattern_layers, scatter, seed_from_id, tile, Draw, Mark};
use serde_json::Value;

fn mark(name: &str) -> Mark {
    match name {
        "mono" => Mark { view_box: "0 0 24 24".into(), body: "<circle cx='12' cy='12' r='10'/>".into(), clip: None, mono: true, tint: true },
        "tone" => Mark {
            view_box: "0 0 10 10".into(),
            body: "<rect width='10' height='10' fill='#f00'/>".into(),
            clip: Some("<circle cx='5' cy='5' r='5'/>".into()),
            mono: false,
            tint: true,
        },
        _ => Mark { view_box: "0 0 8 8".into(), body: "<image href='x.png' width='8' height='8'/>".into(), clip: None, mono: false, tint: false },
    }
}

#[test]
fn patterns_match_gryt() {
    let mut counts = [0; 3];
    for line in include_str!("card_pattern_fixtures.jsonl").lines().filter(|l| !l.trim().is_empty()) {
        let f: Value = serde_json::from_str(line).unwrap();
        match f["kind"].as_str().unwrap() {
            "layers" => {
                let d = &f["d"];
                let m = f["mark"].as_str().map(mark);
                let draw = Draw {
                    ink: d["ink"].as_str().unwrap().into(),
                    alpha: d["alpha"].as_f64().unwrap(),
                    scale: d["scale"].as_f64().unwrap(),
                    rotate: d["rotate"].as_f64().unwrap(),
                    fade: d["fade"].as_str().unwrap(),
                    seed: d["seed"].as_u64().unwrap() as u32,
                    stroke: d["stroke"].as_f64(),
                    tile: f["tile"].as_str().and_then(tile),
                    mark: m.as_ref(),
                };
                let got = pattern_layers(f["id"].as_str().unwrap(), &draw, "var(--owl)", "var(--m-accent)", "var(--gryt-surface)");
                let want = &f["layers"];
                let case = format!("{} {}", f["id"], d);
                assert_eq!(got.base.as_deref(), want["base"].as_str(), "base {case}");
                assert_eq!(got.image.as_deref(), want["image"].as_str(), "image {case}");
                counts[0] += 1;
            }
            "scatter" => {
                let m = scatter(f["seed"].as_u64().unwrap() as u32, f["size"].as_f64().unwrap(), f["rotate"].as_f64().unwrap());
                assert_eq!(m.len() as u64, f["count"].as_u64().unwrap());
                for (got, want) in m.iter().zip(f["marks"].as_array().unwrap()) {
                    let w: Vec<f64> = want.as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
                    assert_eq!([got.x, got.y, got.size, got.turn], [w[0], w[1], w[2], w[3]]);
                }
                counts[1] += 1;
            }
            "seed" => {
                assert_eq!(seed_from_id(f["id"].as_str().unwrap()) as u64, f["seed"].as_u64().unwrap(), "{}", f["id"]);
                counts[2] += 1;
            }
            other => panic!("unknown row {other}"),
        }
    }
    assert_eq!(counts, [102, 3, 4]);
}
