//! `screenItems.ts`: which windows a member shares, and the tile ids the voice view keys them by.

use crate::protocol::{PublicClient, ScreenShare};

/// `screenItemId`: `screen:<id>` for the first window, `screen:<id>#<n>` for the rest.
pub fn screen_item_id(client_id: &str, index: usize) -> String {
    if index == 0 { format!("screen:{client_id}") } else { format!("screen:{client_id}#{index}") }
}

/// `parseScreenItem`: the client id and window index, or None for an id that isn't a screen.
pub fn parse_screen_item(id: &str) -> Option<(&str, usize)> {
    let rest = id.strip_prefix("screen:")?;
    match rest.rfind('#') {
        Some(at) => match rest[at + 1..].parse::<usize>() {
            Ok(n) if n > 0 => Some((&rest[..at], n)),
            _ => Some((rest, 0)),
        },
        None => Some((rest, 0)),
    }
}

/// `shareOf`: window `i` of what `client` shares. The first is the old single pair plus the list's name.
pub fn share_of(client: &PublicClient, i: usize) -> ScreenShare {
    if i > 0 {
        return client.screen_shares.get(i).cloned().unwrap_or_default();
    }
    ScreenShare {
        video_stream_id: client.screen_share_video_stream_id.clone(),
        audio_stream_id: client.screen_share_audio_stream_id.clone(),
        name: client.screen_shares.first().and_then(|s| s.name.clone()),
    }
}

/// `shareCount`: none unless sharing with a stream id, then every window in the list, at least one.
pub fn share_count(client: &PublicClient) -> usize {
    if !client.screen_share_enabled || client.screen_share_video_stream_id.is_empty() {
        return 0;
    }
    client.screen_shares.len().max(1)
}

/// The own transport's track for window `i`. The sender names each stream `gryt-video:<track>`, so a
/// window keeps its track when one before it stops; any other id falls back to its place in the list.
pub fn track_of(share: &ScreenShare, i: usize) -> u8 {
    share.video_stream_id.strip_prefix("gryt-video:").and_then(|t| t.parse().ok()).filter(|t| *t > 0).unwrap_or((i + 1).min(255) as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sharing(windows: &[&str]) -> PublicClient {
        PublicClient {
            screen_share_enabled: true,
            screen_share_video_stream_id: "gryt-video:1".into(),
            screen_shares: windows
                .iter()
                .enumerate()
                .map(|(i, n)| ScreenShare { video_stream_id: format!("gryt-video:{}", i + 1), audio_stream_id: String::new(), name: Some(n.to_string()) })
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn a_window_keeps_the_track_its_stream_names() {
        let share = |id: &str| ScreenShare { video_stream_id: id.into(), ..Default::default() };
        assert_eq!(track_of(&share("gryt-video:3"), 1), 3);
        assert_eq!(track_of(&share("abc-webrtc-id"), 1), 2);
        assert_eq!(track_of(&share("gryt-video:0"), 0), 1);
    }

    #[test]
    fn item_ids_round_trip_and_a_bad_index_means_the_first_window() {
        assert_eq!(screen_item_id("c1", 0), "screen:c1");
        assert_eq!(screen_item_id("c1", 2), "screen:c1#2");
        assert_eq!(parse_screen_item("screen:c1#2"), Some(("c1", 2)));
        assert_eq!(parse_screen_item("screen:c1"), Some(("c1", 0)));
        assert_eq!(parse_screen_item("screen:c1#0"), Some(("c1#0", 0)));
        assert_eq!(parse_screen_item("screen:a#b#3"), Some(("a#b", 3)));
        assert_eq!(parse_screen_item("c1"), None);
    }

    #[test]
    fn counts_and_windows_follow_the_server_record() {
        assert_eq!(share_count(&PublicClient::default()), 0);
        let one = PublicClient { screen_share_enabled: true, screen_share_video_stream_id: "v".into(), ..Default::default() };
        assert_eq!(share_count(&one), 1, "an older server sends the pair without a list");
        let two = sharing(&["Screen 1", "Notes"]);
        assert_eq!(share_count(&two), 2);
        assert_eq!(share_of(&two, 0).name.as_deref(), Some("Screen 1"));
        assert_eq!(share_of(&two, 1).video_stream_id, "gryt-video:2");
        assert_eq!(share_of(&two, 5), ScreenShare::default());
        let off = PublicClient { screen_share_enabled: false, ..sharing(&["Screen 1"]) };
        assert_eq!(share_count(&off), 0);
    }
}
