use crate::lang::{Msg, msg, tr};
use serde_json::{json, Map, Value};

pub const MAX_ICON_BYTES: u64 = 25 * 1024 * 1024;


pub const NEEDS: &str = "manage_server";

pub const DISPLAY_NAME: Msg = msg("Display name");
pub const DISPLAY_NAME_PLACEHOLDER: Msg = msg("My Gryt Server");
pub const DESCRIPTION: Msg = msg("Description");
pub const DESCRIPTION_PLACEHOLDER: Msg = msg("A place to hang out");
pub const SAVING: Msg = msg("Saving\u{2026}");

pub const CLEAR_ICON: Msg = msg("Clear icon");
pub const CLEAR_ICON_TITLE: Msg = msg("Clear server icon?");
pub const CLEAR_ICON_NOTE: Msg = msg("This will remove the current server icon. You can upload a new one at any time.");
pub const PICTURE_SAVED: Msg = msg("Saved");
pub const PICTURE_FORMAT: Msg = msg("Use a PNG, JPEG, WebP, GIF or AVIF picture, or an MP4 or WebM video.");
pub const PICTURE_TOO_LARGE: Msg = msg("File too large (max 25MB).");
pub const COLOUR: Msg = msg("Colour");
pub const AUTOMATIC_COLOUR: Msg = msg("From the icon");
pub const BANNER_COLOUR: Msg = msg("Same as the banner");
pub const CUSTOM_COLOUR: Msg = msg("Custom\u{2026}");
pub const ON_THE_WEB: Msg = msg("On gryt.chat");
pub const IN_CHAT: Msg = msg("In chat");
pub const OPEN_IN_GRYT: Msg = msg("Open in Gryt");
pub const BACKGROUNDS: Msg = msg("Backgrounds");
pub const BANNER_NOTE: Msg = msg("Best at 1920 \u{d7} 550.");
pub const INVITE_BACKGROUND_NOTE: Msg = msg("Best at 4096 \u{d7} 1440 for a picture and 2560 \u{d7} 900 for a video. Narrow screens cut off the sides, so keep what matters in the middle.");
pub const PICTURE_LIMITS: Msg = msg("PNG, JPEG, WebP, GIF, AVIF, MP4 or WebM, up to 25 MB.");
pub const ICON_CLEARED: Msg = msg("Icon cleared");
pub const CLEAR_FAILED: Msg = msg("Failed to clear icon");
pub const ICON_UPDATED: Msg = msg("Icon updated");
pub const ICON_TOO_LARGE: Msg = msg("Icon too large (max 25MB).");
pub const ICON_FORMAT: Msg = msg("Unsupported icon format. Use PNG, JPEG, WebP, GIF, AVIF, MP4 or WebM.");
pub const UPLOAD_FAILED: Msg = msg("Icon upload failed");

pub fn icon_mime(name: &str) -> Option<&'static str> {
    let mime = crate::attach_files::mime_for(name);
    matches!(mime, "image/png" | "image/jpeg" | "image/webp" | "image/gif" | "image/avif" | "video/mp4" | "video/webm" | "video/quicktime").then_some(mime)
}

// A server picture that moves has a version ending in this, and plays from its own address.
pub fn art_is_video(version: &str) -> bool {
    version.ends_with("-video")
}

pub fn icon_is_video(icon_url: &str) -> bool {
    icon_url.ends_with(".mp4")
}

pub fn response_error(status: u16, raw: &str) -> String {
    let data: Value = serde_json::from_str(raw).unwrap_or(Value::Null);
    ["message", "error"]
        .iter()
        .find_map(|k| data.get(k).and_then(Value::as_str).filter(|v| !v.trim().is_empty()).map(crate::lang::server))
        .unwrap_or_else(|| if raw.trim().is_empty() { format!("HTTP {status}") } else { raw.trim().to_string() })
}

pub fn icon_hint(uploading: bool, clearing: bool, can_edit: bool) -> &'static str {
    if uploading {
        "Uploading..."
    } else if clearing {
        "Clearing..."
    } else if can_edit {
        tr("Click to change icon")
    } else {
        tr("Server icon")
    }
}

