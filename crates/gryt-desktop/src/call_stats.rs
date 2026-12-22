use std::collections::HashMap;
use std::sync::Mutex;

use gryt_core::call_timeline::{CallTimeline, Sample};

struct State {
    timeline: CallTimeline,
    in_call: bool,
    rtt_ms: Option<f64>,
    worst_rtt_ms: Option<f64>,
    worst_buffered_ms: Option<f64>,
    concealed: HashMap<u32, f32>,
    lost: Option<f64>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with<T>(f: impl FnOnce(&mut State) -> T) -> T {
    let mut held = STATE.lock().expect("call stats");
    f(held.get_or_insert_with(|| State { timeline: CallTimeline::default(), in_call: false, rtt_ms: None, worst_rtt_ms: None, worst_buffered_ms: None, concealed: HashMap::new(), lost: None }))
}

pub fn note_rtt(rtt: &HashMap<u32, f32>) {
    let mean = (!rtt.is_empty()).then(|| rtt.values().map(|v| f64::from(*v)).sum::<f64>() / rtt.len() as f64);
    with(|s| s.rtt_ms = mean);
}

pub fn note_worst(rtt: &HashMap<u32, f32>, buffered: &HashMap<u32, f32>) {
    let worst = |m: &HashMap<u32, f32>| m.values().map(|v| f64::from(*v)).reduce(f64::max);
    with(|s| {
        s.worst_rtt_ms = worst(rtt);
        s.worst_buffered_ms = worst(buffered);
    });
}

// Frames the engine made up because the real ones came late or never. Its counts are totals per person.
pub fn note_concealed(now: &HashMap<u32, f32>) {
    with(|s| {
        s.lost = Some(s.lost.unwrap_or(0.0) + grown(&s.concealed, now));
        s.concealed.clone_from(now);
    });
}

fn grown(before: &HashMap<u32, f32>, now: &HashMap<u32, f32>) -> f64 {
    now.iter().map(|(id, n)| f64::from((n - before.get(id).copied().unwrap_or(0.0)).max(0.0))).sum()
}

pub fn worst() -> (Option<f64>, Option<f64>) {
    with(|s| (s.worst_rtt_ms, s.worst_buffered_ms))
}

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
                    jitter_buffer_ms: s.worst_buffered_ms,
                    packets_lost: s.lost,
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
                (s.concealed, s.lost) = (HashMap::new(), None);
            }
            (false, false) => {}
        }
        s.in_call = in_call;
    });
}

pub fn lines() -> Vec<String> {
    with(|s| s.timeline.lines().to_vec())
}

#[cfg(test)]
mod tests {
    use super::grown;

    #[test]
    fn someone_leaving_does_not_take_their_lost_frames_back() {
        let before = [(1, 10.0), (2, 4.0)].into();
        assert_eq!(grown(&before, &[(1, 13.0)].into()), 3.0);
        assert_eq!(grown(&before, &[(1, 10.0), (2, 0.0), (3, 2.0)].into()), 2.0);
    }
}
