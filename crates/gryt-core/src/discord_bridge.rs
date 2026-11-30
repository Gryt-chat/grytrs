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

/// A Discord channel and where it goes here: `new`, `skip`, or a channel id.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct DiscordChannel {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub target: String,
    #[serde(default)]
    pub suggested: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct GrytChannel {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub kind: String,
}

/// `GET /bridge/channels`.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Channels {
    #[serde(default)]
    pub discord: Vec<DiscordChannel>,
    #[serde(default)]
    pub gryt: Vec<GrytChannel>,
}

impl Channels {
    /// Suggested matches start picked.
    pub fn picks(&self) -> std::collections::BTreeMap<String, String> {
        self.discord
            .iter()
            .map(|d| {
                let t = match (&d.suggested, d.target.as_str()) {
                    (Some(s), "new") => s.clone(),
                    _ => d.target.clone(),
                };
                (d.id.clone(), t)
            })
            .collect()
    }
}

pub fn linked(channels: &[DiscordChannel], picks: &std::collections::BTreeMap<String, String>) -> usize {
    channels.iter().filter(|d| picks.get(&d.id).map(String::as_str) != Some("skip")).count()
}

/// `PUT /bridge/channels`'s body.
pub fn matches_body(channels: &[DiscordChannel], picks: &std::collections::BTreeMap<String, String>) -> serde_json::Value {
    let matches: Vec<_> = channels
        .iter()
        .map(|d| serde_json::json!({ "discordChannelId": d.id, "target": picks.get(&d.id).map_or("new", String::as_str) }))
        .collect();
    serde_json::json!({ "matches": matches })
}

pub fn sign(kind: &str) -> &'static str {
    if kind == "voice" { "\u{1f50a}" } else { "#" }
}

/// One row's choices: a new channel, skip, then this side's channels of the same kind nobody else took.
pub fn match_options(d: &DiscordChannel, c: &Channels, picks: &std::collections::BTreeMap<String, String>) -> Vec<(String, String)> {
    let taken: std::collections::BTreeMap<&str, &str> =
        picks.iter().filter(|(_, t)| *t != "new" && *t != "skip").map(|(d, t)| (t.as_str(), d.as_str())).collect();
    let mut out = vec![
        (format!("+ New {} \u{201c}{}\u{201d}", if d.kind == "voice" { "voice channel" } else { "channel" }, d.name), "new".to_string()),
        ("\u{2013} Skip, don't link it".to_string(), "skip".to_string()),
    ];
    for g in c.gryt.iter().filter(|g| g.kind == d.kind && taken.get(g.id.as_str()).is_none_or(|o| *o == d.id)) {
        let hint = if d.suggested.as_deref() == Some(g.id.as_str()) { " \u{b7} suggested" } else { "" };
        out.push((format!("{} {}{hint}", sign(&g.kind), g.name), g.id.clone()));
    }
    out
}

/// "Only here, not on Discord", or nothing when every channel here is matched.
pub fn only_here(c: &Channels, picks: &std::collections::BTreeMap<String, String>) -> Option<String> {
    let names: Vec<String> = c.gryt.iter().filter(|g| !picks.values().any(|t| *t == g.id)).map(|g| format!("{} {}", sign(&g.kind), g.name)).collect();
    (!names.is_empty()).then(|| format!("Only here, not on Discord: {}. They stay on this server.", names.join(", ")))
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Person {
    pub discord_user_id: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub avatar: Option<String>,
    #[serde(default)]
    pub messages: u64,
    #[serde(default)]
    pub linked_to: Option<String>,
    #[serde(default)]
    pub proof: Option<String>,
    #[serde(default)]
    pub sync: bool,
}

pub fn person_line(p: &Person) -> String {
    let base = if p.messages > 0 { format!("{} messages", count(p.messages)) } else { "No messages copied yet".into() };
    if p.proof.as_deref() == Some("code") { format!("{base} \u{b7} proved with /link") } else { base }
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    #[serde(default)]
    pub has_messages: bool,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub emoji: u64,
    #[serde(default)]
    pub emoji_clashes: Vec<String>,
    #[serde(default)]
    pub roles: u64,
}

impl Preview {
    /// A server from before the preview route: ask everything, as for one with messages.
    pub fn fallback() -> Preview {
        Preview { has_messages: true, ..Default::default() }
    }
}

/// The setup's pages. An empty server skips matching channels.
pub fn setup_pages(empty: bool) -> &'static [&'static str] {
    if empty { &["which", "members", "start"] } else { &["which", "channels", "members", "start"] }
}

