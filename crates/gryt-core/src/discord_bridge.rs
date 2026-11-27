//! `ServerDiscordTab.tsx` and `discordBridgeApi.ts`: the owner's Discord bridge,
//! as `GET /api/discord/bridge` describes it, and the words around it.

use serde::Deserialize;

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Guild {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub members: Option<u64>,
    #[serde(default)]
    pub channels: Option<u64>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct ChannelProgress {
    pub name: String,
    #[serde(default)]
    pub messages: u64,
    #[serde(default)]
    pub done: bool,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Progress {
    #[serde(default)]
    pub channels_total: u64,
    #[serde(default)]
    pub channels_done: u64,
    #[serde(default)]
    pub messages_imported: u64,
    #[serde(default)]
    pub files_stored: u64,
    #[serde(default)]
    pub current_channel: Option<String>,
    #[serde(default)]
    pub channels: Vec<ChannelProgress>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Copy {
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub progress: Option<Progress>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    #[serde(default)]
    pub messages_matched: u64,
    #[serde(default)]
    pub last_message_at: Option<String>,
}

/// `Bridge`. Everything past `configured` is absent until it is.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Bridge {
    #[serde(default)]
    pub configured: bool,
    #[serde(default)]
    pub application_id: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub guild: Option<Guild>,
    #[serde(default)]
    pub invite_url: String,
    #[serde(default)]
    pub direction: Option<String>,
    #[serde(default)]
    pub copy: Copy,
    #[serde(default)]
    pub sync_new_channels: Option<bool>,
    #[serde(default)]
    pub excluded_members: Vec<String>,
    #[serde(default)]
    pub sync_off: Vec<String>,
    #[serde(default)]
    pub stats: Option<Stats>,
}

impl Bridge {
    /// Polled every 3 seconds while this holds: not linked yet, or copying.
    pub fn waiting(&self) -> bool {
        self.configured && (self.status != "linked" || self.copy.status == "running")
    }

    /// `StepBar`'s step.
    pub fn step(&self) -> usize {
        match (self.configured, self.status.as_str(), self.copy.status.as_str()) {
            (false, ..) => 0,
            (true, s, _) if s != "linked" => 1,
            (true, _, "idle") => 2,
            (true, _, "done") => 4,
            _ => 3,
        }
    }

    pub fn guild_name(&self) -> String {
        self.guild.as_ref().and_then(|g| g.name.clone()).unwrap_or_else(|| "your Discord server".into())
    }

    pub fn direction(&self) -> &str {
        self.direction.as_deref().unwrap_or("both")
    }
}

pub const STEPS: [&str; 5] = ["Your Discord app", "Invite the bot", "Pick what to link", "Copy history", "Live"];

/// `DIRECTIONS`: value, label, hint.
pub const DIRECTIONS: [(&str, &str, &str); 3] = [
    ("to_gryt", "Discord \u{2192} Gryt", "Copy it all here and keep new messages coming. Discord stays the main place."),
    ("both", "Both ways", "Same channels and messages on both sides. Whatever happens on one shows up on the other."),
    ("to_discord", "Gryt \u{2192} Discord", "Post what's said here into Discord, for people who haven't moved yet."),
];

pub fn direction_label(d: &str) -> &'static str {
    match d {
        "to_gryt" => "Discord \u{2192} Gryt",
        "to_discord" => "Gryt \u{2192} Discord",
        _ => "both ways",
    }
}

/// `KINDS` in `SyncKinds`.
pub const SYNC_KINDS: [(&str, &str); 9] = [
    ("messages", "Messages"),
    ("edits", "Edits"),
    ("deletes", "Deletes"),
    ("replies", "Replies"),
    ("reactions", "Reactions"),
    ("emoji", "Custom emoji"),
    ("pins", "Pins"),
    ("threads", "Threads"),
    ("files", "Files"),
];

pub const TITLE: &str = "Discord";
pub const INTRO: &str = "Link one Discord server to this one. Messages, replies, reactions, pins and threads show up on both sides, matched message for message.";
pub const MAKE_APP: &str = "Make a Discord app for this server";
pub const PORTAL_URL: &str = "https://discord.com/developers/applications";
pub const STEP_PORTAL: [&str; 3] = ["Open the ", "Discord Developer Portal", " and make a new application. Call it what the bot should be called."];
pub const INTENTS: [&str; 5] = ["Under Bot, turn on ", "Message Content Intent", " and ", "Server Members Intent", "."];
pub const STEP_COPY: &str = "Copy the application ID and the bot token into the boxes below.";
pub const APP_ID: &str = "Application ID";
pub const APP_ID_PLACEHOLDER: &str = "1290384756102938475";
pub const BOT_TOKEN: &str = "Bot token";
pub const NEW_BOT_TOKEN: &str = "New bot token";
pub const TOKEN_HELP: &str = "It stays on this server and never reaches anyone's app.";
pub const CONNECT: &str = "Connect";
pub const RECONNECT: &str = "Reconnect";
pub const CONNECTING: &str = "Connecting to Discord\u{2026}";
pub const TOKEN_INVALID: &str = "Discord says the bot\u{2019}s token doesn\u{2019}t work any more";
pub const TOKEN_INVALID_BODY: &str = "That happens when the app is deleted or its token is reset. Make a new token under Bot in the Developer Portal, or a new app if this one is gone, and paste it here.";
pub const INTENTS_OFF: &str = "An intent the bot needs is off";
pub const THEN_RECONNECT: &str = " Then press Reconnect.";
pub const ADD_BOT: &str = "Add the bot to your Discord server";
pub const INVITE_BODY: &str = "You need Manage Server there. The link asks only for what the bot uses: reading and sending messages, webhooks, reactions, pins and threads. Not Administrator.";
pub const OPEN_INVITE: &str = "Open invite link";
pub const COPY_LINK: &str = "Copy link";
pub const INVITE_COPIED: &str = "Invite link copied";
pub const WAITING_FOR_BOT: &str = "Waiting for the bot to join\u{2026}";
pub const UNLINK: &str = "Unlink Discord";
pub const UNLINK_BODY: &str = "Stops the bridge and logs the bot out. Everything already copied stays here.";
pub const FAILED: &str = "That didn't work. Try again in a moment.";
pub const COPY_BODY: &str = "It runs on the server, so you can close this. New messages already come through live.";
pub const COPY_FAILED: &str = "The copy stopped partway. Starting it again picks up where it left off.";
pub const TRY_AGAIN: &str = "Try again";
pub const WHICH_WAY: &str = "Which way";
pub const WHAT_CROSSES: &str = "What crosses over";
pub const SYNC_NEW: &str = "Sync new Discord channels";
pub const SYNC_NEW_HINT: &str = "Off, and a channel made on Discord later is left out until you add it here.";

pub fn removed(guild: &str) -> String {
    format!("The bot was removed from {guild}")
}

pub fn guild_line(g: Option<&Guild>) -> String {
    let mut bits = vec!["The bot is in this Discord server".to_string()];
    if let Some(c) = g.and_then(|g| g.channels) {
        bits.push(format!("{c} channels"));
    }
    if let Some(m) = g.and_then(|g| g.members) {
        bits.push(format!("{m} members"));
    }
    bits.join(" \u{b7} ")
}

/// `toLocaleString()` in en-US: `12,345`.
pub fn count(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// `ago`: "last message 5 minutes ago", as `Intl.RelativeTimeFormat` with `numeric: "auto"` says it.
pub fn ago(iso: Option<&str>, now_ms: i64) -> String {
    let Some(at) = iso.and_then(crate::protocol::iso_to_ms) else { return "no messages yet".into() };
    let s = ((now_ms - at) as f64 / 1000.0).round().max(0.0) as i64;
    let (n, unit) = match s {
        0..60 => (s, "second"),
        60..3600 => ((s as f64 / 60.0).round() as i64, "minute"),
        3600..86400 => ((s as f64 / 3600.0).round() as i64, "hour"),
        _ => ((s as f64 / 86400.0).round() as i64, "day"),
    };
    let phrase = match (n, unit) {
        (0, "second") => "now".to_string(),
        (1, "day") => "yesterday".to_string(),
        (1, u) => format!("1 {u} ago"),
        (n, u) => format!("{n} {u}s ago"),
    };
    format!("last message {phrase}")
}

pub fn copying_title(guild: &str, paused: bool) -> String {
    if paused { format!("Copying {guild} is paused") } else { format!("Copying {guild}") }
}

pub fn channel_state(c: &ChannelProgress, current: Option<&str>) -> String {
    if c.done {
        format!("Done \u{b7} {} messages", count(c.messages))
    } else if current == Some(c.name.as_str()) {
        "Copying\u{2026}".into()
    } else {
        "Waiting".into()
    }
}

pub fn copy_totals(p: &Progress) -> String {
    format!(
        "{} messages and {} files so far. Discord lets a bot read 100 messages at a time and slows it down past that, so a big server copies at its own pace.",
        count(p.messages_imported),
        count(p.files_stored)
    )
}

/// The Live card's line. `linked` is the channel matches not skipped.
pub fn live_line(b: &Bridge, linked: usize, now_ms: i64) -> String {
    let stats = b.stats.clone().unwrap_or_default();
    [
        format!("Live \u{b7} {}", direction_label(b.direction())),
        format!("{linked} channels"),
        ago(stats.last_message_at.as_deref(), now_ms),
        format!("{} messages matched", count(stats.messages_matched)),
    ]
    .join(" \u{b7} ")
}

/// `SyncKinds`' switch: the new `syncOff`.
pub fn toggle_off(off: &[String], kind: &str, on: bool) -> Vec<String> {
    if on { off.iter().filter(|k| *k != kind).cloned().collect() } else { off.iter().cloned().chain([kind.to_string()]).collect() }
}

/// A failed call's toast: the server's message, or the fallback.
pub fn refusal(body: &[u8]) -> String {
    serde_json::from_slice::<serde_json::Value>(body)
        .ok()
        .and_then(|v| v.get("message").and_then(|m| m.as_str()).map(str::to_string))
        .unwrap_or_else(|| FAILED.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bridge(v: serde_json::Value) -> Bridge {
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn steps_follow_status_and_copy() {
        assert_eq!(bridge(serde_json::json!({ "configured": false })).step(), 0);
        let b = bridge(serde_json::json!({ "configured": true, "status": "waiting_for_invite", "copy": { "status": "idle", "progress": null } }));
        assert_eq!((b.step(), b.waiting()), (1, true));
        let b = bridge(serde_json::json!({ "configured": true, "status": "linked", "copy": { "status": "idle" } }));
        assert_eq!((b.step(), b.waiting()), (2, false));
        let b = bridge(serde_json::json!({ "configured": true, "status": "linked", "copy": { "status": "running" } }));
        assert_eq!((b.step(), b.waiting()), (3, true));
        assert_eq!(bridge(serde_json::json!({ "configured": true, "status": "linked", "copy": { "status": "done" } })).step(), 4);
    }

    #[test]
    fn lines() {
        let g = Guild { channels: Some(7), members: Some(3), ..Default::default() };
        assert_eq!(guild_line(Some(&g)), "The bot is in this Discord server \u{b7} 7 channels \u{b7} 3 members");
        assert_eq!(guild_line(None), "The bot is in this Discord server");
        assert_eq!(count(1234567), "1,234,567");
        let now = crate::protocol::iso_to_ms("2026-11-27T12:00:00.000Z").unwrap();
        assert_eq!(ago(None, now), "no messages yet");
        assert_eq!(ago(Some("2026-11-27T11:55:00.000Z"), now), "last message 5 minutes ago");
        assert_eq!(ago(Some("2026-11-26T12:00:00.000Z"), now), "last message yesterday");
        assert_eq!(ago(Some("2026-11-27T12:00:00.000Z"), now), "last message now");
        let c = ChannelProgress { name: "general".into(), messages: 1200, done: true };
        assert_eq!(channel_state(&c, None), "Done \u{b7} 1,200 messages");
        assert_eq!(toggle_off(&["pins".into()], "pins", true), Vec::<String>::new());
        assert_eq!(toggle_off(&[], "files", false), vec!["files".to_string()]);
        assert_eq!(refusal(br#"{"error":"x","message":"Nope"}"#), "Nope");
        assert_eq!(refusal(b"{}"), FAILED);
    }
}
