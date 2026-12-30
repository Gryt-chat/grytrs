use crate::lang::{Msg, msg, tr};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct Webhook {
    #[serde(default)]
    pub webhook_id: String,
    #[serde(default)]
    pub token: String,
    #[serde(default)]
    pub channel_id: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub avatar_file_id: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct List {
    #[serde(default)]
    pub items: Vec<Webhook>,
}

pub fn is_text(kind: &str) -> bool {
    kind == "text"
}

pub fn create_target<'a>(text_channel_ids: &[&'a str]) -> Option<&'a str> {
    text_channel_ids.first().copied()
}

pub const NEW_NAME: Msg = msg("New Webhook");

pub fn create_body(channel_id: &str) -> String {
    serde_json::json!({ "channel_id": channel_id, "display_name": tr(NEW_NAME) }).to_string()
}

pub fn url(webhook: &Webhook, http_base: &str) -> String {
    match webhook.url.as_deref() {
        Some(url) if !url.is_empty() => url.to_string(),
        _ => format!(
            "{http_base}/api/webhooks/{}/{}",
            webhook.webhook_id, webhook.token
        ),
    }
}

pub const NAME_DEBOUNCE_MS: u64 = 600;

pub fn name_to_save(typed: &str, current: &str) -> Option<String> {
    let trimmed = typed.trim();
    (!trimmed.is_empty() && trimmed != current).then(|| trimmed.to_string())
}

pub fn merge(old: &serde_json::Value, answered: &serde_json::Value) -> serde_json::Value {
    let mut out = old.clone();
    if let (Some(into), Some(from)) = (out.as_object_mut(), answered.as_object()) {
        for (key, value) in from {
            into.insert(key.clone(), value.clone());
        }
    }
    out
}

pub fn fallback_letter(name: &str) -> String {
    name.chars().next().map(String::from).unwrap_or_else(|| "W".to_string())
}

// Uploads a picture for a webhook and gives back its id, or what to say when it didn't work.
pub async fn upload_avatar(base: &str, token: &str, name: &str, mime: &str, bytes: &[u8]) -> Result<String, String> {
    let failed = || tr(AVATAR_FAILED).to_string();
    if !AVATAR_TYPES.contains(&mime) {
        return Err(failed());
    }
    let boundary = crate::http::boundary();
    let form = crate::http::multipart(&[], "file", name, mime, bytes, &boundary);
    let body = crate::http::Body { content_type: &format!("multipart/form-data; boundary={boundary}"), bytes: &form };
    let r = crate::http::send("POST", &format!("{base}/api/uploads/webhook-avatar"), 64 * 1024, Some(token), Some(&body)).await.map_err(|_| failed())?;
    if r.status == 404 {
        return Err(tr(AVATAR_NEEDS_UPDATE).to_string());
    }
    let data: serde_json::Value = serde_json::from_slice(&r.body).unwrap_or_default();
    match data["fileId"].as_str() {
        Some(id) if (200..300).contains(&r.status) => Ok(id.to_string()),
        _ => Err(data["message"].as_str().filter(|m| !m.is_empty()).map_or_else(failed, crate::lang::server)),
    }
}

pub fn channel_option(name: &str) -> String {
    format!("# {name}")
}

pub const AVATAR_TYPES: [&str; 4] = ["image/png", "image/jpeg", "image/webp", "image/gif"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Line {
    NoTextChannels,
    Loading,
    NoWebhooks,
}

pub fn lines(text_channels: usize, loading: bool, webhooks: usize) -> Vec<Line> {
    let mut out = Vec::new();
    if text_channels == 0 {
        out.push(Line::NoTextChannels);
    }
    if loading && webhooks == 0 {
        out.push(Line::Loading);
    }
    if !loading && webhooks == 0 {
        out.push(Line::NoWebhooks);
    }
    out
}

impl Line {
    pub fn text(self) -> &'static str {
        match self {
            Line::NoTextChannels => tr(NO_TEXT_CHANNELS),
            Line::Loading => LOADING,
            Line::NoWebhooks => tr(NO_WEBHOOKS),
        }
    }
}

pub const INTRO: Msg = msg("Webhooks let external services post messages into your channels. Each webhook gets a unique URL that can be used to send messages.");
pub const HEADING: Msg = msg("Webhooks");
pub const CREATE: Msg = msg("Create webhook");
pub const NO_TEXT_CHANNELS: Msg = msg("No text channels available. Create a text channel first.");
pub const LOADING: &str = "Loading...";
pub const NO_WEBHOOKS: Msg = msg("No webhooks yet.");
pub const NAME: Msg = msg("Name");
pub const NAME_PLACEHOLDER: Msg = msg("Webhook name");
pub const CHANNEL: Msg = msg("Channel");
pub const CHANNEL_PLACEHOLDER: Msg = msg("Select channel");
pub const AVATAR_TIP: Msg = msg("Click to change avatar");
pub const COPY_TIP: Msg = msg("Copy webhook URL");
pub const DELETE_TIP: Msg = msg("Delete webhook");

