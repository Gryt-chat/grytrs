use std::sync::Mutex;

use gpui::{AnyElement, Context};

use crate::Client;

static WATCHED: Mutex<Option<std::collections::HashSet<(String, u8)>>> = Mutex::new(None);

pub fn watched() -> Vec<(String, u8)> {
    WATCHED.lock().unwrap().as_ref().map(|w| w.iter().cloned().collect()).unwrap_or_default()
}

pub fn own_sound(_: u8) -> bool {
    false
}

pub fn is_watched(user: &str, track: u8) -> bool {
    WATCHED.lock().unwrap().as_ref().is_some_and(|w| w.contains(&(user.to_string(), track)))
}

pub fn set_watched(user: &str, track: u8, on: bool) {
    let mut w = WATCHED.lock().unwrap();
    let w = w.get_or_insert_with(Default::default);
    if on {
        w.insert((user.to_string(), track));
    } else {
        w.remove(&(user.to_string(), track));
    }
    crate::video_receive::watch(user, track, on);
    crate::shared_browser::watch_changed(user, on);
}

pub fn unwatch_all() {
    for (user, track) in watched() {
        set_watched(&user, track, false);
    }
}

pub fn screen_state() -> Option<gryt_core::session::Command> {
    None
}

pub fn debug(_: &mut Client, _: &str) {}

pub fn stop(_: &mut Client) {}

pub fn button(_: bool, _: &mut Context<Client>) -> Option<AnyElement> {
    None
}

pub fn rail_button(_: bool, _: &mut Context<Client>) -> Option<AnyElement> {
    None
}

pub fn dialog(_: &mut Context<Client>, _replay: bool) -> Option<AnyElement> {
    None
}

pub fn audio_button(_: &mut Context<Client>) -> Option<AnyElement> {
    None
}

pub fn audio_dialog(_: &mut Context<Client>) -> Option<AnyElement> {
    None
}
