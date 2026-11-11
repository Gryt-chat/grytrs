//! `watchAway` for the whole window: one watch, fed by focus, input and a tick,
//! whose flips go to every server as `push:presence`.

use std::sync::Mutex;

use gryt_core::desktop_away::AwayWatch;

static WATCH: Mutex<Option<AwayWatch>> = Mutex::new(None);
static FOCUSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether the window had focus at the last change, for the call timeline.
pub fn focused() -> bool {
    FOCUSED.load(std::sync::atomic::Ordering::Relaxed)
}

/// The starting state, which every server is told once.
pub fn start(focused: bool) -> bool {
    FOCUSED.store(focused, std::sync::atomic::Ordering::Relaxed);
    let watch = AwayWatch::new(crate::now_ms(), focused);
    let away = watch.away();
    *WATCH.lock().expect("away") = Some(watch);
    away
}

/// What a server added later is told.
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

/// Any mouse, wheel or key input. Only a return from away flips anything.
pub fn input() -> Option<bool> {
    with(|w, now| w.input(now))
}

pub fn tick() -> Option<bool> {
    with(|w, now| w.tick(now))
}
