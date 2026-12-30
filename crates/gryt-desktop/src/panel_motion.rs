use std::cell::RefCell;

use gryt_core::spring::{Preset, Spring};

const VOICE: Preset = Preset { stiffness: 300.0, damping: 30.0, mass: 1.0 };

struct Voice {
    channel: Option<String>,
    full: f32,
    spring: Spring,
    at: i64,
    sliding: bool,
}

thread_local! {
    static VOICE_PANEL: RefCell<Voice> = RefCell::new(Voice { channel: None, full: 0.0, spring: Spring::new(0.0, VOICE), at: 0, sliding: false });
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

// Held grip: no spring, the edge eases after the pointer over ~25 ms so it keeps up without stepping.
const HELD_FOLLOW_S: f64 = 0.025;

fn follow(spring: &mut Spring, at: &mut i64, target: f64, now: i64) {
    let dt = if *at == 0 { 0.0 } else { (now - *at).max(0) as f64 / 1000.0 };
    *at = now;
    spring.value += (target - spring.value) * (1.0 - (-dt / HELD_FOLLOW_S).exp());
    spring.velocity = 0.0;
    spring.set_target(target);
    if (target - spring.value).abs() > 0.5 {
        crate::ANIMATE_UNTIL.fetch_max(now + 50, std::sync::atomic::Ordering::Relaxed);
    } else {
        spring.value = target;
    }
}

thread_local! {
    static MOVING: std::cell::Cell<Option<f32>> = const { std::cell::Cell::new(None) };
    static FROZEN: std::cell::Cell<Option<f32>> = const { std::cell::Cell::new(None) };
}

// Rewrapping messages at a new width every frame drops the slide below screen rate, so they keep one width until the panel stops.
pub fn chat_width(now: Option<(f32, f32)>) -> Option<f32> {
    let frozen = MOVING.with(|m| m.get()).zip(now).map(|(gap, (w, widest))| {
        let start = FROZEN.with(|f| f.get()).unwrap_or(w.max((w + gap).min(widest)));
        start.max(w)
    });
    FROZEN.with(|f| f.set(frozen));
    frozen
}

// The last value is whether the panel is sliding in or out, when its content keeps the open width rather than reflowing.
pub fn voice(open: Option<&str>, width: f32, held: bool) -> Option<(String, f32, f32, bool)> {
    let now = crate::now_ms();
    VOICE_PANEL.with(|v| {
        let mut v = v.borrow_mut();
        let Voice { channel, full, spring, at, sliding } = &mut *v;
        if open.is_none() || spring.value < 1.0 {
            *sliding = true;
        }
        if let Some(id) = open {
            *channel = Some(id.to_string());
            *full = width;
        }
        if held && open.is_some() && spring.value >= 1.0 {
            follow(spring, at, width as f64, now);
        } else {
            spring.set_target(if open.is_some() { width as f64 } else { 0.0 });
            step(spring, at, now);
        }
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
