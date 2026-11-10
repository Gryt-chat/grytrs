//! `held_presence_fixtures.jsonl` is what the client's own `heldVoicePresence.ts`
//! gives for 300 rosters, run in Gryt's dev Electron through a dynamic import
//! over CDP: members moving to new sockets, leaving on the old one, and two
//! sockets for one person. Media counts as live when `streamID` starts `live`.
//! Every map is a list of entries, so key order is checked too.

use gryt_core::held_presence::{by_roster_client_id, hold_voice_presence, keep_in_voice, resolve_self_client_id, Held, HeldPresence, Roster};
use serde_json::Value;

fn roster(v: &Value) -> Roster {
    v.as_array().unwrap().iter().map(|e| (e[0].as_str().unwrap().to_string(), e[1].clone())).collect()
}

fn held(v: &Value) -> HeldPresence {
    v.as_array()
        .unwrap()
        .iter()
        .map(|e| (e[0].as_str().unwrap().to_string(), Held { socket_id: e[1]["socketId"].as_str().unwrap().to_string(), client: e[1]["client"].clone() }))
        .collect()
}

fn numbers(v: &Value) -> Vec<(String, i64)> {
    v.as_array().unwrap().iter().map(|e| (e[0].as_str().unwrap().to_string(), e[1].as_i64().unwrap())).collect()
}

#[test]
fn held_presence_matches_gryt() {
    let live = |c: &Value| c.get("streamID").and_then(Value::as_str).is_some_and(|s| s.starts_with("live"));
    let mut n = 0;
    for line in include_str!("held_presence_fixtures.jsonl").lines().filter(|l| !l.trim().is_empty()) {
        let f: Value = serde_json::from_str(line).unwrap();
        let (clients, next) = hold_voice_presence(&roster(&f["fresh"]), &held(&f["held"]), &live);
        assert_eq!(clients, roster(&f["clients"]), "clients, case {n}");
        assert_eq!(next, held(&f["next"]), "held, case {n}");
        let me = resolve_self_client_id(&clients, f["selfSocket"].as_str(), f["selfUser"].as_str());
        assert_eq!(me.as_deref(), f["self"].as_str(), "self, case {n}");
        let by_user = numbers(&f["byUser"]);
        assert_eq!(keep_in_voice(&by_user, &clients), numbers(&f["kept"]), "keepInVoice, case {n}");
        assert_eq!(by_roster_client_id(&by_user, &clients), numbers(&f["byClient"]), "byRosterClientId, case {n}");
        n += 1;
    }
    assert_eq!(n, 300);
}
