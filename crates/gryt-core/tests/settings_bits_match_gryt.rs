//! `settings_bits_fixtures.jsonl` is what the client's own small settings
//! modules give, run under bun: the rail's order, voice presets, the last view,
//! hosted servers, `normalizeHost`, and moving a channel between folders.

use gryt_core::hosted_servers::{hosted_server_at, manage_server_tab, server_to_manage};
use gryt_core::invites::normalize_host;
use gryt_core::last_view::{last_view_from, last_view_host, last_view_value};
use gryt_core::scope::folder_move_action;
use gryt_core::server_order::order_server_hosts;
use gryt_core::voice_preset::{preset_of, PresetInputs, Switches};
use serde_json::Value;

fn strs(v: &Value) -> Vec<String> {
    v.as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_string()).collect()
}

#[test]
fn settings_bits_match_gryt() {
    let mut counts = [0; 7];
    for line in include_str!("settings_bits_fixtures.jsonl").lines().filter(|l| !l.trim().is_empty()) {
        let f: Value = serde_json::from_str(line).unwrap();
        match f["kind"].as_str().unwrap() {
            "order" => {
                assert_eq!(order_server_hosts(&strs(&f["all"]), &strs(&f["order"])), strs(&f["out"]), "{}", f["order"]);
                counts[0] += 1;
            }
            "preset" => {
                let s = &f["s"];
                let b = |k: &str| s[k].as_bool().unwrap();
                let inputs = PresetInputs {
                    switches: Switches { rnnoise: b("rnnoiseEnabled"), auto_gain: b("autoGainEnabled"), compressor: b("compressorEnabled") },
                    esports: b("eSportsModeEnabled"),
                    noise_gate: s["noiseGate"].as_f64().unwrap(),
                    mic_volume: s["micVolume"].as_f64().unwrap(),
                    push_to_talk: s["inputMode"] == "push_to_talk",
                };
                assert_eq!(preset_of(&inputs).id(), f["out"].as_str().unwrap(), "{s}");
                counts[1] += 1;
            }
            "last" => {
                let read = last_view_from(&f["value"]);
                assert_eq!(read.as_ref().map(last_view_value).unwrap_or(Value::Null), f["read"], "{}", f["value"]);
                assert_eq!(last_view_host(read.as_ref()), f["host"].as_str(), "{}", f["value"]);
                counts[2] += 1;
            }
            "host" => {
                assert_eq!(normalize_host(f["u"].as_str().unwrap()), f["out"].as_str().unwrap(), "{}", f["u"]);
                counts[3] += 1;
            }
            "hosted" => {
                let urls: Vec<Option<&str>> = f["urls"].as_array().unwrap().iter().map(Value::as_str).collect();
                let at = hosted_server_at(f["h"].as_str().unwrap(), &urls).map(|i| i as u64);
                assert_eq!(at, f["at"].as_u64(), "{}", f["h"]);
                counts[4] += 1;
            }
            "manage" | "tab" => {
                if f["kind"] == "tab" {
                    assert_eq!(manage_server_tab(f["id"].as_str().unwrap()), f["out"].as_str().unwrap());
                } else {
                    assert_eq!(server_to_manage(f["t"].as_str().unwrap()), f["out"].as_str(), "{}", f["t"]);
                }
                counts[5] += 1;
            }
            "move" => {
                let scope = f["scope"].as_object().map(|s| (s.get("permissionScopeId").and_then(Value::as_str), s.get("followsFolder").and_then(Value::as_bool)));
                let got = folder_move_action(f["from"].as_str(), f["to"].as_str(), scope);
                assert_eq!(got, f["out"].as_str().unwrap(), "{} {} {}", f["from"], f["to"], f["scope"]);
                counts[6] += 1;
            }
            other => panic!("unknown row {other}"),
        }
    }
    assert_eq!(counts, [4, 40, 13, 8, 3, 7, 60]);
}
