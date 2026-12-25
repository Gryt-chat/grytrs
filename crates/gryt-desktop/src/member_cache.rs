use std::hash::{Hash, Hasher};

use gpui::{px, AnyElement, App, StyleRefinement, Styled};

use crate::{Row, Shared};

thread_local! {
    static MEMBERS: crate::view_cache::Cache = const { crate::view_cache::Cache::new("members-pane") };
}

pub fn rows_key(rows: &[Row], avatar_url: &dyn Fn(&str) -> Option<String>) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for m in rows {
        (&m.id, &m.name, &m.tag, &m.role, &m.presence, &m.avatar, &m.worn, m.avatar_video, &m.activity, avatar_url(&m.id)).hash(&mut h);
        format!("{:?}", (&m.banner, &m.game, &m.profile)).hash(&mut h);
    }
    rows.len().hash(&mut h);
    h.finish()
}

fn key(view: &Shared, zoom: f32, scrolled: i32) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    rows_key(&view.members, &|id| view.avatar_url(id)).hash(&mut h);
    for r in &view.roles {
        (&r.id, r.rank, &r.name, &r.color).hash(&mut h);
    }
    (&view.card, view.failed, crate::images::cache().loaded(), zoom.to_bits(), scrolled, crate::theme::generation(), crate::theme::is_light()).hash(&mut h);
    h.finish()
}

pub fn wrap(view: &Shared, content: AnyElement, zoom: f32, scroll: &gpui::ScrollHandle, cx: &mut App) -> AnyElement {
    let loading = view.members.is_empty() && !view.failed;
    let animating = crate::now_ms() < crate::ANIMATE_UNTIL.load(std::sync::atomic::Ordering::Relaxed);
    let live = loading || animating || crate::member_card::took_moving() || view.discord_bridge || view.panels.shown().next().is_some();
    let style = StyleRefinement::default().w(px(crate::SIDEBAR_WIDTH)).h_full().flex_none();
    MEMBERS.with(|c| c.wrap(content, key(view, zoom, f32::from(scroll.offset().y).round() as i32), live, Some(style), cx))
}

#[cfg(test)]
mod tests {
    use super::rows_key;
    use crate::Row;

    fn row(id: &str, presence: &str, level: f32) -> Row {
        Row {
            id: id.into(),
            name: id.into(),
            tag: None,
            role: "member".into(),
            presence: presence.into(),
            voice: None,
            level,
            target: level,
            avatar: None,
            worn: None,
            banner: None,
            avatar_video: false,
            activity: None,
            game: None,
            tier: String::new(),
            roles: Vec::new(),
            joined_ms: None,
            renames: (None, None),
            fingerprint: None,
            profile: gryt_core::card_generated::card_profile_for(&serde_json::Value::Null, id),
        }
    }

    #[test]
    fn the_key_follows_what_a_row_shows_and_not_the_voice_level() {
        let none = |_: &str| None;
        let quiet = [row("a", "online", 0.0), row("b", "offline", 0.0)];
        let loud = [row("a", "online", 0.9), row("b", "offline", 0.0)];
        assert_eq!(rows_key(&quiet, &none), rows_key(&loud, &none));
        let away = [row("a", "afk", 0.0), row("b", "offline", 0.0)];
        assert_ne!(rows_key(&quiet, &none), rows_key(&away, &none));
        assert_ne!(rows_key(&quiet, &none), rows_key(&quiet[..1], &none));
        let picture = |id: &str| (id == "a").then(|| "https://x/a.png".to_string());
        assert_ne!(rows_key(&quiet, &none), rows_key(&quiet, &picture));
    }
}
