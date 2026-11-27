//! `video_presenter` where frames aren't decoded yet: the tile stays empty.

use gpui::{IntoElement, div};

/// One layer per stream here, so no second view.
pub fn second_view(_: u64) -> Option<u64> {
    None
}

pub fn popout_view(id: u64) -> u64 {
    id
}

pub fn video_tile(_: u64, _: f32) -> impl IntoElement {
    div()
}
