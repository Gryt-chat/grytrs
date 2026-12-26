use std::sync::Mutex;

use serde_json::{json, Value};

const FRESH_MS: i64 = 10 * 60_000;
const BEAT_MS: i64 = 30_000;
const LOOP_MS: i64 = 60_000;
const GIVE_UP_MS: i64 = 60_000;

#[derive(Clone, Debug, PartialEq)]
pub struct Call {
    pub host: String,
    pub channel: String,
    pub muted: bool,
    pub deafened: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Run {
    started: i64,
    seen: i64,
    rejoined: bool,
    call: Option<Call>,
}

impl Run {
    fn json(&self) -> Value {
        let call = self.call.as_ref().map(|c| json!({ "host": c.host, "channel": c.channel, "muted": c.muted, "deafened": c.deafened }));
        json!({ "started": self.started, "seen": self.seen, "rejoined": self.rejoined, "call": call })
    }

    fn parse(text: &str) -> Option<Run> {
        let v: Value = serde_json::from_str(text).ok()?;
        let call = || {
            let c = &v["call"];
            Some(Call { host: c["host"].as_str()?.into(), channel: c["channel"].as_str()?.into(), muted: c["muted"].as_bool()?, deafened: c["deafened"].as_bool()? })
        };
        Some(Run { started: v["started"].as_i64()?, seen: v["seen"].as_i64()?, rejoined: v["rejoined"].as_bool()?, call: call() })
    }
}

struct Held {
    _lock: std::fs::File,
    run: Run,
    waiting: Option<Call>,
}

static HELD: Mutex<Option<Held>> = Mutex::new(None);

pub fn path() -> Option<std::path::PathBuf> {
    Some(crate::local_store::config_base()?.join("gryt-rs").join("running.json"))
}

// Only one copy per profile keeps the note; a restart starts while the old copy is still closing.
fn lock(restarted: bool) -> Option<std::fs::File> {
    let path = path()?;
    std::fs::create_dir_all(path.parent()?).ok()?;
    let file = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(path.with_extension("lock")).ok()?;
    for _ in 0..if restarted { 60 } else { 1 } {
        if file.try_lock().is_ok() {
            return Some(file);
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    None
}

fn to_rejoin(last: &Run, planned: bool, now: i64) -> Option<Call> {
    // A call that brought the app down right after it was rejoined would do it again.
    let looping = !planned && last.rejoined && last.seen - last.started < LOOP_MS;
    last.call.clone().filter(|_| !looping && now - last.seen < FRESH_MS)
}

fn save(run: &Run) {
    if let Some(path) = path() {
        let _ = std::fs::write(path, run.json().to_string());
    }
}

fn died(last: &Run, restarted: bool, booted: Option<i64>) -> bool {
    !restarted && booted.is_none_or(|at| last.started > at)
}

// What the last run left: None when another copy has this profile, else whether it died without quitting.
pub fn begin(restarted: bool, crashed: bool) -> Option<bool> {
    let file = lock(restarted)?;
    let now = crate::now_ms();
    let last = path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| Run::parse(&t));
    let died = last.as_ref().is_some_and(|l| died(l, restarted, crate::native_crash::booted_ms()));
    let waiting = last.and_then(|l| to_rejoin(&l, restarted && !crashed, now));
    let run = Run { started: now, seen: now, rejoined: false, call: waiting.clone() };
    save(&run);
    *HELD.lock().expect("run state") = Some(Held { _lock: file, run, waiting });
    Some(died)
}

pub fn waiting() -> Option<Call> {
    let mut held = HELD.lock().expect("run state");
    let held = held.as_mut()?;
    if crate::now_ms() - held.run.started > GIVE_UP_MS {
        held.waiting = None;
    }
    held.waiting.clone()
}

pub fn rejoined(joined: bool) {
    if let Some(held) = HELD.lock().expect("run state").as_mut() {
        held.waiting = None;
        held.run.rejoined |= joined;
        save(&held.run);
    }
}

pub fn note(call: Option<Call>) {
    let mut held = HELD.lock().expect("run state");
    let Some(held) = held.as_mut() else { return };
    let now = crate::now_ms();
    if held.run.call != call || (call.is_some() && now - held.run.seen > BEAT_MS) {
        (held.run.call, held.run.seen) = (call, now);
        save(&held.run);
    }
}

pub fn quit() {
    if HELD.lock().expect("run state").take().is_some() {
        if let Some(path) = path() {
            let _ = std::fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(rejoined: bool, lived: i64) -> Run {
        let call = Call { host: "h".into(), channel: "c".into(), muted: true, deafened: false };
        Run { started: 0, seen: lived, rejoined, call: Some(call) }
    }

    #[test]
    fn a_recent_call_is_rejoined_once() {
        let last = run(false, 5_000);
        assert_eq!(to_rejoin(&last, false, 6_000), last.call);
        assert_eq!(to_rejoin(&last, false, 5_000 + FRESH_MS), None);
        assert_eq!(to_rejoin(&run(true, 5_000), false, 6_000), None);
        assert!(to_rejoin(&run(true, 5_000), true, 6_000).is_some());
        assert!(to_rejoin(&run(true, LOOP_MS), false, LOOP_MS + 1).is_some());
        assert_eq!(to_rejoin(&Run::default(), true, 1), None);
        assert_eq!(Run::parse(&last.json().to_string()), Some(last));
        assert_eq!(Run::parse(&Run::default().json().to_string()), Some(Run::default()));
    }

    #[test]
    fn a_restart_or_a_machine_that_went_down_is_no_crash() {
        let last = Run { started: 1_000, ..Run::default() };
        assert!(died(&last, false, Some(500)));
        assert!(died(&last, false, None));
        assert!(!died(&last, true, Some(500)));
        assert!(!died(&last, false, Some(1_500)));
        assert!(crate::native_crash::booted_ms().is_some_and(|at| at > 0 && at < crate::now_ms()));
    }

    #[test]
    fn quitting_leaves_nothing_to_rejoin() {
        assert_eq!(begin(false, false), Some(false));
        note(Some(Call { host: "h".into(), channel: "c".into(), muted: false, deafened: false }));
        assert!(path().unwrap().exists());
        quit();
        assert!(!path().unwrap().exists());
        note(None);
        assert!(!path().unwrap().exists());
    }
}
