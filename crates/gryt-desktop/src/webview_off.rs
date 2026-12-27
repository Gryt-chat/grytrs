use gpui::{div, prelude::*, AnyElement};

pub fn supported() -> bool {
    false
}

pub use gryt_core::embeds::Player;

#[derive(Clone, Default)]
pub struct Backdrop {
    pub image: Option<String>,
    pub cover: bool,
    pub square_bottom: bool,
}

pub fn player(_: &str, _: bool) -> Option<Player> {
    None
}

pub fn size(_: &str, player: &Player) -> (u32, u32) {
    (player.width, player.height)
}

pub fn not_found(_: &str) -> bool {
    false
}

pub fn playing(_: &str) -> bool {
    false
}

pub fn play(_: String) {}

pub fn frame(_: String, _: Player, _: Backdrop) -> AnyElement {
    div().into_any_element()
}

pub fn sweep(_: bool) -> AnyElement {
    div().into_any_element()
}