pub const LATER: &str = "You can change this later in the Live step.";
pub const MATCH_TITLE: &str = "Match the channels";
pub const MATCH_BODY: &str = "We guessed matches by name, ignoring emoji, dashes and words like \u{201c}chat\u{201d}. Check them, then change any that are wrong. Each Discord channel goes to one channel here, and a matched channel moves into its Discord folder.";
pub const VOICE_NOTE: &str = "Voice channels get linked too, so names and order stay in step. The voice itself isn\u{2019}t bridged.";
pub const MATCHES_REFUSED: &str = "Each Discord channel goes to one channel here. Check for two going to the same one.";
pub const LINK_TITLE: &str = "Link existing members";
pub const LINK_BODY: &str = "Someone who\u{2019}s on both? Pick their member here and their Discord messages show under that member. Skip anyone you\u{2019}re not sure about: they can link themselves later with /link on the bot. Switch someone off and nothing of theirs is copied.";
pub const NOBODY: &str = "Nobody from Discord yet.";
pub const NOT_LINKED: &str = "Not linked \u{b7} pick a member";
/// `Combobox.Empty` under the member picker.
pub const NO_MEMBER: &str = "No member by that name, or they\u{2019}re linked already";
pub const TO_DISCORD_TITLE: &str = "Members posted to Discord";
pub const TO_DISCORD_BODY: &str = "Switch someone off and what they write here stays here.";
pub const WAIT_BIG: &str = "Big servers take a while. It runs on the server, so you can close this while it copies.";
pub const PEOPLE_BODY: &str = "Link a Discord account to a member here, and their messages show under their own name on both sides. Until then they show with their Discord name and a Discord badge.";
pub const CHANNELS_BODY: &str = "Change a match any time. New messages follow it right away; history is only copied again if you ask.";
pub const MATCHES_SAVED: &str = "Channel matches saved";

pub fn stop_syncing(name: Option<&str>) -> String {
    format!("Stop syncing {}?", name.unwrap_or("them"))
}

pub fn channels_summary(linked: usize, skipped: usize) -> String {
    format!(" \u{b7} {linked} linked, {skipped} skipped")
}

/// "What comes over" for an empty server, line by line.
pub fn comes_over(p: &Preview, guild: Option<&str>, linked: usize) -> Vec<String> {
    let mut out = vec![
        format!("\u{2713} Name and picture: \u{201c}{}\u{201d} becomes {}", p.name.as_deref().unwrap_or("this server"), guild.unwrap_or("the Discord name")),
        format!("\u{2713} {} roles, with names and colours. People get theirs when they\u{2019}re linked.", p.roles),
        format!("\u{2713} {linked} channels, with names, topics, folders and order. Voice channels too, without the voice."),
    ];
    if p.emoji > 0 {
        out.push(format!("\u{2713} {} custom emoji", p.emoji));
    }
    out.push("\u{2713} Every message, back to the first one, with replies, reactions, pins, threads and files".into());
    out
}

pub fn becomes_copy(guild: Option<&str>) -> String {
    format!("This server is still empty, so it becomes a copy of {}.", guild.unwrap_or("the Discord server"))
}

