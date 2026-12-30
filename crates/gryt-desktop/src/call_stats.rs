use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

use gryt_core::call_timeline::{CallTimeline, Sample};

struct State {
    timeline: CallTimeline,
    in_call: bool,
    rtt_ms: Option<f64>,
    worst_rtt_ms: Option<f64>,
    worst_buffered_ms: Option<f64>,
    worst_path_ms: Option<f64>,
    device_ms: Option<(f32, f32)>,
    concealed: HashMap<u32, f32>,
    lost: Option<f64>,
    lost_before: f64,
    lossy: Vec<String>,
    worst_buffer_seen: f64,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with<T>(f: impl FnOnce(&mut State) -> T) -> T {
    let mut held = STATE.lock().expect("call stats");
    f(held.get_or_insert_with(|| State { timeline: CallTimeline::default(), in_call: false, rtt_ms: None, worst_rtt_ms: None, worst_buffered_ms: None, worst_path_ms: None, device_ms: None, concealed: HashMap::new(), lost: None, lost_before: 0.0, lossy: Vec::new(), worst_buffer_seen: 0.0 }))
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
        s.worst_path_ms = rtt.iter().map(|(id, r)| f64::from(*r) / 2.0 + buffered.get(id).map_or(0.0, |b| f64::from(*b))).reduce(f64::max);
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

pub fn note_devices(ms: Option<(f32, f32)>) {
    with(|s| s.device_ms = ms);
}

pub fn devices() -> Option<(f32, f32)> {
    with(|s| s.device_ms)
}

pub fn worst_path() -> Option<f64> {
    with(|s| s.worst_path_ms)
}

pub fn rtt() -> Option<f64> {
    with(|s| s.rtt_ms)
}

pub fn tick(in_call: bool, socket_rtt_ms: Option<i64>, focused: bool, denoise: bool) {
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
                    one_way_ms: gryt_core::call_timeline::one_way_ms(denoise, s.device_ms.map(|(mic, out)| f64::from(mic + out)), s.worst_path_ms),
                    // GPUI can't tell a hidden window from one behind others, so only focus is real.
                    visible: true,
                    focused,
                    ..Sample::default()
                };
                s.timeline.record(sample, now);
                let lost = s.lost.unwrap_or(0.0);
                if lost > s.lost_before && s.lossy.len() < LOSSY_MAX {
                    s.lossy.extend(s.timeline.lines().last().cloned());
                }
                s.lost_before = lost;
                s.worst_buffer_seen = s.worst_buffer_seen.max(s.worst_buffered_ms.unwrap_or(0.0));
            }
            (true, false) => {
                s.timeline.end(now);
                let lines = with_losses(s.timeline.lines(), &s.lossy);
                println!("calls    {} | lost {} in {} seconds | worst buffer {}ms", lines[lines.len() - 1], s.lost.unwrap_or(0.0), s.lossy.len(), s.worst_buffer_seen.round());
                save(lines, now);
                s.rtt_ms = None;
                (s.concealed, s.lost) = (HashMap::new(), None);
                (s.lost_before, s.lossy, s.worst_buffer_seen) = (0.0, Vec::new(), 0.0);
            }
            (false, false) => {}
        }
        s.in_call = in_call;
    });
}

pub fn lines() -> Vec<String> {
    with(|s| s.timeline.lines().to_vec())
}

const KEPT: usize = 30;
const LOSSY_MAX: usize = 3000;

// The timeline keeps the last few minutes; every second that lost frames is kept for the whole call.
fn with_losses(lines: &[String], lossy: &[String]) -> Vec<String> {
    let mut out = lines.to_vec();
    if !lossy.is_empty() {
        out.push(String::new());
        out.push(format!("seconds with loss, whole call ({}):", lossy.len()));
        out.extend(lossy.iter().cloned());
    }
    out
}

pub fn reports_dir() -> Option<PathBuf> {
    Some(crate::local_store::config_base()?.join("gryt-rs").join("calls"))
}

fn save(lines: Vec<String>, now: f64) {
    let Some(dir) = reports_dir() else { return };
    let name = format!("call-{}.txt", gryt_core::js::iso_string(now as i64).get(..19).unwrap_or_default().replace(':', "-"));
    std::thread::spawn(move || {
        if let Err(e) = std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(dir.join(name), lines.join("\n") + "\n")) {
            eprintln!("calls    could not save the call report: {e}");
            return;
        }
        prune(&dir);
    });
}

fn prune(dir: &std::path::Path) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut reports: Vec<PathBuf> = entries.flatten().map(|e| e.path()).filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("call-") && n.ends_with(".txt"))).collect();
    reports.sort();
    for old in reports.iter().rev().skip(KEPT) {
        let _ = std::fs::remove_file(old);
    }
}

#[cfg(test)]
mod tests {
    use super::{grown, prune, with_losses, KEPT};

    #[test]
    fn a_report_lists_every_lossy_second_after_the_timeline() {
        let lines = ["call started x".to_string(), "+1s | lost +0".into(), "call ended after 1s".into()];
        assert_eq!(with_losses(&lines, &[]), lines.to_vec());
        let out = with_losses(&lines, &["+0s | lost +3".into()]);
        assert_eq!(out[3..], ["".to_string(), "seconds with loss, whole call (1):".into(), "+0s | lost +3".into()]);
    }

    #[test]
    fn someone_leaving_does_not_take_their_lost_frames_back() {
        let before = [(1, 10.0), (2, 4.0)].into();
        assert_eq!(grown(&before, &[(1, 13.0)].into()), 3.0);
        assert_eq!(grown(&before, &[(1, 10.0), (2, 0.0), (3, 2.0)].into()), 2.0);
    }

    #[test]
    fn only_the_newest_reports_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        for i in 0..KEPT + 3 {
            std::fs::write(dir.path().join(format!("call-2026-12-{i:02}T10-00-00.txt")), "x").unwrap();
        }
        std::fs::write(dir.path().join("notes.txt"), "x").unwrap();
        prune(dir.path());
        let left: Vec<String> = std::fs::read_dir(dir.path()).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(left.len(), KEPT + 1);
        assert!(!left.contains(&"call-2026-12-00T10-00-00.txt".to_string()));
        assert!(left.contains(&"notes.txt".to_string()));
    }
}