pub const CREATED: Msg = msg("Webhook created");
pub const CREATE_FAILED: Msg = msg("Failed to create webhook");
pub const DELETED: Msg = msg("Webhook deleted");
pub const DELETE_FAILED: Msg = msg("Failed to delete webhook");
pub const LOAD_FAILED: Msg = msg("Failed to load webhooks");
pub const SAVE_FAILED: Msg = msg("Failed to save webhook");
pub const AVATAR_UPDATED: Msg = msg("Avatar updated");
pub const AVATAR_FAILED: Msg = msg("Failed to upload avatar");
pub const AVATAR_NEEDS_UPDATE: Msg = msg("This server needs an update before you can change a webhook's avatar.");
pub const COPIED: Msg = msg("Webhook URL copied");
pub const COPY_FAILED: Msg = msg("Failed to copy");

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn hook(id: &str) -> Webhook {
        Webhook {
            webhook_id: id.into(),
            token: "tok".into(),
            channel_id: "c-1".into(),
            display_name: "Deploys".into(),
            avatar_file_id: None,
            url: None,
        }
    }

    #[test]
    fn only_a_text_channel_takes_a_webhook() {
        assert!(is_text("text"));
        assert!(!is_text("voice"));
        assert!(!is_text("forum"));
        assert!(!is_text(""));
    }

    #[test]
    fn a_new_webhook_lands_in_the_first_text_channel() {
        assert_eq!(create_target(&["c-1", "c-2"]), Some("c-1"));
        assert_eq!(create_target(&[]), None);
    }

    #[test]
    fn the_create_body_is_the_channel_and_a_placeholder_name() {
        let body: serde_json::Value = serde_json::from_str(&create_body("c-1")).expect("json");
        assert_eq!(body["channel_id"], "c-1");
        assert_eq!(body["display_name"], tr(NEW_NAME));
    }

    #[test]
    fn the_url_is_built_from_the_id_and_token_when_the_server_sends_none() {
        assert_eq!(
            url(&hook("w-1"), "https://chat.example"),
            "https://chat.example/api/webhooks/w-1/tok"
        );
    }

    #[test]
    fn a_url_the_server_sends_wins() {
        let mut w = hook("w-1");
        w.url = Some("https://hooks.example/w-1".into());
        assert_eq!(url(&w, "https://chat.example"), "https://hooks.example/w-1");
        w.url = Some(String::new());
        assert_eq!(url(&w, "https://b"), "https://b/api/webhooks/w-1/tok");
    }

    #[test]
    fn a_blank_name_never_saves() {
        assert_eq!(name_to_save("", "Deploys"), None);
        assert_eq!(name_to_save("   ", "Deploys"), None);
    }

    #[test]
    fn the_same_name_does_not_save_again() {
        assert_eq!(name_to_save("Deploys", "Deploys"), None);
        assert_eq!(name_to_save("  Deploys  ", "Deploys"), None);
    }

    #[test]
    fn a_new_name_saves_trimmed() {
        assert_eq!(name_to_save("  CI  ", "Deploys").as_deref(), Some("CI"));
    }

    #[test]
    fn what_the_patch_answered_wins_and_the_rest_stays() {
        let old = json!({ "webhook_id": "w-1", "display_name": "Deploys", "token": "tok" });
        let answered = json!({ "display_name": "CI" });
        let merged = merge(&old, &answered);
        assert_eq!(merged["display_name"], "CI");
        assert_eq!(merged["token"], "tok");
        assert_eq!(merged["webhook_id"], "w-1");
    }

    #[test]
    fn the_avatar_falls_back_to_a_letter() {
        assert_eq!(fallback_letter("Deploys"), "D");
        assert_eq!(fallback_letter(""), "W");
        assert_eq!(fallback_letter("\u{e9}vents"), "\u{e9}");
    }

    #[test]
    fn a_channel_option_is_written_with_a_hash() {
        assert_eq!(channel_option("general"), "# general");
    }

    #[test]
    fn no_text_channels_and_no_webhooks_show_together() {
        assert_eq!(
            lines(0, false, 0),
            vec![Line::NoTextChannels, Line::NoWebhooks]
        );
    }

    #[test]
    fn loading_only_shows_while_there_is_nothing_yet() {
        assert_eq!(lines(2, true, 0), vec![Line::Loading]);
        assert!(lines(2, true, 3).is_empty());
        assert!(lines(2, false, 3).is_empty());
    }

    #[test]
    fn the_loading_line_keeps_its_three_full_stops() {
        assert_eq!(Line::Loading.text(), "Loading...");
    }

    #[test]
    fn a_list_reads_the_wire_shape() {
        let list: List = serde_json::from_value(json!({
            "items": [{
                "webhook_id": "w-1",
                "token": "tok",
                "channel_id": "c-1",
                "display_name": "Deploys",
                "avatar_file_id": null
            }]
        }))
        .expect("list");
        assert_eq!(list.items.len(), 1);
        assert_eq!(list.items[0].avatar_file_id, None);
        assert_eq!(list.items[0].url, None);
    }
}
