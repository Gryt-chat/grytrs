//! `storage/storageApi.ts`: what the server says about the space its files take.

use serde::Deserialize;

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct File {
    pub file_id: String,
    #[serde(default)]
    pub original_name: Option<String>,
    #[serde(default)]
    pub mime: Option<String>,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub uploader: Option<String>,
    #[serde(default)]
    pub uploader_nickname: Option<String>,
    #[serde(default)]
    pub uploader_avatar_file_id: Option<String>,
    #[serde(default)]
    pub conversation_id: String,
    #[serde(default)]
    pub message_id: String,
    #[serde(default)]
    pub thread_id: Option<String>,
    #[serde(default)]
    pub thread_title: Option<String>,
    #[serde(default)]
    pub channel_name: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Channel {
    pub conversation_id: String,
    #[serde(default)]
    pub channel_name: Option<String>,
    #[serde(default)]
    pub files: u64,
    #[serde(default)]
    pub bytes: u64,
}

/// `storage:overview`.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Overview {
    #[serde(default)]
    pub used: u64,
    #[serde(rename = "byKind", default)]
    pub by_kind: std::collections::BTreeMap<String, u64>,
    #[serde(default)]
    pub limit: Option<u64>,
    #[serde(default)]
    pub channels: Vec<Channel>,
    #[serde(default)]
    pub files: Vec<File>,
}

/// `Meter`'s tone for how full something is: warning from 75%, danger from 90%.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Primary,
    Warning,
    Danger,
}

pub fn tone(pct: f32) -> Tone {
    if pct >= 90.0 {
        Tone::Danger
    } else if pct >= 75.0 {
        Tone::Warning
    } else {
        Tone::Primary
    }
}

/// How full, out of 100. No limit, or nothing counted, is an empty bar.
pub fn percent(used: Option<u64>, limit: Option<u64>) -> f32 {
    match (used, limit) {
        (Some(u), Some(l)) if l > 0 => (u as f32 / l as f32 * 100.0).min(100.0),
        _ => 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_the_server_sends() {
        let v = serde_json::json!({ "used": 2048, "byKind": { "uploads": 2000, "avatars": 48 }, "limit": null,
            "channels": [{ "conversation_id": "c1", "channel_name": "general", "files": 2, "bytes": 2000 }],
            "files": [{ "file_id": "f1", "original_name": "a.png", "mime": "image/png", "size": 2000, "created_at": "2026-11-01T00:00:00Z",
                "uploader": "u1", "uploader_nickname": "Kari", "uploader_avatar_file_id": null, "conversation_id": "c1", "message_id": "m1",
                "thread_id": null, "thread_title": null, "channel_name": "general" }] });
        let o: Overview = serde_json::from_value(v).unwrap();
        assert_eq!((o.used, o.limit, o.by_kind["uploads"]), (2048, None, 2000));
        assert_eq!(o.channels[0].channel_name.as_deref(), Some("general"));
        assert_eq!(o.files[0].uploader_nickname.as_deref(), Some("Kari"));
    }

    #[test]
    fn meter_tone_and_percent() {
        assert_eq!(tone(74.9), Tone::Primary);
        assert_eq!(tone(75.0), Tone::Warning);
        assert_eq!(tone(90.0), Tone::Danger);
        assert_eq!(percent(Some(50), Some(200)), 25.0);
        assert_eq!(percent(Some(500), Some(200)), 100.0);
        assert_eq!(percent(None, Some(200)), 0.0);
        assert_eq!(percent(Some(5), None), 0.0);
    }
}
