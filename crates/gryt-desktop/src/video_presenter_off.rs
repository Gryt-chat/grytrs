use gpui::{IntoElement, div};

pub fn second_view(_: u64) -> Option<u64> {
    None
}

pub fn popout_view(id: u64) -> u64 {
    id
}

pub fn preview_view(id: u64) -> u64 {
    id
}

pub fn video_tile_in(id: u64, _: f32, radius: f32) -> impl IntoElement {
    video_tile(id, radius)
}

pub fn video_tile(_: u64, _: f32) -> impl IntoElement {
    div()
}
