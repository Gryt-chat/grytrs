//! `CallStatsRecorder`: the call's numbers once a second while you're in one,
//! kept in Core's `CallTimeline` for the bug report's logs (GRYT-1663).

use std::collections::HashMap;
use std::sync::Mutex;

use gryt_core::call_timeline::{CallTimeline, Sample};

struct State {
    timeline: CallTimeline,
    in_call: bool,
    rtt_ms: Option<f64>,
    /// `worst()` of the round trips and of the audio waiting to play, for the latency panel.
    worst_rtt_ms: Option<f64>,
    worst_buffered_ms: Option<f64>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with<T>(f: impl FnOnce(&mut State) -> T) -> T {
    let mut held = STATE.lock().expect("call stats");
    f(held.get_or_insert_with(|| State { timeline: CallTimeline::default(), in_call: false, rtt_ms: None, worst_rtt_ms: None, worst_buffered_ms: None }))
}

/// The engine's round trip per member, averaged. It reports nothing else that a sample holds.
pub fn note_rtt(rtt: &HashMap<u32, f32>) {
    let mean = (!rtt.is_empty()).then(|| rtt.values().map(|v| f64::from(*v)).sum::<f64>() / rtt.len() as f64);
    with(|s| s.rtt_ms = mean);
}

/// The slowest round trip and the deepest buffer anyone's audio has, as `useVoiceLatency` keeps them.
pub fn note_worst(rtt: &HashMap<u32, f32>, buffered: &HashMap<u32, f32>) {
    let worst = |m: &HashMap<u32, f32>| m.values().map(|v| f64::from(*v)).reduce(f64::max);
    with(|s| {
        s.worst_rtt_ms = worst(rtt);
        s.worst_buffered_ms = worst(buffered);
    });
}

pub fn worst() -> (Option<f64>, Option<f64>) {
    with(|s| (s.worst_rtt_ms, s.worst_buffered_ms))
}

/// Once a second. Joining starts the timeline, leaving ends it, and every second between is a line.
/// The engine's last mean round trip, for the microphone overlay.
pub fn rtt() -> Option<f64> {
    with(|s| s.rtt_ms)
}

pub fn tick(in_call: bool, socket_rtt_ms: Option<i64>, focused: bool) {
    let now = crate::now_ms() as f64;
    with(|s| {
        match (s.in_call, in_call) {
            (false, true) => s.timeline.start(now),
            (true, true) => {
                let sample = Sample {
                    socket_rtt_ms: socket_rtt_ms.map(|v| v as f64),
                    rtt_ms: s.rtt_ms,
                    // The worst sender's audio waiting to play: jitter buffer plus decoded frames.
                    jitter_buffer_ms: s.worst_buffered_ms,
                    // GPUI can't tell a hidden window from one behind others, so only focus is real.
                    visible: true,
                    focused,
                    ..Sample::default()
                };
                s.timeline.record(sample, now);
            }
            (true, false) => {
                s.timeline.end(now);
                s.rtt_ms = None;
            }
            (false, false) => {}
        }
        s.in_call = in_call;
    });
}

/// What `callTimeline()` hands the bug report: the last call's lines.
pub fn lines() -> Vec<String> {
    with(|s| s.timeline.lines().to_vec())
}
