use std::time::Duration;

use serde::Deserialize;

use crate::http::{self, status_text};

const RELEASES_CAP: usize = 8 << 20;

#[derive(Deserialize)]
struct Tagged {
    #[serde(default)]
    tag_name: String,
    #[serde(default)]
    draft: bool,
}

/// One GitHub API GET, failing on anything but 200 as Go's "github returned <status>".
pub fn github_json(url: &str, limit: Duration) -> Result<Vec<u8>, String> {
    let res = http::block_on(limit, gryt_core::http::get(url, RELEASES_CAP))?;
    if res.status != 200 {
        return Err(format!("github returned {}", status_text(res.status)));
    }
    Ok(res.body)
}

/// updater.LatestServerRelease: the newest published server tag on this channel.
pub fn latest_server_release(beta: bool, limit: Duration) -> Result<String, String> {
    if beta {
        let body = github_json("https://api.github.com/repos/Gryt-chat/server/releases?per_page=10", limit)?;
        let list: Vec<Tagged> = serde_json::from_slice(&body).map_err(|e| e.to_string())?;
        return list
            .into_iter()
            .find(|r| !r.draft)
            .map(|r| r.tag_name)
            .ok_or_else(|| "no published server release found".into());
    }
    let body = github_json("https://api.github.com/repos/Gryt-chat/server/releases/latest", limit)?;
    serde_json::from_slice::<Tagged>(&body).map(|r| r.tag_name).map_err(|e| e.to_string())
}

fn parse(version: &str) -> ([i64; 3], String) {
    let mut version = version.trim();
    version = version.strip_prefix('v').unwrap_or(version);
    let (version, pre) = match version.find(['-', '+']) {
        Some(i) => (&version[..i], version[i + 1..].to_string()),
        None => (version, String::new()),
    };
    let mut out = [0; 3];
    for (i, part) in version.splitn(3, '.').enumerate() {
        out[i] = part.parse().unwrap_or(0);
    }
    (out, pre)
}

/// updater.Newer: a release beats its own prerelease; a dev build is never behind.
pub fn newer(have: &str, want: &str) -> bool {
    if have.is_empty() || have == "dev" || want.is_empty() {
        return false;
    }
    let ((h, h_pre), (w, w_pre)) = (parse(have), parse(want));
    if w != h {
        return w > h;
    }
    !h_pre.is_empty() && w_pre.is_empty()
}

#[cfg(test)]
mod tests {
    use super::newer;

    #[test]
    fn newer_matches_go() {
        assert!(newer("1.2.3", "v1.2.4"));
        assert!(newer("v1.2.3-beta.1", "1.2.3"));
        assert!(!newer("1.2.3", "1.2.3-beta.2"));
        assert!(!newer("1.10.0", "1.9.9"));
        assert!(!newer("dev", "9.9.9"));
        assert!(newer("1.2", "1.2.1"));
    }
}
