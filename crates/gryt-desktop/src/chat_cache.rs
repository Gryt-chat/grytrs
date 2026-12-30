use std::hash::{Hash, Hasher};

use gpui::{AnyElement, App};

use crate::Shared;

thread_local! {
    static CHAT: crate::view_cache::Cache = const { crate::view_cache::Cache::new("thread-slot") };
}

// Settings cover the chat, so it doesn't need laying out again while they're open.
pub fn covered(view: &Shared) -> bool {
    view.user_settings.is_some() || view.server_settings_open
}

pub fn key(view: &Shared) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let ends = (view.messages.first().map(|m| &m.message_id), view.messages.last().map(|m| &m.message_id));
    (&view.open, &view.dm_open, format!("{:?}", view.panel), view.messages.len(), ends, view.revision, &view.typing, &view.thread_typing).hash(&mut h);
    (view.window_width(), crate::images::cache().loaded(), crate::display::ui_scale().to_bits(), crate::theme::generation(), crate::theme::is_light()).hash(&mut h);
    h.finish()
}

pub fn wrap(view: &Shared, content: AnyElement, cx: &mut App) -> AnyElement {
    CHAT.with(|c| c.wrap(content, key(view), !covered(view), None, cx))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_settings_cover_the_chat() {
        let mut view = Shared::default();
        assert!(!covered(&view));
        view.user_settings = Some("profile".into());
        assert!(covered(&view));
        view.user_settings = None;
        view.server_settings_open = true;
        assert!(covered(&view));
    }

    #[test]
    fn the_key_follows_what_the_chat_shows() {
        let mut view = Shared::default();
        let base = key(&view);
        assert_eq!(base, key(&view));
        view.revision += 1;
        assert_ne!(base, key(&view));
        let next = key(&view);
        view.typing.push(("u".into(), "Kari".into()));
        assert_ne!(next, key(&view));
    }
}
