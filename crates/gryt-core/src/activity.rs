use crate::trf;
use crate::lang::tr;
use serde::Deserialize;

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct RichActivity {
    #[serde(default, rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub details: Option<String>,
    #[serde(default)]
    pub state: Option<String>,
    #[serde(rename = "startedAt", alias = "started_at", default)]
    pub started_at: Option<i64>,
    #[serde(default)]
    pub party: Option<Party>,
    #[serde(default)]
    pub buttons: Option<Vec<Button>>,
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

pub fn card_heading(kind: &str) -> &'static str {
    match kind {
        "listening" => tr("Listening to"),
        "watching" => tr("Watching"),
        "competing" => tr("Competing in"),
        "using" => tr("Using"),
        _ => tr("Playing"),
    }
}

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

pub fn party_text(party: Option<&Party>) -> Option<String> {
    let party = party?;
    Some(match party.max {
        Some(max) => trf!("{size} of {max}", size = party.size, max),
        None => trf!("{size} in party", size = party.size),
    })
}

pub fn band_party_text(party: &Party) -> String {
    match party.max {
        Some(max) => trf!("{size} of {max} in party", size = party.size, max),
        None => trf!("{size} in party", size = party.size),
    }
}

pub fn game_icon_url(app_id: Option<&str>, server: Option<(&str, bool)>) -> Option<String> {
    let id = app_id?;
    if id.is_empty() || id.len() > 32 || !id.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    match server {
        Some(("", _)) => None,
        Some((host, secure)) => {
            let scheme = if secure { "https" } else { "http" };
            Some(format!("{scheme}://{host}/api/link-preview/game-icon/{id}"))
        }
        None => Some(format!(
            "https://cdn.jsdelivr.net/gh/Gryt-chat/rich-presence@main/icons/{id}.avif"
        )),
    }
}

pub fn button_link(url: &str) -> Option<(String, String)> {
    let (scheme, rest) = url.split_once("://")?;
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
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
            game_icon_url(Some("356875570916753438"), None).as_deref(),
            Some("https://cdn.jsdelivr.net/gh/Gryt-chat/rich-presence@main/icons/356875570916753438.avif")
        );
        assert_eq!(
            game_icon_url(Some("356875570916753438"), Some(("gryt.example", true))).as_deref(),
            Some("https://gryt.example/api/link-preview/game-icon/356875570916753438")
        );
        assert_eq!(
            game_icon_url(Some("7"), Some(("127.0.0.1:5001", false))).as_deref(),
            Some("http://127.0.0.1:5001/api/link-preview/game-icon/7")
        );
        assert_eq!(game_icon_url(Some("7"), Some(("", true))), None);
        assert_eq!(game_icon_url(Some("not-an-id"), None), None);
        assert_eq!(game_icon_url(None, None), None);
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
        assert_eq!(button_link("https://user:pass@evil.example/x"), None);
    }
}
