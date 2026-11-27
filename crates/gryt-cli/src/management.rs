//! internal/management: a server's local management API, on loopback with a bearer token.

use std::time::Duration;

use serde::Deserialize;

use crate::config::Profile;
use crate::http::{block_on, status_text};

#[derive(Deserialize, Clone, Default, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub display_name: String,
    pub description: String,
    pub join_policy: String,
    pub discoverable: bool,
    #[serde(rename = "lanOpen")]
    pub lan_open: bool,
    pub profanity_mode: String,
    pub profanity_censor_style: String,
    pub upload_max_bytes: i64,
    pub avatar_max_bytes: i64,
    pub emoji_max_bytes: i64,
}

pub enum Error {
    Unsupported,
    Unreachable,
    Other(String),
}

impl Error {
    /// settingsErrorText.
    pub fn text(&self) -> String {
        match self {
            Error::Unsupported => "This server has no management API. Run gryt pull to move it onto a newer image.".into(),
            Error::Unreachable => "The server is not answering.".into(),
            Error::Other(e) => e.clone(),
        }
    }
}

/// GET, or PATCH with one key, against /management/settings.
pub fn call(p: &Profile, patch: Option<serde_json::Value>, limit: Duration) -> Result<Settings, Error> {
    if p.admin_port == 0 || p.admin_token.is_empty() {
        return Err(Error::Unsupported);
    }
    let url = format!("http://127.0.0.1:{}/management/settings", p.admin_port);
    let bytes = patch.map(|v| v.to_string().into_bytes());
    let body = bytes.as_ref().map(|b| gryt_core::http::Body { content_type: "application/json", bytes: b });
    let method = if body.is_some() { "PATCH" } else { "GET" };
    let res = block_on(limit, gryt_core::http::send(method, &url, 1 << 20, Some(&p.admin_token), body.as_ref()))
        .map_err(|_| Error::Unreachable)?;
    match res.status {
        404 => Err(Error::Unsupported),
        401 => Err(Error::Other("the server rejected the management token; restart it so it picks up the current one".into())),
        200..=299 => serde_json::from_slice(&res.body).map_err(|e| Error::Other(e.to_string())),
        code => Err(Error::Other(format!("the server answered {}", status_text(code)))),
    }
}
