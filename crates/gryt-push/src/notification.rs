pub const KINDS: [&str; 5] = ["mention", "dm", "message", "approve", "friend"];

#[derive(Clone, Debug, PartialEq)]
pub struct Alert {
    pub title: String,
    pub body: String,
    pub tag: String,
    pub preview: Option<String>,
}

pub fn preview_shape(s: &str) -> bool {
    (40..=2048).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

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
    Failed { gone: bool, reason: String },
}
