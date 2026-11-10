//! `call_members_fixtures.jsonl` is what the client's own `callMembers.ts` gives
//! for 300 runs, in Gryt's dev Electron through a dynamic import over CDP: a few
//! `voice:call:members` in a row, some empty, then a roster with members in and out
//! of a channel, already carrying the id, or carrying something else.

use gryt_core::call_members::{apply_call_memberships, remember_call_members, CallMemberships};
use gryt_core::held_presence::Roster;
use serde_json::Value;

fn ids(v: &Value) -> Vec<String> {
    serde_json::from_value(v.clone()).unwrap()
}

fn roster(v: &Value) -> Roster {
    v.as_array().unwrap().iter().map(|e| (e[0].as_str().unwrap().to_string(), e[1].clone())).collect()
}

#[test]
fn call_members_match_gryt() {
    let mut n = 0;
    for line in include_str!("call_members_fixtures.jsonl").lines().filter(|l| !l.trim().is_empty()) {
        let f: Value = serde_json::from_str(line).unwrap();
        let mut memberships: CallMemberships = Vec::new();
        for step in f["steps"].as_array().unwrap() {
            memberships = remember_call_members(&memberships, step[0].as_str().unwrap(), &ids(&step[1]));
        }
        let want: CallMemberships = f["memberships"].as_array().unwrap().iter().map(|e| (e[0].as_str().unwrap().to_string(), ids(&e[1]))).collect();
        assert_eq!(memberships, want, "memberships, case {n}");
        assert_eq!(apply_call_memberships(&roster(&f["clients"]), &memberships), roster(&f["applied"]), "applied, case {n}");
        n += 1;
    }
    assert_eq!(n, 300);
}
