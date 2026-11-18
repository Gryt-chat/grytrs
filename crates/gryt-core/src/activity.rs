//! `lib/richActivity.ts` and `@gryt/ui`'s `memberCard/gameCard.ts`: a game's
//! Rich Presence card, as the server checks and sends it on a member.
//!
//! The server drops every field it does not know, so a card never draws one.
//! `button_link` checks the URL again anyway, because a card from an older or
//! modified server still must not hand over a script or a file.

use serde::Deserialize;

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct RichActivity {
    /// `playing`, `listening`, `watching`, `competing` or `using`. Anything
    /// else reads as `playing`, the way the verb table falls back.
    #[serde(default, rename = "type")]
    pub kind: String,
    /// Always there. A card with no name is not sent at all.
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub details: Option<String>,
    #[serde(default)]
    pub state: Option<String>,
    /// Epoch milliseconds. The card counts up from it.
    #[serde(rename = "startedAt", alias = "started_at", default)]
    pub started_at: Option<i64>,
    #[serde(default)]
    pub party: Option<Party>,
    /// Two at most, each an http or https link to a public host.
    #[serde(default)]
    pub buttons: Option<Vec<Button>>,
    /// The game's Discord application id, for an icon.
    #[serde(rename = "appId", alias = "app_id", default)]
    pub app_id: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Party {
    #[serde(default)]
    pub size: u32,
    #[serde(default)]
    pub max: Option<u32>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Button {
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub url: String,
}

/// `VERB`: what the card says above the name.
pub fn card_heading(kind: &str) -> &'static str {
    match kind {
        "listening" => "Listening to",
        "watching" => "Watching",
        "competing" => "Competing in",
        "using" => "Using",
        _ => "Playing",
    }
}

/// Minutes and seconds, with hours once there are any. Nothing for a start in
/// the future, or none at all.
pub fn elapsed(started_at: Option<i64>, now_ms: i64) -> Option<String> {
    let started = started_at?;
    if started > now_ms {
        return None;
    }
    let total = (now_ms - started) / 1000;
    let (h, m, s) = (total / 3600, (total % 3600) / 60, total % 60);
    Some(if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    })
}

/// `partyText`.
pub fn party_text(party: Option<&Party>) -> Option<String> {
    let party = party?;
    Some(match party.max {
        Some(max) => format!("{} of {max}", party.size),
        None => format!("{} in party", party.size),
    })
}

/// Mirrored icons, never Discord's CDN. Nothing with no id, so nothing is
/// drawn.
/// `GameBand`'s party line, which says "in party" even with a size limit, unlike the member list's.
pub fn band_party_text(party: &Party) -> String {
    match party.max {
        Some(max) => format!("{} of {max} in party", party.size),
        None => format!("{} in party", party.size),
    }
}

pub fn game_icon_url(app_id: Option<&str>) -> Option<String> {
    let id = app_id?;
    if id.is_empty() || id.len() > 32 || !id.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some(format!(
        "https://cdn.jsdelivr.net/gh/Gryt-chat/rich-presence@main/icons/{id}.avif"
    ))
}

/// A button's link and the host to show beside it.
pub fn button_link(url: &str) -> Option<(String, String)> {
    let (scheme, rest) = url.split_once("://")?;
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    // No userinfo: `https://user:pass@host` is a different host from the one
    // the label claims.
    if authority.contains('@') {
        return None;
    }
    let host = match authority.rsplit_once(':') {
        Some((name, port)) if port.chars().all(|c| c.is_ascii_digit()) => name,
        _ => authority,
    };
    if host.is_empty() {
        return None;
    }
    Some((
        url.to_string(),
        host.strip_prefix("www.").unwrap_or(host).to_string(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_verb_falls_back_to_playing() {
        assert_eq!(card_heading("listening"), "Listening to");
        assert_eq!(card_heading("competing"), "Competing in");
        assert_eq!(card_heading("playing"), "Playing");
        assert_eq!(card_heading("something else"), "Playing");
    }

    #[test]
    fn the_clock_takes_hours_only_when_there_are_any() {
        let now = 1_000_000_000;
        assert_eq!(elapsed(Some(now - 65_000), now).as_deref(), Some("1:05"));
        assert_eq!(
            elapsed(Some(now - 3_725_000), now).as_deref(),
            Some("1:02:05")
        );
        assert_eq!(elapsed(Some(now), now).as_deref(), Some("0:00"));
        // A start in the future, and none at all.
        assert_eq!(elapsed(Some(now + 1000), now), None);
        assert_eq!(elapsed(None, now), None);
    }

    #[test]
    fn a_party_reads_as_a_fraction_or_a_count() {
        assert_eq!(
            party_text(Some(&Party { size: 2, max: Some(5) })).as_deref(),
            Some("2 of 5")
        );
        assert_eq!(
            party_text(Some(&Party { size: 3, max: None })).as_deref(),
            Some("3 in party")
        );
        assert_eq!(party_text(None), None);
    }

    #[test]
    fn the_icon_is_mirrored_and_only_for_a_snowflake() {
        assert_eq!(
            game_icon_url(Some("356875570916753438")).as_deref(),
            Some("https://cdn.jsdelivr.net/gh/Gryt-chat/rich-presence@main/icons/356875570916753438.avif")
        );
        assert_eq!(game_icon_url(Some("not-an-id")), None);
        assert_eq!(game_icon_url(None), None);
        assert_eq!(band_party_text(&Party { size: 2, max: Some(8) }), "2 of 8 in party");
        assert_eq!(band_party_text(&Party { size: 3, max: None }), "3 in party");
    }

    #[test]
    fn a_button_only_links_somewhere_a_browser_should_go() {
        assert_eq!(
            button_link("https://www.factorio.com/mods"),
            Some((
                "https://www.factorio.com/mods".to_string(),
                "factorio.com".to_string()
            ))
        );
        assert_eq!(button_link("javascript:alert(1)"), None);
        assert_eq!(button_link("file:///etc/passwd"), None);
        // Credentials in the URL hide the real host behind the label.
        assert_eq!(button_link("https://user:pass@evil.example/x"), None);
    }
}
