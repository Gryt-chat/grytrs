//! `video_presenter` where frames aren't decoded yet: the tile stays empty.

use gpui::{IntoElement, div};

pub fn video_tile(_: u64) -> impl IntoElement {
    div()
}
