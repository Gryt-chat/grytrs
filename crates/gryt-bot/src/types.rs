use serde::Deserialize;

use crate::Permission;

/// A file attached to a message.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Attachment {
    pub file_id: String,
    pub mime: Option<String>,
    /// Size in bytes.
    pub size: Option<f64>,
    /// The file name it was uploaded with.
    pub original_name: Option<String>,
    /// Width in pixels, for images and video.
    pub width: Option<f64>,
    /// Height in pixels, for images and video.
    pub height: Option<f64>,
    /// Whether the server made a thumbnail for it.
    pub has_thumbnail: bool,
}

/// A chat message in a channel or thread.
#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    /// The channel it was posted in.
    pub conversation_id: String,
    pub message_id: String,
    /// The sender's member id on this server, or "system" for a system message.
    pub sender_server_user_id: String,
    pub sender_nickname: Option<String>,
    pub text: Option<String>,
    pub attachments: Vec<Attachment>,
    /// When it was sent, as an ISO 8601 timestamp.
    pub created_at: String,
    /// When it was last edited, or None if it never was.
    pub edited_at: Option<String>,
    /// The message it replies to, if any.
    pub reply_to_message_id: Option<String>,
    /// Set for a reply inside a thread.
    pub thread_id: Option<String>,
    /// True for a server notice like someone joining, which has no real sender.
    pub is_system: bool,
    /// True when this bot sent it. These never reach events or commands.
    pub is_own: bool,
}

/// Someone in the server's member list, bots included.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Member {
    /// Their member id on this server.
    pub server_user_id: String,
    pub nickname: String,
    pub role: String,
    /// One of `online`, `in_voice`, `afk` or `offline`.
    pub status: String,
    pub avatar_file_id: Option<String>,
}

/// A thread hanging off a message.
#[derive(Debug, Clone, PartialEq)]
pub struct ThreadSummary {
    pub thread_id: String,
    pub conversation_id: String,
    /// The message the thread was started on.
    pub root_message_id: String,
    pub title: Option<String>,
    pub reply_count: u64,
    /// One of `open`, `solved` or `closed`.
    pub status: String,
    /// When the last reply came in, as an ISO 8601 timestamp.
    pub last_message_at: String,
}

/// One message found by `GrytBot::search`.
#[derive(Debug, Clone, PartialEq)]
pub struct SearchHit {
    pub conversation_id: String,
    pub message_id: String,
    pub thread_id: Option<String>,
    pub sender_server_user_id: String,
    pub sender_nickname: Option<String>,
    /// When it was sent, as an ISO 8601 timestamp.
    pub created_at: String,
    /// The matching part of the text.
    pub snippet: String,
}

/// A channel on the server.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Channel {
    pub id: String,
    pub name: String,
    /// `text` or `voice`.
    #[serde(rename = "type")]
    pub kind: String,
}

/// The server, and what this bot may do on it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ServerInfo {
    pub server_id: String,
    pub name: String,
    pub description: String,
    /// What this bot may do here.
    pub permissions: Vec<Permission>,
    /// The role this bot holds.
    pub role: String,
}
