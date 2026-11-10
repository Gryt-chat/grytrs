//! `call_timeline_fixtures.jsonl` is what the client's own `callTimeline.ts` keeps
//! for 60 runs of starts, samples and ends, run in Gryt's dev Electron on a copy
//! of the module with `Date.now` pinned. Three runs pass the 300-line cap.

use gryt_core::call_timeline::{CallTimeline, Sample};
use serde_json::Value;

fn sample(v: &Value) -> Sample {
    let f = |k: &str| v.get(k).and_then(Value::as_f64);
    Sample {
        socket_rtt_ms: f("socketRttMs"),
        rtt_ms: f("rttMs"),
        jitter_ms: f("jitterMs"),
        jitter_buffer_ms: f("jitterBufferMs"),
        packets_lost: f("packetsLost"),
        bitrate_kbps: f("bitrateKbps"),
        estimated_round_trip_ms: f("estimatedRoundTripMs"),
        visible: v["visible"].as_bool().unwrap(),
        focused: v["focused"].as_bool().unwrap(),
    }
}

#[test]
fn call_timelines_match_gryt() {
    let mut n = 0;
    // One for the whole file: the module's state carries from run to run, as it does in Gryt.
    let mut timeline = CallTimeline::default();
    for line in include_str!("call_timeline_fixtures.jsonl").lines().filter(|l| !l.trim().is_empty()) {
        let f: Value = serde_json::from_str(line).unwrap();
        for op in f["ops"].as_array().unwrap() {
            let at = op["at"].as_f64().unwrap();
            match op["op"].as_str().unwrap() {
                "start" => timeline.start(at),
                "end" => timeline.end(at),
                _ => timeline.record(sample(&op["sample"]), at),
            }
        }
        let want: Vec<String> = serde_json::from_value(f["lines"].clone()).unwrap();
        assert_eq!(timeline.lines(), want.as_slice(), "case {n}");
        n += 1;
    }
    assert_eq!(n, 60);
}
