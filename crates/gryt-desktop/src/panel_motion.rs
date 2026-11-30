//! Panels that open and change width on a spring: the voice panel on `VoiceView`'s 300/30, and the
//! thread panel's expand on `PANEL` for its 0.36s width transition.

use std::cell::RefCell;

use gryt_core::spring::{Preset, Spring, PANEL};

/// `VoiceView`'s own spring, for opening, shutting and moving between stops.
const VOICE: Preset = Preset { stiffness: 300.0, damping: 30.0, mass: 1.0 };

struct Voice {
    channel: Option<String>,
    /// The width it opens to, kept while it shuts.
    full: f32,
    spring: Spring,
    at: i64,
}

thread_local! {
    static VOICE_PANEL: RefCell<Voice> = RefCell::new(Voice { channel: None, full: 0.0, spring: Spring::new(0.0, VOICE), at: 0 });
    static EXPAND: RefCell<(Spring, i64)> = RefCell::new((Spring::new(0.0, PANEL), 0));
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

/// The voice channel the panel draws, how wide and how wide it opens to, springing to `width`
/// while `open` is a voice channel and to 0 after. A drag sets the width straight, as Gryt's does.
pub fn voice(open: Option<&str>, width: f32, dragging: bool) -> Option<(String, f32, f32)> {
    let now = crate::now_ms();
    VOICE_PANEL.with(|v| {
        let mut v = v.borrow_mut();
        let Voice { channel, full, spring, at } = &mut *v;
        if let Some(id) = open {
            *channel = Some(id.to_string());
            *full = width;
        }
        spring.set_target(if open.is_some() { width as f64 } else { 0.0 });
        if dragging {
            *spring = Spring::new(width as f64, VOICE);
        }
        step(spring, at, now);
        if spring.value < 1.0 && open.is_none() {
            *channel = None;
        }
        channel.clone().map(|c| (c, spring.value.max(0.0) as f32, *full))
    })
}

/// While it moves, the panel drawn at `full` inside a `width` slot, which also takes back the
/// row's two `gap-4`s (beside the panel and beside the grip) as it closes, so it ends at nothing.
pub fn voice_slot(panel: gpui::AnyElement, width: f32, full: f32) -> gpui::AnyElement {
    use gpui::{div, prelude::*, px};
    if (width - full).abs() < 0.5 || full <= 0.0 {
        return panel;
    }
    let gone = (1.0 - width / full).clamp(0.0, 1.0);
    div().flex_none().w(px(width)).overflow_hidden().mr(px(-32.0 * gone)).child(panel).into_any_element()
}

/// How far the thread panel has expanded, 0 to 1.
pub fn expand(expanded: bool) -> f32 {
    let now = crate::now_ms();
    EXPAND.with(|e| {
        let (spring, at) = &mut *e.borrow_mut();
        spring.set_target(if expanded { 1.0 } else { 0.0 });
        step(spring, at, now);
        spring.value as f32
    })
}

thread_local! {
    static DRAWER: RefCell<(Spring, i64)> = RefCell::new((Spring::new(0.0, PANEL), 0));
}

/// How far the settings drawer has slid in, 0 to 1.
pub fn drawer(open: bool) -> f32 {
    let now = crate::now_ms();
    DRAWER.with(|e| {
        let (spring, at) = &mut *e.borrow_mut();
        spring.set_target(if open { 1.0 } else { 0.0 });
        step(spring, at, now);
        spring.value as f32
    })
}