pub fn mb_to_bytes(typed: &str) -> Option<u64> {
    let raw = typed.trim();
    if raw.is_empty() {
        return None;
    }
    let n: f64 = raw.parse().ok()?;
    if !n.is_finite() || n <= 0.0 {
        return None;
    }
    Some((n * 1024.0 * 1024.0).floor() as u64)
}

pub fn bytes_to_mb(bytes: Option<u64>) -> String {
    match bytes {
        None | Some(0) => String::new(),
        Some(b) => {
            let mb = b as f64 / (1024.0 * 1024.0);
            if (mb - mb.round()).abs() < 0.001 {
                format!("{}", mb.round() as u64)
            } else {
                format!("{mb:.1}")
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum JoinPolicy {
    #[default]
    Invite,
    Request,
    Open,
}

impl JoinPolicy {
    pub fn parse(v: &str) -> JoinPolicy {
        match v {
            "open" => JoinPolicy::Open,
            "request" => JoinPolicy::Request,
            _ => JoinPolicy::Invite,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            JoinPolicy::Invite => "invite",
            JoinPolicy::Request => "request",
            JoinPolicy::Open => "open",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            JoinPolicy::Invite => tr("With an invite"),
            JoinPolicy::Request => tr("After you let them in"),
            JoinPolicy::Open => tr("Anyone, no invite"),
        }
    }
}

pub const JOIN_POLICIES: [JoinPolicy; 3] =
    [JoinPolicy::Invite, JoinPolicy::Request, JoinPolicy::Open];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sensitivity {
    Low,
    #[default]
    Normal,
    High,
}

impl Sensitivity {
    pub fn parse(v: &str) -> Sensitivity {
        match v {
            "low" => Sensitivity::Low,
            "high" => Sensitivity::High,
            _ => Sensitivity::Normal,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Sensitivity::Low => "low",
            Sensitivity::Normal => "normal",
            Sensitivity::High => "high",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Sensitivity::Low => tr("Low: only obvious floods"),
            Sensitivity::Normal => tr("Normal"),
            Sensitivity::High => tr("High: trips sooner, can catch real people"),
        }
    }
}

pub const SENSITIVITIES: [Sensitivity; 3] =
    [Sensitivity::Low, Sensitivity::Normal, Sensitivity::High];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Profanity {
    Off,
    Flag,
    #[default]
    Censor,
    Block,
}

impl Profanity {
    pub fn parse(v: &str) -> Profanity {
        match v {
            "off" => Profanity::Off,
            "flag" => Profanity::Flag,
            "block" => Profanity::Block,
            _ => Profanity::Censor,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Profanity::Off => "off",
            Profanity::Flag => "flag",
            Profanity::Censor => "censor",
            Profanity::Block => "block",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Profanity::Off => tr("Off \u{2014} no filtering"),
            Profanity::Flag => tr("Flag \u{2014} blur profanity (clients can reveal)"),
            Profanity::Censor => tr("Censor \u{2014} replace profanity"),
            Profanity::Block => tr("Block \u{2014} reject message entirely"),
        }
    }
}

pub const PROFANITIES: [Profanity; 4] =
    [Profanity::Off, Profanity::Flag, Profanity::Censor, Profanity::Block];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CensorStyle {
    Grawlix,
    Asterisks,
    #[default]
    Emoji,
    Block,
    Hearts,
}

impl CensorStyle {
    pub fn parse(v: &str) -> CensorStyle {
        match v {
            "grawlix" => CensorStyle::Grawlix,
            "asterisks" => CensorStyle::Asterisks,
            "block" => CensorStyle::Block,
            "hearts" => CensorStyle::Hearts,
            _ => CensorStyle::Emoji,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            CensorStyle::Grawlix => "grawlix",
            CensorStyle::Asterisks => "asterisks",
            CensorStyle::Emoji => "emoji",
            CensorStyle::Block => "block",
            CensorStyle::Hearts => "hearts",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            CensorStyle::Grawlix => tr("Symbols \u{2014} $#@!%&*"),
            CensorStyle::Asterisks => tr("Asterisks \u{2014} ****"),
            CensorStyle::Emoji => tr("Swear emoji \u{2014} \u{1f92c}\u{1f92c}"),
            CensorStyle::Block => tr("Black bars \u{2014} \u{2588}\u{2588}\u{2588}\u{2588}"),
            CensorStyle::Hearts => tr("Hearts \u{2014} \u{2665}\u{2665}\u{2665}\u{2665}"),
        }
    }
}

pub const CENSOR_STYLES: [CensorStyle; 5] = [
    CensorStyle::Grawlix,
    CensorStyle::Asterisks,
    CensorStyle::Emoji,
    CensorStyle::Block,
    CensorStyle::Hearts,
];

pub fn shows_censor_style(mode: Profanity) -> bool {
    mode == Profanity::Censor
}

pub const UPLOADS: Msg = msg("Uploads");
pub const UPLOADS_SANDBOXED: Msg =
    msg("New pictures and videos are checked and written out again in a sandbox before anyone sees them.");
pub const UPLOADS_BARE: Msg =
    msg("This server can\u{2019}t check uploads in a sandbox, so it shrinks pictures itself and can\u{2019}t take videos. Hosting from the Gryt desktop app, or with Docker, does both.");
pub const VIDEO_SWITCH: Msg = msg("Let members use video avatars and banners");
pub const VIDEO_YES: Msg =
    msg("Each video becomes a silent clip of up to ten seconds, at the size of the card.");
pub const VIDEO_NO: Msg = msg("Not available here: it needs the same sandbox.");

pub const EXTERNAL_EMOJI: Msg = msg("Emoji from other servers");
pub const EXTERNAL_EMOJI_SWITCH: Msg =
    msg("Let members use custom emoji from their other servers");
pub const EXTERNAL_EMOJI_NOTE: Msg =
    msg("Each one loads through this server, so the server it\u{2019}s from never sees who reads it. This server can\u{2019}t check what the picture shows.");

pub const KEEP_EMOJI_SWITCH: Msg = msg("Keep this server\u{2019}s custom emoji here");
pub const KEEP_EMOJI_NOTE: Msg =
    msg("Other Gryt servers won\u{2019}t load them, so nobody can use them there. People can still save a picture and upload it somewhere else.");

pub const LINK_HISTORY: Msg = msg("Linking a new device");
pub const LINK_HISTORY_SWITCH: Msg = msg("Carry members\u{2019} old messages to a device they link");
pub const LINK_HISTORY_NOTE: Msg =
    msg("The messages wait here for up to an hour, locked so this server can\u{2019}t read them. Turned off, a member\u{2019}s old messages stay on the device they link from, unless another of their servers carries them.");

pub const LIMITS: Msg = msg("Limits (optional)");
pub const LIMITS_NOTE: Msg =
    msg("Leave blank for defaults. These affect uploads and voice bandwidth.");
pub const AVATAR_MAX: Msg = msg("Max avatar upload (MB)");
pub const UPLOAD_MAX: Msg = msg("Max file upload (MB)");
pub const EMOJI_MAX: Msg = msg("Max emoji upload (MB)");

pub const PROFANITY: Msg = msg("Profanity filter");
pub const PROFANITY_NOTE: Msg =
    msg("Controls how profane messages are handled on this server.");

pub const SPAM: Msg = msg("Spam filter");
pub const SPAM_NOTE: Msg = msg("Times out anyone who floods chat: the same message over and over, bursts of links or mentions, or DMs to lots of people at once. It never touches the owner, moderators or approved bots. Every timeout goes in the audit log, and repeat offenders get longer ones each time: a minute, then ten, then an hour, then a day.");
pub const SPAM_SWITCH: Msg = msg("Time out spammers automatically");

pub const SYSTEM_CHANNEL: Msg = msg("System messages channel");
pub const SYSTEM_CHANNEL_NOTE: Msg = msg("Choose which text channel receives system messages like \u{201c}user joined\u{201d} and \u{201c}user left\u{201d}.");
pub const SYSTEM_CHANNEL_AUTO: &str = "__auto__";
pub const SYSTEM_CHANNEL_AUTO_LABEL: Msg = msg("Auto (first text channel)");

pub const WHO_CAN_JOIN: Msg = msg("Who can join");
pub const WHO_CAN_JOIN_NOTE: Msg = msg("Bans still apply whichever of these you pick, but they hold only as well as the identity behind them \u{2014} somebody without a Gryt account can make a new one, so lean on invites if that matters.");
pub const REQUESTS_NOTE: Msg = msg("People who ask show up under Requests. Nobody gets in until somebody there approves them.");

pub const LAN: Msg = msg("LAN access");
pub const LAN_NOTE: Msg = msg("When enabled, clients on the same local network can join without an invite code. Remote connections still require an invite.");
pub const LAN_SWITCH: Msg = msg("Allow anyone on LAN to join");
pub const LAN_OFF: Msg = msg("LAN joins are turned off where this server runs (GRYT_LAN_JOIN).");

pub const DISCOVERABILITY: Msg = msg("Discoverability");
pub const DISCOVERABILITY_NOTE: Msg = msg("When disabled, the server\u{2019}s public info endpoint is hidden. Non-members will not be able to see the server name, description, or member count before joining.");
pub const DISCOVERABILITY_SWITCH: Msg = msg("Allow public server info");

pub fn shows_requests_note(policy: JoinPolicy) -> bool {
    policy == JoinPolicy::Request
}

pub fn video_switch(media_video: bool, setting: bool) -> bool {
    media_video && setting
}

pub const SAVED: Msg = msg("Settings saved");
pub const SAVE_FAILED: Msg = msg("Failed to save settings.");
pub const NOT_CONNECTED: Msg = msg("Not connected to the server.");
pub const NOT_SIGNED_IN: Msg = msg("You're not signed in to this server. Leave it and join again.");
pub const OWNER_ONLY: Msg = msg("Only the server owner can change settings.");

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Settings {
    pub display_name: String,
    pub description: String,
    pub avatar_max_bytes: Option<u64>,
    pub upload_max_bytes: Option<u64>,
    pub emoji_max_bytes: Option<u64>,
    pub profanity: Profanity,
    pub censor: CensorStyle,
    pub system_channel: Option<String>,
    pub lan_open: bool,
    pub lan_join_off: bool,
    pub join: JoinPolicy,
    pub discoverable: bool,
    pub spam_filter: bool,
    pub sensitivity: Sensitivity,
    pub video_profiles: bool,
    pub external_emojis: Option<bool>,
    pub keep_emojis: Option<bool>,
    // Whether it has a key for gifs, and whether its host brings one.
    pub giphy_key: Option<bool>,
    pub gifs_from_host: bool,
    pub link_history: Option<bool>,
    pub media: Option<(bool, bool)>,
    pub has_icon: bool,
    // None from a server too old to keep one.
    pub banner: Option<Option<String>>,
    pub banner_colour: Option<String>,
    pub invite_background: Option<Option<String>>,
    pub invite_scene: Option<String>,
    pub invite_colour: Option<Option<String>>,
    pub message_count: Option<u64>,
}

impl Settings {
    pub fn from_value(v: &Value) -> Option<Settings> {
        let text = |k: &str| v.get(k).and_then(Value::as_str);
        let flag = |k: &str| v.get(k).and_then(Value::as_bool);
        text("serverId")?;
        flag("isOwner")?;
        flag("isConfigured")?;
        v.get("iconUrl")?;
        let bytes = |k: &str| v.get(k).and_then(Value::as_f64).filter(|n| n.is_finite() && *n > 0.0).map(|n| n as u64);
        Some(Settings {
            display_name: text("displayName")?.to_string(),
            description: text("description")?.to_string(),
            avatar_max_bytes: bytes("avatarMaxBytes"),
            upload_max_bytes: bytes("uploadMaxBytes"),
            emoji_max_bytes: bytes("emojiMaxBytes"),
            profanity: text("profanityMode").map(Profanity::parse).unwrap_or_default(),
            censor: text("profanityCensorStyle").map(CensorStyle::parse).unwrap_or_default(),
            system_channel: text("systemChannelId").map(str::to_string),
            lan_open: flag("lanOpen") == Some(true),
            lan_join_off: flag("lanJoin") == Some(false),
            join: text("joinPolicy").map(JoinPolicy::parse).unwrap_or_default(),
            discoverable: flag("discoverable") != Some(false),
            spam_filter: flag("spamFilter") != Some(false),
            sensitivity: text("spamSensitivity").map(Sensitivity::parse).unwrap_or_default(),
            video_profiles: flag("videoProfiles") != Some(false),
            external_emojis: flag("externalEmojis"),
            keep_emojis: flag("keepEmojis"),
            giphy_key: flag("giphyKeySet"),
            gifs_from_host: flag("gifsFromHost") == Some(true),
            link_history: flag("linkHistory"),
            message_count: v.get("messageCount").and_then(Value::as_u64),
            media: v.get("media").filter(|m| m.is_object()).map(|m| {
                let on = |k: &str| m.get(k).and_then(Value::as_bool) == Some(true);
                (on("checked"), on("video"))
            }),
            has_icon: text("iconUrl").is_some_and(|u| !u.is_empty()),
            banner: v.get("banner").map(|b| b.as_str().map(str::to_string)),
            banner_colour: text("bannerColour").map(str::to_string),
            invite_scene: text("inviteScene").map(str::to_string),
            invite_colour: v.get("inviteColour").map(|c| c.as_str().map(str::to_string)),
            invite_background: v.get("inviteBackground").map(|b| b.as_str().map(str::to_string)),
        })
    }

    pub fn wire(&self) -> Map<String, Value> {
        let v = json!({
            "displayName": self.display_name,
            "description": self.description,
            "avatarMaxBytes": self.avatar_max_bytes,
            "uploadMaxBytes": self.upload_max_bytes,
            "emojiMaxBytes": self.emoji_max_bytes,
            "profanityMode": self.profanity.as_str(),
            "profanityCensorStyle": self.censor.as_str(),
            "systemChannelId": self.system_channel,
            "lanOpen": self.lan_open,
            "joinPolicy": self.join.as_str(),
            "discoverable": self.discoverable,
            "spamFilter": self.spam_filter,
            "spamSensitivity": self.sensitivity.as_str(),
            "videoProfiles": self.video_profiles,
            "externalEmojis": self.external_emojis == Some(true),
        });
        match v {
            Value::Object(mut m) => {
                if let Some(on) = self.link_history {
                    m.insert("linkHistory".into(), on.into());
                }
                if let Some(on) = self.keep_emojis {
                    m.insert("keepEmojis".into(), on.into());
                }
                m
            }
            _ => unreachable!(),
        }
    }
}

pub fn patch(key: &str, value: impl Into<Value>) -> Map<String, Value> {
    Map::from_iter([(key.to_string(), value.into())])
}

#[derive(Debug, Clone, Default)]
pub struct Saves {
    pending: u32,
    last: Option<Map<String, Value>>,
}

impl Saves {
    pub fn changed(&self, patch: &Map<String, Value>) -> bool {
        match &self.last {
            None => true,
            Some(last) => patch.iter().any(|(k, v)| last.get(k) != Some(v)),
        }
    }

    pub fn sent(&mut self, patch: &Map<String, Value>) {
        if let Some(last) = &mut self.last {
            last.extend(patch.clone());
        }
        self.pending += 1;
    }

    pub fn saving(&self) -> bool {
        self.pending > 0
    }

    pub fn answered_once(&self) -> bool {
        self.last.is_some()
    }

    pub fn answered(&mut self, s: &Settings) -> bool {
        let was_saving = self.pending > 0;
        self.pending = self.pending.saturating_sub(1);
        self.last = Some(s.wire());
        was_saving
    }

    pub fn refused(&mut self, error: Option<&str>) -> bool {
        let ours = matches!(error, Some("settings_update_failed" | "forbidden" | "token_invalid"));
        if !ours || self.pending == 0 {
            return false;
        }
        self.pending = 0;
        true
    }
}

pub fn refusal(connected: bool, signed_in: bool, can_edit: bool) -> Option<&'static str> {
    if !connected {
        Some(tr(NOT_CONNECTED))
    } else if !signed_in {
        Some(tr(NOT_SIGNED_IN))
    } else if !can_edit {
        Some(tr(OWNER_ONLY))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clear_failure_says_what_the_server_said() {
        assert_eq!(response_error(403, r#"{"error":"forbidden","message":"Only the server owner can change the icon"}"#), "Only the server owner can change the icon");
        assert_eq!(response_error(409, r#"{"error":"no_owner","message":" "}"#), "no_owner");
        assert_eq!(response_error(502, "Bad gateway"), "Bad gateway");
        assert_eq!(response_error(500, ""), "HTTP 500");
    }

    #[test]
    fn an_icon_can_be_a_picture_or_a_video() {
        assert_eq!(icon_mime("spin.GIF"), Some("image/gif"));
        assert_eq!(icon_mime("clip.mp4"), Some("video/mp4"));
        assert_eq!(icon_mime("clip.webm"), Some("video/webm"));
        assert_eq!(icon_mime("logo.svg"), None);
        assert_eq!(icon_mime("notes.pdf"), None);
        assert!(icon_is_video("server-icons/host/a.mp4"));
        assert!(!icon_is_video("server-icons/host/a.webp"));
    }

    #[test]
    fn an_icon_is_there_only_when_iconurl_names_one() {
        let base = json!({ "serverId": "s", "isOwner": true, "isConfigured": true, "displayName": "", "description": "", "iconUrl": null });
        assert!(!Settings::from_value(&base).unwrap().has_icon);
        let mut set = base.clone();
        set["iconUrl"] = json!("/icon");
        assert!(Settings::from_value(&set).unwrap().has_icon);
    }

    fn payload() -> Value {
        json!({
            "serverId": "s", "isOwner": true, "isConfigured": true,
            "displayName": "Home", "description": "Hi", "iconUrl": null,
            "avatarMaxBytes": 5242880, "uploadMaxBytes": 26214400, "emojiMaxBytes": 1048576,
            "profanityMode": "flag", "profanityCensorStyle": "hearts", "systemChannelId": "c1",
            "lanOpen": true, "joinPolicy": "request", "discoverable": false, "spamFilter": false,
            "spamSensitivity": "high", "videoProfiles": true, "externalEmojis": false, "linkHistory": true,
            "media": { "checked": true, "video": false },
        })
    }

    #[test]
    fn settings_read_every_field_the_tab_shows() {
        let s = Settings::from_value(&payload()).unwrap();
        assert_eq!(s.display_name, "Home");
        assert_eq!(s.avatar_max_bytes, Some(5 * 1024 * 1024));
        assert_eq!(s.profanity, Profanity::Flag);
        assert_eq!(s.censor, CensorStyle::Hearts);
        assert_eq!(s.system_channel.as_deref(), Some("c1"));
        assert!(s.lan_open && !s.lan_join_off && !s.discoverable && !s.spam_filter);
        assert_eq!(s.join, JoinPolicy::Request);
        assert_eq!(s.sensitivity, Sensitivity::High);
        assert_eq!(s.external_emojis, Some(false));
        assert_eq!(s.link_history, Some(true));
        assert_eq!(s.wire()["linkHistory"], true);
        assert_eq!(s.media, Some((true, false)));
    }

    #[test]
    fn a_missing_switch_reads_the_way_the_server_defaults_it() {
        let mut p = payload();
        for k in ["lanOpen", "discoverable", "spamFilter", "videoProfiles", "externalEmojis", "linkHistory", "media", "systemChannelId"] {
            p.as_object_mut().unwrap().remove(k);
        }
        let s = Settings::from_value(&p).unwrap();
        assert!(!s.lan_open && s.discoverable && s.spam_filter && s.video_profiles);
        assert_eq!(s.external_emojis, None);
        assert_eq!(s.link_history, None);
        assert!(!s.wire().contains_key("linkHistory"));
        assert_eq!(s.media, None);
        p["lanJoin"] = json!(false);
        assert!(Settings::from_value(&p).unwrap().lan_join_off);
        assert_eq!(s.system_channel, None);
    }

    #[test]
    fn an_invite_colour_is_unset_or_missing_from_an_older_server() {
        let mut p = payload();
        assert_eq!(Settings::from_value(&p).unwrap().invite_colour, None);
        p["inviteColour"] = Value::Null;
        assert_eq!(Settings::from_value(&p).unwrap().invite_colour, Some(None));
        p["inviteColour"] = json!("#4ea954");
        assert_eq!(Settings::from_value(&p).unwrap().invite_colour, Some(Some("#4ea954".into())));
    }

    #[test]
    fn a_payload_short_of_the_shape_is_ignored() {
        for k in ["serverId", "isOwner", "isConfigured", "displayName", "description", "iconUrl"] {
            let mut p = payload();
            p.as_object_mut().unwrap().remove(k);
            assert!(Settings::from_value(&p).is_none(), "{k}");
        }
    }

    #[test]
    fn only_a_change_from_what_the_server_said_is_sent() {
        let mut saves = Saves::default();
        assert!(saves.changed(&patch("lanOpen", true)));
        assert!(!saves.answered(&Settings::from_value(&payload()).unwrap()));
        assert!(!saves.changed(&patch("lanOpen", true)));
        assert!(saves.changed(&patch("lanOpen", false)));
        assert!(!saves.changed(&patch("avatarMaxBytes", 5u64 * 1024 * 1024)));
        assert!(saves.changed(&patch("avatarMaxBytes", Value::Null)));
        assert!(!saves.changed(&patch("systemChannelId", "c1")));
        assert!(saves.changed(&patch("systemChannelId", Value::Null)));
    }

    #[test]
    fn a_sent_save_counts_as_said_until_the_answer() {
        let mut saves = Saves::default();
        let s = Settings::from_value(&payload()).unwrap();
        saves.answered(&s);
        let p = patch("displayName", "New");
        saves.sent(&p);
        assert!(saves.saving());
        assert!(!saves.changed(&p));
        assert!(saves.answered(&s));
        assert!(!saves.saving());
    }

    #[test]
    fn only_a_settings_refusal_ends_the_saves_in_flight() {
        let mut saves = Saves::default();
        assert!(!saves.refused(Some("settings_update_failed")), "nothing was out");
        saves.sent(&patch("lanOpen", true));
        assert!(!saves.refused(Some("rate_limited")));
        assert!(saves.saving());
        assert!(saves.refused(Some("forbidden")));
        assert!(!saves.saving());
    }

    #[test]
    fn the_guards_answer_in_the_order_the_tab_checks_them() {
        assert_eq!(refusal(false, false, false), Some(tr(NOT_CONNECTED)));
        assert_eq!(refusal(true, false, false), Some(tr(NOT_SIGNED_IN)));
        assert_eq!(refusal(true, true, false), Some(tr(OWNER_ONLY)));
        assert_eq!(refusal(true, true, true), None);
    }

    #[test]
    fn an_unrecognised_join_policy_leaves_the_server_harder_to_get_into() {
        assert_eq!(JoinPolicy::parse("open"), JoinPolicy::Open);
        assert_eq!(JoinPolicy::parse("request"), JoinPolicy::Request);
        assert_eq!(JoinPolicy::parse("invite"), JoinPolicy::Invite);
        assert_eq!(JoinPolicy::parse("approval"), JoinPolicy::Invite);
        assert_eq!(JoinPolicy::parse(""), JoinPolicy::Invite);
        assert_eq!(JoinPolicy::default(), JoinPolicy::Invite);
    }

    #[test]
    fn an_unrecognised_sensitivity_reads_as_normal() {
        assert_eq!(Sensitivity::parse("low"), Sensitivity::Low);
        assert_eq!(Sensitivity::parse("high"), Sensitivity::High);
        assert_eq!(Sensitivity::parse("extreme"), Sensitivity::Normal);
        assert_eq!(Sensitivity::parse(""), Sensitivity::Normal);
    }

    #[test]
    fn an_unrecognised_profanity_mode_reads_as_censor() {
        for v in ["off", "flag", "block"] {
            assert_eq!(Profanity::parse(v).as_str(), v);
        }
        assert_eq!(Profanity::parse("nonsense"), Profanity::Censor);
        assert_eq!(Profanity::parse(""), Profanity::Censor);
    }

    #[test]
    fn the_replacement_picker_only_shows_while_something_is_replaced() {
        assert!(shows_censor_style(Profanity::Censor));
        assert!(!shows_censor_style(Profanity::Off));
        assert!(!shows_censor_style(Profanity::Flag));
        assert!(!shows_censor_style(Profanity::Block));
    }

    #[test]
    fn a_blank_or_nonsense_limit_is_no_limit_rather_than_zero() {
        assert_eq!(mb_to_bytes(""), None);
        assert_eq!(mb_to_bytes("   "), None);
        assert_eq!(mb_to_bytes("lots"), None);
        assert_eq!(mb_to_bytes("0"), None);
        assert_eq!(mb_to_bytes("-5"), None);
    }

    #[test]
    fn a_limit_is_floored_to_whole_bytes() {
        assert_eq!(mb_to_bytes("5"), Some(5 * 1024 * 1024));
        assert_eq!(mb_to_bytes(" 2.5 "), Some(2_621_440));
        assert_eq!(mb_to_bytes("0.333"), Some(349_175));
    }

    #[test]
    fn the_field_shows_a_whole_number_where_the_limit_is_one() {
        assert_eq!(bytes_to_mb(Some(5 * 1024 * 1024)), "5");
        assert_eq!(bytes_to_mb(Some(2_621_440)), "2.5");
        assert_eq!(bytes_to_mb(None), "");
        assert_eq!(bytes_to_mb(Some(0)), "");
    }

    #[test]
    fn a_limit_survives_the_round_trip() {
        for typed in ["5", "25", "2.5", "0.5"] {
            let bytes = mb_to_bytes(typed).unwrap();
            assert_eq!(bytes_to_mb(Some(bytes)), typed, "{typed}");
        }
    }

    #[test]
    fn the_icon_hint_says_what_is_happening_before_what_you_may_do() {
        assert_eq!(icon_hint(true, false, true), "Uploading...");
        assert_eq!(icon_hint(false, true, true), "Clearing...");
        assert_eq!(icon_hint(false, false, true), "Click to change icon");
        assert_eq!(icon_hint(false, false, false), "Server icon");
        assert_eq!(icon_hint(true, false, false), "Uploading...");
    }

    #[test]
    fn a_host_that_cannot_take_video_leaves_the_switch_off() {
        assert!(video_switch(true, true));
        assert!(!video_switch(true, false));
        assert!(!video_switch(false, true));
    }

    #[test]
    fn only_the_request_policy_explains_where_people_wait() {
        assert!(shows_requests_note(JoinPolicy::Request));
        assert!(!shows_requests_note(JoinPolicy::Invite));
        assert!(!shows_requests_note(JoinPolicy::Open));
    }

    #[test]
    fn every_option_list_round_trips_through_its_own_parse() {
        for p in JOIN_POLICIES {
            assert_eq!(JoinPolicy::parse(p.as_str()), p);
        }
        for s in SENSITIVITIES {
            assert_eq!(Sensitivity::parse(s.as_str()), s);
        }
        for p in PROFANITIES {
            assert_eq!(Profanity::parse(p.as_str()), p);
        }
        for c in CENSOR_STYLES {
            assert_eq!(CensorStyle::parse(c.as_str()), c);
        }
    }
}
