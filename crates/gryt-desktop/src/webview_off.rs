use gpui::{div, prelude::*, AnyElement};

pub fn supported() -> bool {
    false
}

pub fn youtube_src(_: &str) -> Option<String> {
    None
}

pub fn playing(_: &str) -> bool {
    false
}

pub fn play(_: String) {}

pub fn frame(_: String, _: String) -> AnyElement {
    div().into_any_element()
}

pub fn sweep(_: bool) -> AnyElement {
    div().into_any_element()
}
