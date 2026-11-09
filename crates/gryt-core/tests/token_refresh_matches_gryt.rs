//! `token_refresh_fixtures.jsonl` is what the client's own
//! `tokenRefreshSchedule.ts` and `getTokenExpiryTime` give, the second with
//! the real `jwt-decode` under it, run under bun.

use gryt_core::js::{number_to_string, string_to_number};
use gryt_core::token_refresh::{host_offset_ms, refresh_delay_ms, token_expiry_ms};
use serde_json::Value;

#[test]
fn token_refresh_matches_gryt() {
    let mut counts = [0; 3];
    for line in include_str!("token_refresh_fixtures.jsonl").lines().filter(|l| !l.trim().is_empty()) {
        let f: Value = serde_json::from_str(line).unwrap();
        match f["kind"].as_str().unwrap() {
            "expiry" => {
                let got = token_expiry_ms(f["t"].as_str().unwrap()).map(number_to_string);
                assert_eq!(got.as_deref(), f["out"].as_str(), "{}", f["t"]);
                counts[0] += 1;
            }
            "offset" => {
                let got = host_offset_ms(f["h"].as_str().unwrap(), f["spread"].as_f64().unwrap());
                assert_eq!(got, f["out"].as_f64().unwrap(), "{line}");
                counts[1] += 1;
            }
            "delay" => {
                let exp = f["exp"].as_str().map(string_to_number);
                let got = refresh_delay_ms(f["h"].as_str().unwrap(), exp, f["now"].as_f64().unwrap());
                assert_eq!(number_to_string(got), f["out"].as_str().unwrap(), "{line}");
                counts[2] += 1;
            }
            other => panic!("unknown row {other}"),
        }
    }
    assert_eq!(counts, [14, 15, 40]);
}
