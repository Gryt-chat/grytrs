use serde::Deserialize;

use crate::lang::{Msg, msg, tr};

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Gif {
    // The page that's posted, and the id of a small moving picture the server fetches.
    pub page: String,
    pub picture: String,
    pub width: u32,
    pub height: u32,
    // The whole one, as it's shown once it's posted.
    #[serde(default)]
    pub big: String,
    #[serde(default, rename = "bigWidth")]
    pub big_width: u32,
    #[serde(default, rename = "bigHeight")]
    pub big_height: u32,
    #[serde(default)]
    pub alt: String,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Found {
    pub gifs: Vec<Gif>,
    pub next: Option<usize>,
}

pub const SEARCH: Msg = msg("Search GIPHY");
pub const FAVORITES: Msg = msg("Favorites");
pub const TRENDING: Msg = msg("Trending");
pub const ADD: Msg = msg("Add to favorites");
pub const REMOVE: Msg = msg("Remove from favorites");
pub const BY: &str = "Powered by GIPHY";
// What's searched for, and what the button says.
pub const IDEAS: [(&str, Msg); 6] = [("laugh", msg("Laugh")), ("facepalm", msg("Facepalm")), ("yes", msg("Yes")), ("applause", msg("Applause")), ("party", msg("Party")), ("crying", msg("Crying"))];

pub const SETTING: Msg = msg("Gifs");
pub const SETTING_NOTE: Msg = msg("Lets everyone search for gifs in chat. They come from GIPHY through this server, so GIPHY doesn\u{2019}t see who is searching.");
pub const STEPS: [Msg; 3] = [msg("Open GIPHY for developers and make an account"), msg("Create an app there, choose API, and copy its key"), msg("Paste the key here")];
pub const DEVELOPERS: &str = "https://developers.giphy.com/dashboard/";
pub const KEY: Msg = msg("GIPHY key");
pub const ON: Msg = msg("Gifs are on");
pub const LIMIT: Msg = msg("A new key allows 100 searches an hour for the whole server.");
pub const BY_HOST: Msg = msg("Gifs come with this server.");

pub fn looks_right(key: &str) -> bool {
    (16..=200).contains(&key.len()) && key.chars().all(|c| c.is_ascii_alphanumeric())
}

pub fn trouble(code: &str) -> &'static str {
    match code {
        "bad_key" => tr("GIPHY doesn\u{2019}t accept this server\u{2019}s key."),
        "busy" | "enough" | "rate_limited" => tr("That\u{2019}s a lot of gif searches. Try again in a while."),
        "full" => tr("You have 200 favorite gifs. Remove one to add another."),
        _ => tr("Couldn\u{2019}t reach GIPHY."),
    }
}

pub fn address(base: &str, words: &str, from: usize) -> String {
    let words = crate::invites::encode_uri_component(words);
    format!("{base}/api/gifs?q={words}&from={from}")
}

// All of them, or one to add or remove.
pub fn favorites_address(base: &str, page: Option<&str>) -> String {
    let page = page.map(|p| format!("?page={}", crate::invites::encode_uri_component(p))).unwrap_or_default();
    format!("{base}/api/gifs/favorites{page}")
}

// Favorites are Giphy's, as the search is.
pub fn can_keep(url: &str) -> bool {
    crate::links::is_gif(url) && crate::links::hostname_of(url).to_lowercase().trim_start_matches("www.") == "giphy.com"
}

pub fn read(status: u16, body: &[u8]) -> Result<Found, String> {
    if status == 200 {
        return serde_json::from_slice(body).map_err(|_| "unreadable".into());
    }
    let said: Option<serde_json::Value> = serde_json::from_slice(body).ok();
    Err(said.and_then(|v| v["error"].as_str().map(String::from)).unwrap_or_default())
}

// Each goes in the column that is shortest so far. Heights are for a column this wide.
pub fn columns(gifs: &[Gif], count: usize, wide: f32, gap: f32) -> Vec<Vec<(usize, f32)>> {
    let mut all = vec![(0.0f32, Vec::new()); count];
    for (n, g) in gifs.iter().enumerate() {
        let tall = (wide * g.height as f32 / g.width.max(1) as f32).clamp(60.0, wide * 2.0).round();
        let Some(least) = (0..count).min_by(|a, b| all[*a].0.total_cmp(&all[*b].0)) else { break };
        all[least].0 += tall + gap;
        all[least].1.push((n, tall));
    }
    all.into_iter().map(|c| c.1).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_are_read_and_refusals_name_themselves() {
        let body = br#"{"gifs":[{"page":"https://giphy.com/gifs/owl-1","picture":"lp-1","width":200,"height":100,"alt":"Owl"}],"next":24}"#;
        let found = read(200, body).unwrap();
        assert_eq!((found.gifs[0].picture.as_str(), found.next), ("lp-1", Some(24)));
        assert_eq!(read(502, br#"{"error":"bad_key"}"#), Err("bad_key".into()));
        assert_eq!(read(500, b"oops"), Err(String::new()));
        assert_eq!(address("https://a.example", "owl & cat", 24), "https://a.example/api/gifs?q=owl%20%26%20cat&from=24");
    }

    #[test]
    fn favorites_have_an_address_each_and_come_from_giphy() {
        assert_eq!(favorites_address("https://a.example", None), "https://a.example/api/gifs/favorites");
        assert_eq!(favorites_address("https://a.example", Some("https://giphy.com/gifs/owl-1")), "https://a.example/api/gifs/favorites?page=https%3A%2F%2Fgiphy.com%2Fgifs%2Fowl-1");
        assert_eq!(read(200, br#"{"gifs":[]}"#), Ok(Found::default()));
        assert!(can_keep("https://giphy.com/gifs/owl-1") && !can_keep("https://tenor.com/view/owl-1") && !can_keep("https://giphy.com/"));
    }

    #[test]
    fn gifs_fill_the_shortest_column() {
        let gif = |height| Gif { page: String::new(), picture: String::new(), width: 100, height, big: String::new(), big_width: 0, big_height: 0, alt: String::new() };
        let got = columns(&[gif(200), gif(100), gif(50), gif(100), gif(9000)], 2, 100.0, 10.0);
        assert_eq!(got, [vec![(0, 200.0), (4, 200.0)], vec![(1, 100.0), (2, 60.0), (3, 100.0)]]);
    }
}
