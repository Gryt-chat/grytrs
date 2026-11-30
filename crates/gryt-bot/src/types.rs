use serde::Deserialize;

use crate::Permission;

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Attachment {
    pub file_id: String,
    pub mime: Option<String>,
    pub size: Option<f64>,
    pub original_name: Option<String>,
    pub width: Option<f64>,
    pub height: Option<f64>,
    pub has_thumbnail: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    pub conversation_id: String,
    pub message_id: String,
    pub sender_server_user_id: String,
    pub sender_nickname: Option<String>,
    pub text: Option<String>,
    pub attachments: Vec<Attachment>,
    pub created_at: String,
    pub edited_at: Option<String>,
    pub reply_to_message_id: Option<String>,
    pub thread_id: Option<String>,
    pub is_system: bool,
    pub is_own: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Member {
    pub server_user_id: String,
    pub nickname: String,
    pub role: String,
    pub status: String,
    pub avatar_file_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ThreadSummary {
    pub thread_id: String,
    pub conversation_id: String,
    pub root_message_id: String,
    pub title: Option<String>,
    pub reply_count: u64,
    pub status: String,
    pub last_message_at: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SearchHit {
    pub conversation_id: String,
    pub message_id: String,
    pub thread_id: Option<String>,
    pub sender_server_user_id: String,
    pub sender_nickname: Option<String>,
    pub created_at: String,
    pub snippet: String,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Channel {
    pub id: String,
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ServerInfo {
    pub server_id: String,
    pub name: String,
    pub description: String,
    pub permissions: Vec<Permission>,
    pub role: String,
}
