//! `claim_outcome_fixtures.json` is what the client's own `identityClaimOutcome.ts`
//! and `memberKeyWording.ts` give in Gryt's dev Electron over CDP: every outcome
//! shape, 200 runs of expect and take, and 200 pins with `Date.now` pinned.
//! The pins were dated in Europe/Oslo, so the test works out its offset.

use gryt_core::claim_outcome::{claim_outcome_toast, guest_is_gone, ClaimWaits, Tone, CLAIM_OUTCOME_WAIT_MS};
use gryt_core::key_wording::{describe_change, describe_pin};
use serde_json::Value;

/// The last Sunday of a month at 01:00 UTC, where EU summer time starts and ends.
fn switch(year: i64, month: u32) -> i64 {
    let last = days_to_month(year, month + 1) - 1;
    let weekday = (last + 4).rem_euclid(7);
    (last - weekday) * 86_400_000 + 3_600_000
}

/// Days from 1970 to the first of a month, `month` 13 being the next January.
fn days_to_month(year: i64, month: u32) -> i64 {
    let (y, m) = if month > 12 { (year + 1, month - 12) } else { (year, month) };
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * ((i64::from(m) + 9) % 12) + 2) / 5;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

fn oslo_offset(ms: i64) -> i64 {
    let year = 1970 + ms.div_euclid(31_556_952_000);
    let year = (year - 1..=year + 1).find(|y| ms < days_to_month(y + 1, 1) * 86_400_000).unwrap();
    if (switch(year, 3)..switch(year, 10)).contains(&ms) { 7_200_000 } else { 3_600_000 }
}

#[test]
fn claim_outcomes_match_gryt() {
    let f: Value = serde_json::from_str(include_str!("claim_outcome_fixtures.json")).unwrap();
    assert_eq!(f["wait"].as_i64().unwrap(), CLAIM_OUTCOME_WAIT_MS);
    for c in f["toasts"].as_array().unwrap() {
        let got = claim_outcome_toast(&c["outcome"]);
        match c["toast"].as_object() {
            None => assert_eq!(got, None, "{}", c["outcome"]),
            Some(w) => {
                let t = got.unwrap();
                let tone = match t.tone {
                    Tone::Success => "success",
                    Tone::Info => "info",
                    Tone::Error => "error",
                };
                assert_eq!(tone, w["tone"], "{}", c["outcome"]);
                assert_eq!(t.message, w["message"], "{}", c["outcome"]);
            }
        }
        assert_eq!(guest_is_gone(&c["outcome"]), c["gone"].as_bool().unwrap(), "{}", c["outcome"]);
    }
    for (n, run) in f["runs"].as_array().unwrap().iter().enumerate() {
        let mut waits = ClaimWaits::default();
        for s in run.as_array().unwrap() {
            let (host, now) = (s["host"].as_str().unwrap(), s["now"].as_i64().unwrap());
            if s["op"] == "expect" {
                waits.expect(host, now);
            } else {
                assert_eq!(waits.take(host, now), s["out"].as_bool().unwrap(), "run {n}");
            }
        }
    }
}

#[test]
fn key_wording_matches_gryt() {
    let f: Value = serde_json::from_str(include_str!("claim_outcome_fixtures.json")).unwrap();
    assert_eq!(f["tz"], "Europe/Oslo");
    for p in f["pins"].as_array().unwrap() {
        let (now, seen) = (p["now"].as_f64().unwrap(), p["firstSeenAt"].as_f64().unwrap());
        assert_eq!(describe_pin(seen, now, oslo_offset(seen as i64)), p["out"].as_str().unwrap(), "{seen} at {now}");
    }
    for c in f["changes"].as_array().unwrap() {
        assert_eq!(describe_change(c["identity"].as_bool().unwrap(), c["key"].as_bool().unwrap()), c["out"].as_str().unwrap());
    }
}
