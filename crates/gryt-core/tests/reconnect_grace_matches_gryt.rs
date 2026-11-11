//! `reconnect_grace_fixtures.json` is what the client's own `watchReconnects` reports
//! in Gryt's dev Electron over CDP, with a fake socket and `setTimeout` faked: 300 runs
//! of drops, closes, connects, reconnects and waits either side of the 3 seconds.

use gryt_core::reconnect_grace::{ReconnectWatch, Shown, RECONNECT_GRACE_MS};
use serde_json::Value;

fn shown(v: &Value) -> Shown {
    match v[0].as_str().unwrap() {
        "reconnecting" => Shown::Reconnecting,
        "reconnected" => Shown::Reconnected { was_shown: v[1].as_bool().unwrap() },
        _ => Shown::Closed,
    }
}

#[test]
fn reconnect_grace_matches_gryt() {
    let f: Value = serde_json::from_str(include_str!("reconnect_grace_fixtures.json")).unwrap();
    assert_eq!(f["grace"].as_i64().unwrap(), RECONNECT_GRACE_MS);
    for (n, run) in f["runs"].as_array().unwrap().iter().enumerate() {
        let mut w = ReconnectWatch::new(RECONNECT_GRACE_MS);
        let (mut now, mut active) = (0i64, true);
        for (i, s) in run.as_array().unwrap().iter().enumerate() {
            let mut got = Vec::new();
            match s["op"].as_str().unwrap() {
                "drop" => {
                    active = true;
                    got.extend(w.disconnected(true, now));
                }
                "close" => {
                    active = false;
                    got.extend(w.disconnected(false, now));
                }
                "connect" => w.connected(),
                "reconnect" => got.push(w.reconnected()),
                "inactive" => active = false,
                "active" => active = true,
                _ => {
                    now += s["ms"].as_i64().unwrap();
                    got.extend(w.tick(now, active));
                }
            }
            let want: Vec<Shown> = s["out"].as_array().unwrap().iter().map(shown).collect();
            assert_eq!(got, want, "run {n} step {i}");
        }
    }
}