pub fn keep_or_take(p: &Preview, guild: Option<&str>) -> String {
    format!(
        "Keep \u{201c}{}\u{201d}, or take {}\u{2019}s name and icon.",
        p.name.as_deref().unwrap_or("this server"),
        guild.unwrap_or("the Discord server")
    )
}

pub const HISTORY_BODY: &str = "Every Discord message back to the first one, with files and reactions. It slots in by date around the messages already here. Messages from before today don\u{2019}t go to Discord.";

pub fn emoji_line(p: &Preview) -> String {
    let mut s = if p.emoji == 0 { "The Discord server has none.".to_string() } else { format!("{} come over.", p.emoji) };
    if !p.emoji_clashes.is_empty() {
        let names: Vec<String> = p.emoji_clashes.iter().map(|n| format!(":{n}:")).collect();
        s.push_str(&format!(
            " {} share a name with yours ({}), so those stay as yours and Discord's aren't copied.",
            p.emoji_clashes.len(),
            names.join(", ")
        ));
    }
    s
}

pub const LINK_MENU: &str = "Link Discord";
pub const LINK_TITLE_ME: &str = "Link your Discord account";
pub const LINK_BODY_ME: &str = "Run /link on the bot in this server\u{2019}s Discord. It gives you a code only you can see. Enter it here and your Discord messages show under your name.";
pub const CODE: &str = "Code";
pub const CODE_PLACEHOLDER: &str = "ABCD2345";
pub const LINK: &str = "Link";
pub const CODE_REFUSED: &str = "That code didn't work. Run /link on Discord again for a new one.";

pub fn linked_toast(discord_name: Option<&str>) -> String {
    format!("Linked. Messages from {} now show as yours.", discord_name.unwrap_or("your Discord account"))
}

pub const OFFER_TITLE: &str = "Running a Discord server already?";
pub const OFFER_BODY: &str = "Bring it here: name, picture, channels, emoji and every message. You can keep both in step afterwards.";
pub const OFFER_GO: &str = "Bring a Discord server";
pub const NOT_NOW: &str = "Not now";

/// `DiscordOffer`'s "Not now", per server.
pub fn offer_key(host: &str) -> String {
    format!("gryt:discord-offer-dismissed:{host}")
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
        assert_eq!(linked_toast(Some("kari")), "Linked. Messages from kari now show as yours.");
    }

    #[test]
    fn channel_matches() {
        let c: Channels = serde_json::from_value(serde_json::json!({
            "gryt": [{ "id": "g1", "name": "general", "kind": "text" }, { "id": "g2", "name": "lobby", "kind": "voice" }, { "id": "g3", "name": "memes", "kind": "text" }],
            "discord": [
                { "id": "d1", "name": "general-chat", "kind": "text", "category": null, "target": "new", "suggested": "g1" },
                { "id": "d2", "name": "random", "kind": "text", "category": "Cats", "target": "skip", "suggested": null }
            ]
        }))
        .unwrap();
        let picks = c.picks();
        assert_eq!((picks["d1"].as_str(), picks["d2"].as_str()), ("g1", "skip"));
        assert_eq!(linked(&c.discord, &picks), 1);
        let opts = match_options(&c.discord[1], &c, &picks);
        assert_eq!(opts.iter().map(|o| o.1.as_str()).collect::<Vec<_>>(), vec!["new", "skip", "g3"]);
        assert_eq!(match_options(&c.discord[0], &c, &picks)[2].0, "# general \u{b7} suggested");
        assert_eq!(only_here(&c, &picks).unwrap(), "Only here, not on Discord: \u{1f50a} lobby, # memes. They stay on this server.");
        assert_eq!(matches_body(&c.discord, &picks)["matches"][0]["target"], "g1");
        assert_eq!(setup_pages(true).len(), 3);
        let p = Preview { emoji: 2, emoji_clashes: vec!["pepe".into()], ..Default::default() };
        assert_eq!(emoji_line(&p), "2 come over. 1 share a name with yours (:pepe:), so those stay as yours and Discord's aren't copied.");
    }
}
