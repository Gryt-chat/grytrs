//! `away_fixtures.json` is what the client's own `watchAway` reports in Gryt's
//! dev Electron, over CDP with its clock, focus, input and tick faked: 300 runs
//! of focus, blur, input and ticks at gaps either side of the one and five minutes.

use gryt_core::desktop_away::{AwayWatch, TICK_MS};
use serde_json::Value;

fn changes(v: &Value) -> Vec<bool> {
    serde_json::from_value(v.clone()).unwrap()
}

#[test]
fn away_matches_gryt() {
    let f: Value = serde_json::from_str(include_str!("away_fixtures.json")).unwrap();
    for (n, c) in f.as_array().unwrap().iter().enumerate() {
        assert_eq!(c["tickMs"].as_i64().unwrap(), TICK_MS);
        let start = &c["start"];
        let mut w = AwayWatch::new(start["now"].as_i64().unwrap(), start["focused"].as_bool().unwrap());
        assert_eq!(vec![w.away()], changes(&start["changes"]), "case {n} start");
        for (i, s) in c["steps"].as_array().unwrap().iter().enumerate() {
            let now = s["now"].as_i64().unwrap();
            let got = match s["op"].as_str().unwrap() {
                "focus" => w.focus_changed(true, now),
                "blur" => w.focus_changed(false, now),
                "input" => w.input(now),
                _ => w.tick(now),
            };
            assert_eq!(got.into_iter().collect::<Vec<_>>(), changes(&s["changes"]), "case {n} step {i}");
        }
    }
}
