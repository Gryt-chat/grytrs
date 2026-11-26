//! `notification.ts`: the text is fixed here, so nothing a server sends is shown.

pub const KINDS: [&str; 5] = ["mention", "dm", "message", "approve", "friend"];

#[derive(Clone, Debug, PartialEq)]
pub struct Alert {
    pub title: String,
    pub body: String,
    /// Lets the phone tell which of its servers this came from.
    pub tag: String,
    /// Sealed by the server to the phone, passed through unread; the text above is the fallback.
    pub preview: Option<String>,
}

/// `/^[A-Za-z0-9_-]{40,2048}$/`: base64url of the sealed preview. Its shape only.
pub fn preview_shape(s: &str) -> bool {
    (40..=2048).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// None for a kind that isn't one of `KINDS`.
pub fn alert_for(kind: &str, tag: String, preview: Option<String>) -> Option<Alert> {
    let body = match kind {
        "mention" => "Someone mentioned you",
        "dm" => "New direct message",
        "message" => "New message",
        "approve" => "A device wants to open your messages. Tap to check it's you.",
        "friend" => "New friend request",
        _ => return None,
    };
    Some(Alert { title: "Gryt".into(), body: body.into(), tag, preview: preview.filter(|p| !p.is_empty()) })
}

#[derive(Debug, PartialEq)]
pub enum SendResult {
    Ok,
    /// `gone`: Apple or Google said the token will never work again.
    Failed { gone: bool, reason: String },
}
