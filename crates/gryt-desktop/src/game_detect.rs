use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use gryt_core::game_programs::{self as gp, Answer, Detector, Os, ProgramIndex};
use gryt_core::rich_presence::DetectedApp;
use serde_json::{Value, json};

use crate::global_store;

static PENDING: Mutex<Vec<String>> = Mutex::new(Vec::new());
static SHOWN_TO_UI: Mutex<Vec<String>> = Mutex::new(Vec::new());
static STOP: Mutex<Option<std::sync::Arc<AtomicBool>>> = Mutex::new(None);
static POKE: Mutex<Option<Sender<()>>> = Mutex::new(None);
static CHANGED: AtomicBool = AtomicBool::new(false);

fn curated() -> &'static Vec<gp::CuratedGame> {
    static CURATED: OnceLock<Vec<gp::CuratedGame>> = OnceLock::new();
    CURATED.get_or_init(gp::curated)
}

pub fn curated_name(app_id: &str) -> Option<String> {
    gp::name_for_app(curated(), app_id)
}

fn index() -> &'static ProgramIndex {
    static INDEX: OnceLock<ProgramIndex> = OnceLock::new();
    INDEX.get_or_init(|| gp::build_program_index(&[], Os::current(), curated()))
}

pub fn enabled() -> bool {
    global_store::get(gp::DETECTION_KEY).and_then(|v| v.as_str().map(|s| !s.is_empty())).unwrap_or(false)
}

fn answers() -> Vec<(String, Answer)> {
    gp::read_answers(global_store::get(gp::ANSWERS_KEY).as_ref())
}

pub fn name_of(key: &str) -> Option<String> {
    index().known.get(key).and_then(|k| k.name.clone()).or_else(|| (!key.starts_with("app:")).then(|| crate::rich_presence::name_for_app(key)).flatten())
}

pub fn answer(app_id: &str, answer: Option<&str>) {
    if !gp::is_key(app_id) {
        return;
    }
    let mut all = answers();
    all.retain(|(id, _)| id != app_id);
    match answer {
        Some("show") => all.push((app_id.to_string(), Answer::Show)),
        Some("hide") => all.push((app_id.to_string(), Answer::Hide)),
        _ => {}
    }
    global_store::set(gp::ANSWERS_KEY, gp::answers_json(&all));
    PENDING.lock().expect("detect").retain(|id| id != app_id);
    SHOWN_TO_UI.lock().expect("detect").retain(|id| id != app_id);
    poke();
}

fn poke() {
    if let Some(tx) = POKE.lock().expect("detect").as_ref() {
        let _ = tx.send(());
    }
}

pub fn set_enabled(on: bool) {
    if on {
        global_store::set(gp::DETECTION_KEY, json!(chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)));
        start();
    } else {
        global_store::set(gp::DETECTION_KEY, Value::Null);
        stop();
        PENDING.lock().expect("detect").clear();
    }
}

pub fn start() {
    if !enabled() || !crate::rich_presence::running() || STOP.lock().expect("detect").is_some() {
        return;
    }
    let stop = std::sync::Arc::new(AtomicBool::new(false));
    *STOP.lock().expect("detect") = Some(stop.clone());
    let (tx, rx) = channel::<()>();
    *POKE.lock().expect("detect") = Some(tx);
    std::thread::spawn(move || {
        let mut detector = Detector::default();
        let mut first = true;
        while !stop.load(Ordering::Relaxed) {
            if !first && matches!(rx.recv_timeout(Duration::from_millis(gp::INTERVAL_MS)), Err(std::sync::mpsc::RecvTimeoutError::Disconnected)) {
                return;
            }
            first = false;
            if stop.load(Ordering::Relaxed) {
                return;
            }
            poll(&mut detector);
        }
    });
}

fn poll(detector: &mut Detector) {
    let live = crate::rich_presence::live_app_ids();
    let reporting: HashSet<String> = index().known.iter().filter(|(_, k)| k.rpc_ids.iter().any(|id| live.contains(id))).map(|(key, _)| key.clone()).collect();
    let out = detector.poll(&crate::watched_programs::list_running(), &index().by_program, Os::current(), &answers(), &reporting, crate::rich_presence::now_ms());
    if !out.asks.is_empty() {
        let mut pending = PENDING.lock().expect("detect");
        for id in out.asks {
            if !pending.contains(&id) {
                pending.push(id);
                CHANGED.store(true, Ordering::Relaxed);
            }
        }
        drop(pending);
        crate::wake();
    }
    if let Some(shown) = out.changed {
        let apps = shown
            .into_iter()
            .map(|s| DetectedApp {
                name: name_of(&s.app_id),
                kind: gp::detected_kind(index(), &s.app_id),
                app_id: s.app_id,
                since: s.since,
                details: None,
                state: None,
            })
            .collect();
        crate::rich_presence::set_detected(apps);
    }
}

pub fn stop() {
    if let Some(stop) = STOP.lock().expect("detect").take() {
        stop.store(true, Ordering::Relaxed);
    }
    *POKE.lock().expect("detect") = None;
    crate::rich_presence::set_detected(Vec::new());
}

pub fn sync(c: &crate::Client) {
    if !CHANGED.swap(false, Ordering::Relaxed) {
        return;
    }
    let pending = PENDING.lock().expect("detect").clone();
    let mut shown = SHOWN_TO_UI.lock().expect("detect");
    let mut st = c.shared.lock().expect("ui state");
    for id in pending {
        if !shown.contains(&id) {
            st.game_prompts.push((id.clone(), name_of(&id)));
            shown.push(id);
        }
    }
}

pub fn answer_rows() -> Vec<(String, Option<String>, bool)> {
    answers().into_iter().map(|(id, a)| (id.clone(), name_of(&id), a == Answer::Show)).collect()
}

pub fn status() -> Value {
    json!({
        "enabled": enabled(),
        "running": STOP.lock().expect("detect").is_some(),
        "pending": PENDING.lock().expect("detect").iter().map(|id| json!({ "id": id, "name": name_of(id) })).collect::<Vec<_>>(),
        "answers": answers().iter().map(|(id, a)| json!({ "id": id, "name": name_of(id), "answer": if *a == Answer::Show { "show" } else { "hide" } })).collect::<Vec<_>>(),
    })
}
