use serde::Serialize;

use crate::bug_report::cap_utf16;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NowPlaying {
    pub key: String,
    pub player: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
}

pub struct MacPlayer {
    pub app: &'static str,
    pub key: &'static str,
    pub name: &'static str,
}

pub const MAC_PLAYERS: [MacPlayer; 2] = [
    MacPlayer { app: "Spotify", key: "app:spotify", name: "Spotify" },
    MacPlayer { app: "Music", key: "app:music", name: "Apple Music" },
];

pub const POLL_MS: u64 = 15_000;
pub const SEPARATOR: char = '\u{1f}';

pub fn mac_script(app: &str) -> String {
    format!(
        "\nif application \"{app}\" is running then\n  tell application \"{app}\"\n    if player state is playing then\n      return (name of current track) & (character id 31) & (artist of current track) & (character id 31) & (album of current track)\n    end if\n  end tell\nend if\nreturn \"\""
    )
}

pub fn clean(value: &str, max: usize) -> Option<String> {
    let text: String = value.chars().map(|c| if (c as u32) < 32 || c as u32 == 127 { ' ' } else { c }).collect();
    let text = cap_utf16(text.trim(), max);
    (!text.is_empty()).then(|| text.to_string())
}

pub fn parse_mac(player: &MacPlayer, stdout: &str) -> Option<NowPlaying> {
    let mut parts = stdout.trim().split(SEPARATOR);
    let title = clean(parts.next()?, 128)?;
    let artist = parts.next().and_then(|a| clean(a, 128));
    let album = parts.next().and_then(|a| clean(a, 128));
    Some(NowPlaying { key: player.key.into(), player: player.name.into(), title, artist, album })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_playing_track_has_title_artist_and_album() {
        let got = parse_mac(&MAC_PLAYERS[0], "Song\u{1f}Band\u{1f}Record\n").unwrap();
        assert_eq!(got, NowPlaying { key: "app:spotify".into(), player: "Spotify".into(), title: "Song".into(), artist: Some("Band".into()), album: Some("Record".into()) });
        assert_eq!(serde_json::to_value(&got).unwrap()["player"], "Spotify");
    }

    #[test]
    fn nothing_playing_or_no_title_is_nothing() {
        assert_eq!(parse_mac(&MAC_PLAYERS[1], ""), None);
        assert_eq!(parse_mac(&MAC_PLAYERS[1], "\u{1f}Band\u{1f}Record"), None);
    }

    #[test]
    fn empty_fields_are_left_out_of_the_json() {
        let got = parse_mac(&MAC_PLAYERS[1], "Song\u{1f}\u{1f}  ").unwrap();
        assert_eq!((got.artist.clone(), got.album.clone()), (None, None));
        assert_eq!(serde_json::to_value(&got).unwrap(), serde_json::json!({ "key": "app:music", "player": "Apple Music", "title": "Song" }));
    }

    #[test]
    fn control_characters_become_spaces_and_lines_are_capped() {
        assert_eq!(clean("a\tb\u{7f}c", 128).as_deref(), Some("a b c"));
        assert_eq!(clean("  \n ", 128), None);
        assert_eq!(clean(&"x".repeat(200), 128).map(|s| s.len()), Some(128));
    }
}
