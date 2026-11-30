use std::sync::Mutex;

use gryt_core::desktop_away::AwayWatch;

static WATCH: Mutex<Option<AwayWatch>> = Mutex::new(None);
static FOCUSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn focused() -> bool {
    FOCUSED.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn start(focused: bool) -> bool {
    FOCUSED.store(focused, std::sync::atomic::Ordering::Relaxed);
    let watch = AwayWatch::new(crate::now_ms(), focused);
    let away = watch.away();
    *WATCH.lock().expect("away") = Some(watch);
    away
}

pub fn current() -> bool {
    WATCH.lock().expect("away").as_ref().is_some_and(AwayWatch::away)
}

fn with(f: impl FnOnce(&mut AwayWatch, i64) -> Option<bool>) -> Option<bool> {
    WATCH.lock().expect("away").as_mut().and_then(|w| f(w, crate::now_ms()))
}

pub fn focus(focused: bool) -> Option<bool> {
    FOCUSED.store(focused, std::sync::atomic::Ordering::Relaxed);
    with(|w, now| w.focus_changed(focused, now))
}

pub fn input() -> Option<bool> {
    with(|w, now| w.input(now))
}

pub fn tick() -> Option<bool> {
    with(|w, now| w.tick(now))
}
