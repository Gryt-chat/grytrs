use std::cell::RefCell;

use gryt_core::spring::{Preset, Spring};

const VOICE: Preset = Preset { stiffness: 300.0, damping: 30.0, mass: 1.0 };

struct Voice {
    channel: Option<String>,
    full: f32,
    spring: Spring,
    at: i64,
    sliding: bool,
    was_held: bool,
}

thread_local! {
    static VOICE_PANEL: RefCell<Voice> = RefCell::new(Voice { channel: None, full: 0.0, spring: Spring::new(0.0, VOICE), at: 0, sliding: false, was_held: false });
}

fn step(spring: &mut Spring, at: &mut i64, now: i64) {
    if *at == 0 {
        *at = now;
    }
    spring.step((now - *at).max(0) as f64 / 1000.0);
    *at = now;
    if !spring.is_settled() {
        crate::ANIMATE_UNTIL.fetch_max(now + 50, std::sync::atomic::Ordering::Relaxed);
    }
}

const MAX_RELEASE_SPEED: f64 = 8000.0;
const STILL_MS: i64 = 50;
const HELD_REFLOW_MS: i64 = 50;

fn follow(spring: &mut Spring, at: &mut i64, target: f64, now: i64) {
    let dt = (now - *at) as f64 / 1000.0;
    if *at != 0 && dt > 0.0 {
        let speed = ((target - spring.value) / dt).clamp(-MAX_RELEASE_SPEED, MAX_RELEASE_SPEED);
        spring.velocity = (spring.velocity + speed) / 2.0;
    }
    *at = now;
    spring.value = target;
    spring.set_target(target);
}

fn let_go(spring: &mut Spring, at: &mut i64, target: f64, now: i64) {
    let toward = (target - spring.value) * spring.velocity > 0.0;
    if !toward || now - *at > STILL_MS {
        spring.velocity = 0.0;
    }
    *at = now;
}

thread_local! {
    static MOVING: std::cell::Cell<Option<f32>> = const { std::cell::Cell::new(None) };
    static FROZEN: std::cell::Cell<Option<f32>> = const { std::cell::Cell::new(None) };
    static HELD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static REFLOWED: std::cell::Cell<i64> = const { std::cell::Cell::new(0) };
}

// Rewrapping messages every frame drops the slide below screen rate, so they keep one width while it slides and rewrap every 50 ms while held.
pub fn chat_width(now: Option<(f32, f32)>) -> Option<f32> {
    let t = crate::now_ms();
    let held = HELD.get();
    let reflow = held && t - REFLOWED.get() >= HELD_REFLOW_MS;
    let frozen = MOVING.get().zip(now).map(|(gap, (w, widest))| {
        let start = FROZEN.get().filter(|_| !reflow).unwrap_or(w.max((w + gap).min(widest)));
        start.max(w)
    });
    if reflow {
        REFLOWED.set(t);
    }
    if held && frozen.zip(now).is_some_and(|(f, (w, _))| f > w) {
        crate::ANIMATE_UNTIL.fetch_max(t + HELD_REFLOW_MS + 16, std::sync::atomic::Ordering::Relaxed);
    }
    FROZEN.set(frozen);
    frozen
}

// The last value is whether the panel is sliding in or out, when its content keeps the open width rather than reflowing.
pub fn voice(open: Option<&str>, width: f32, held: bool) -> Option<(String, f32, f32, bool)> {
    let now = crate::now_ms();
    VOICE_PANEL.with(|v| {
        let mut v = v.borrow_mut();
        let Voice { channel, full, spring, at, sliding, was_held } = &mut *v;
        if open.is_none() || spring.value < 1.0 {
            *sliding = true;
        }
        if let Some(id) = open {
            *channel = Some(id.to_string());
            *full = width;
        }
        let following = held && open.is_some() && spring.value >= 1.0;
        HELD.set(following);
        if following {
            follow(spring, at, width as f64, now);
        } else {
            let target = if open.is_some() { width as f64 } else { 0.0 };
            if std::mem::take(was_held) {
                let_go(spring, at, target, now);
            }
            spring.set_target(target);
            step(spring, at, now);
        }
        *was_held = following;
        if spring.is_settled() {
            *sliding = false;
        }
        if spring.value < 1.0 && open.is_none() {
            *channel = None;
        }
        let target = if open.is_some() { width } else { 0.0 };
        let moving = channel.is_some() && (held || !spring.is_settled());
        MOVING.with(|m| m.set(moving.then(|| spring.value as f32 - target)));
        if !moving {
            FROZEN.with(|f| f.set(None));
        }
        channel.clone().map(|c| (c, spring.value.max(0.0) as f32, *full, *sliding))
    })
}

pub fn expand(expanded: bool) -> f32 {
    crate::transition::css("thread-expand", if expanded { 1.0 } else { 0.0 }, 360.0, crate::transition::STANDARD)
}

pub fn drawer(open: bool) -> f32 {
    crate::transition::css("settings-drawer", if open { 1.0 } else { 0.0 }, 180.0, crate::transition::EASE_OUT)
}
