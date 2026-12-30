use crate::lang::{Msg, msg};
use crate::lang::tr;
use crate::{trf, trn};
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
    pub fn waiting(&self) -> bool {
        self.configured && (self.status != "linked" || self.copy.status == "running")
    }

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
        self.guild.as_ref().and_then(|g| g.name.clone()).unwrap_or_else(|| tr("your Discord server").into())
    }

    pub fn direction(&self) -> &str {
        self.direction.as_deref().unwrap_or("both")
    }
}

pub const STEPS: [Msg; 5] = [msg("Your Discord app"), msg("Invite the bot"), msg("Pick what to link"), msg("Copy history"), msg("Live")];

pub const DIRECTIONS: [(&str, Msg, Msg); 3] = [
    ("to_gryt", msg("Discord \u{2192} Gryt"), msg("Copy it all here and keep new messages coming. Discord stays the main place.")),
    ("both", msg("Both ways"), msg("Same channels and messages on both sides. Whatever happens on one shows up on the other.")),
    ("to_discord", msg("Gryt \u{2192} Discord"), msg("Post what's said here into Discord, for people who haven't moved yet.")),
];

pub fn direction_label(d: &str) -> &'static str {
    match d {
        "to_gryt" => tr("Discord \u{2192} Gryt"),
        "to_discord" => tr("Gryt \u{2192} Discord"),
        _ => "both ways",
    }
}

pub const SYNC_KINDS: [(&str, Msg); 9] = [
    ("messages", msg("Messages")),
    ("edits", msg("Edits")),
    ("deletes", msg("Deletes")),
    ("replies", msg("Replies")),
    ("reactions", msg("Reactions")),
    ("emoji", msg("Custom emoji")),
    ("pins", msg("Pins")),
    ("threads", msg("Threads")),
    ("files", msg("Files")),
];

pub const TITLE: &str = "Discord";
pub const INTRO: Msg = msg("Link one Discord server to this one. Messages, replies, reactions, pins and threads show up on both sides, matched message for message.");
pub const MAKE_APP: Msg = msg("Make a Discord app for this server");
pub const PORTAL_URL: &str = "https://discord.com/developers/applications";
pub const STEP_PORTAL: Msg = msg("Open the {portal} and make a new application. Call it what the bot should be called.");
pub const PORTAL: Msg = msg("Discord Developer Portal");
pub const INTENTS: Msg = msg("Under Bot, turn on {first} and {second}.");
pub const INTENTS_THEN_RECONNECT: Msg = msg("Under Bot, turn on {first} and {second}. Then press Reconnect.");
pub const STEP_COPY: Msg = msg("Copy the application ID and the bot token into the boxes below.");
pub const APP_ID: Msg = msg("Application ID");
pub const APP_ID_PLACEHOLDER: &str = "1290384756102938475";
pub const BOT_TOKEN: Msg = msg("Bot token");
pub const NEW_BOT_TOKEN: Msg = msg("New bot token");
pub const TOKEN_HELP: Msg = msg("It stays on this server and never reaches anyone's app.");
pub const CONNECT: Msg = msg("Connect");
pub const RECONNECT: Msg = msg("Reconnect");
pub const CONNECTING: Msg = msg("Connecting to Discord\u{2026}");
pub const TOKEN_INVALID: Msg = msg("Discord says the bot\u{2019}s token doesn\u{2019}t work any more");
pub const TOKEN_INVALID_BODY: Msg = msg("That happens when the app is deleted or its token is reset. Make a new token under Bot in the Developer Portal, or a new app if this one is gone, and paste it here.");
pub const INTENTS_OFF: Msg = msg("An intent the bot needs is off");
pub const ADD_BOT: Msg = msg("Add the bot to your Discord server");
pub const INVITE_BODY: Msg = msg("You need Manage Server there. The link asks only for what the bot uses: reading and sending messages, webhooks, reactions, pins and threads. Not Administrator.");
pub const OPEN_INVITE: Msg = msg("Open invite link");
pub const COPY_LINK: Msg = msg("Copy link");
pub const INVITE_COPIED: Msg = msg("Invite link copied");
pub const WAITING_FOR_BOT: Msg = msg("Waiting for the bot to join\u{2026}");
pub const UNLINK: Msg = msg("Unlink Discord");
pub const UNLINK_BODY: Msg = msg("Stops the bridge and logs the bot out. Everything already copied stays here.");
pub const FAILED: Msg = msg("That didn't work. Try again in a moment.");
pub const COPY_BODY: Msg = msg("It runs on the server, so you can close this. New messages already come through live.");
pub const COPY_FAILED: Msg = msg("The copy stopped partway. Starting it again picks up where it left off.");
pub const TRY_AGAIN: Msg = msg("Try again");
pub const WHICH_WAY: Msg = msg("Which way");
pub const WHAT_CROSSES: Msg = msg("What crosses over");
pub const SYNC_NEW: Msg = msg("Sync new Discord channels");
pub const SYNC_NEW_HINT: Msg = msg("Off, and a channel made on Discord later is left out until you add it here.");

pub fn removed(guild: &str) -> String {
    trf!("The bot was removed from {server}", server = guild)
}

pub fn guild_line(g: Option<&Guild>) -> String {
    let mut bits = vec![tr("The bot is in this Discord server").to_string()];
    if let Some(c) = g.and_then(|g| g.channels) {
        bits.push(trn!(c, "{count} channel", "{count} channels"));
    }
    if let Some(m) = g.and_then(|g| g.members) {
        bits.push(trn!(m, "{count} member", "{count} members"));
    }
    bits.join(" \u{b7} ")
}

pub fn count(n: u64) -> String {
    crate::lang::number(n)
}

pub fn ago(iso: Option<&str>, now_ms: i64) -> String {
    let Some(at) = iso.and_then(crate::protocol::iso_to_ms) else { return tr("no messages yet").into() };
    let s = ((now_ms - at) as f64 / 1000.0).round().max(0.0) as i64;
    let whole = |unit: f64| (s as f64 / unit).round() as i64;
    match s {
        0 => tr("last message now").into(),
        1..60 => trn!(s, "last message {count} second ago", "last message {count} seconds ago"),
        60..3600 => trn!(whole(60.0), "last message {count} minute ago", "last message {count} minutes ago"),
        3600..86400 => trn!(whole(3600.0), "last message {count} hour ago", "last message {count} hours ago"),
        _ if whole(86400.0) == 1 => tr("last message yesterday").into(),
        _ => trn!(whole(86400.0), "last message {count} day ago", "last message {count} days ago"),
    }
}

pub fn copying_title(guild: &str, paused: bool) -> String {
    if paused { trf!("Copying {server} is paused", server = guild) } else { trf!("Copying {server}", server = guild) }
}

pub fn channel_state(c: &ChannelProgress, current: Option<&str>) -> String {
    if c.done {
        trn!(c.messages, "Done \u{b7} {count} message", "Done \u{b7} {count} messages", count = count(c.messages))
    } else if current == Some(c.name.as_str()) {
        tr("Copying\u{2026}").into()
    } else {
        tr("Waiting").into()
    }
}

pub fn copy_totals(p: &Progress) -> String {
    trf!(
        "{messages} messages and {files} files so far. Discord lets a bot read 100 messages at a time and slows it down past that, so a big server copies at its own pace.",
        messages = count(p.messages_imported),
        files = count(p.files_stored)
    )
}

pub fn live_line(b: &Bridge, linked: usize, now_ms: i64) -> String {
    let stats = b.stats.clone().unwrap_or_default();
    [
        trf!("Live \u{b7} {direction}", direction = direction_label(b.direction())),
        trn!(linked, "{count} channel", "{count} channels"),
        ago(stats.last_message_at.as_deref(), now_ms),
        trn!(stats.messages_matched, "{count} message matched", "{count} messages matched", count = count(stats.messages_matched)),
    ]
    .join(" \u{b7} ")
}

pub fn toggle_off(off: &[String], kind: &str, on: bool) -> Vec<String> {
    if on { off.iter().filter(|k| *k != kind).cloned().collect() } else { off.iter().cloned().chain([kind.to_string()]).collect() }
}

pub fn refusal(body: &[u8]) -> String {
    serde_json::from_slice::<serde_json::Value>(body)
        .ok()
        .and_then(|v| v.get("message").and_then(|m| m.as_str()).map(crate::lang::server))
        .unwrap_or_else(|| tr(FAILED).into())
}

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

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Channels {
    #[serde(default)]
    pub discord: Vec<DiscordChannel>,
    #[serde(default)]
    pub gryt: Vec<GrytChannel>,
}

impl Channels {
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

pub fn match_options(d: &DiscordChannel, c: &Channels, picks: &std::collections::BTreeMap<String, String>) -> Vec<(String, String)> {
    let taken: std::collections::BTreeMap<&str, &str> =
        picks.iter().filter(|(_, t)| *t != "new" && *t != "skip").map(|(d, t)| (t.as_str(), d.as_str())).collect();
    let mut out = vec![
        (if d.kind == "voice" { trf!("+ New voice channel \u{201c}{name}\u{201d}", name = d.name) } else { trf!("+ New channel \u{201c}{name}\u{201d}", name = d.name) }, "new".to_string()),
        (tr("\u{2013} Skip, don't link it").to_string(), "skip".to_string()),
    ];
    for g in c.gryt.iter().filter(|g| g.kind == d.kind && taken.get(g.id.as_str()).is_none_or(|o| *o == d.id)) {
        let mut label = format!("{} {}", sign(&g.kind), g.name);
        if d.suggested.as_deref() == Some(g.id.as_str()) {
            label = format!("{label} \u{b7} {}", tr("suggested"));
        }
        out.push((label, g.id.clone()));
    }
    out
}

pub fn only_here(c: &Channels, picks: &std::collections::BTreeMap<String, String>) -> Option<String> {
    let names: Vec<String> = c.gryt.iter().filter(|g| !picks.values().any(|t| *t == g.id)).map(|g| format!("{} {}", sign(&g.kind), g.name)).collect();
    (!names.is_empty()).then(|| trf!("Only here, not on Discord: {channels}. They stay on this server.", channels = names.join(", ")))
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Person {
    pub discord_user_id: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub avatar_id: Option<String>,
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
    let base = if p.messages > 0 { trn!(p.messages, "{count} message", "{count} messages", count = count(p.messages)) } else { tr("No messages copied yet").into() };
    if p.proof.as_deref() == Some("code") { format!("{base} \u{b7} {}", tr("proved with /link")) } else { base }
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
    pub fn fallback() -> Preview {
        Preview { has_messages: true, ..Default::default() }
    }
}

pub fn setup_pages(empty: bool) -> &'static [&'static str] {
    if empty { &["which", "members", "start"] } else { &["which", "channels", "members", "start"] }
}

pub const LATER: Msg = msg("You can change this later in the Live step.");
pub const MATCH_TITLE: Msg = msg("Match the channels");
pub const MATCH_BODY: Msg = msg("We guessed matches by name, ignoring emoji, dashes and words like \u{201c}chat\u{201d}. Check them, then change any that are wrong. Each Discord channel goes to one channel here, and a matched channel moves into its Discord folder.");
pub const VOICE_NOTE: Msg = msg("Voice channels get linked too, so names and order stay in step. The voice itself isn\u{2019}t bridged.");
pub const MATCHES_REFUSED: Msg = msg("Each Discord channel goes to one channel here. Check for two going to the same one.");
pub const LINK_TITLE: Msg = msg("Link existing members");
pub const LINK_BODY: Msg = msg("Someone who\u{2019}s on both? Pick their member here and their Discord messages show under that member. Skip anyone you\u{2019}re not sure about: they can link themselves later with /link on the bot. Switch someone off and nothing of theirs is copied.");
pub const NOBODY: Msg = msg("Nobody from Discord yet.");
pub const NOT_LINKED: Msg = msg("Not linked \u{b7} pick a member");
pub const NO_MEMBER: Msg = msg("No member by that name, or they\u{2019}re linked already");
pub const TO_DISCORD_TITLE: Msg = msg("Members posted to Discord");
pub const TO_DISCORD_BODY: Msg = msg("Switch someone off and what they write here stays here.");
pub const WAIT_BIG: Msg = msg("Big servers take a while. It runs on the server, so you can close this while it copies.");
pub const PEOPLE_BODY: Msg = msg("Link a Discord account to a member here, and their messages show under their own name on both sides. Until then they show with their Discord name and a Discord badge.");
pub const CHANNELS_BODY: Msg = msg("Change a match any time. New messages follow it right away; history is only copied again if you ask.");
pub const MATCHES_SAVED: Msg = msg("Channel matches saved");

pub fn stop_syncing(name: Option<&str>) -> String {
    name.map_or_else(|| tr("Stop syncing them?").into(), |channel| trf!("Stop syncing {channel}?", channel))
}

pub fn channels_summary(linked: usize, skipped: usize) -> String {
    trf!("{linked} linked, {skipped} skipped", linked, skipped)
}

pub fn comes_over(p: &Preview, guild: Option<&str>, linked: usize) -> Vec<String> {
    let mut out = vec![
        trf!("\u{2713} Name and picture: \u{201c}{server}\u{201d} becomes {discord}", server = p.name.as_deref().unwrap_or(tr("this server")), discord = guild.unwrap_or(tr("the Discord name"))),
        trn!(p.roles, "\u{2713} {count} role, with names and colours. People get theirs when they\u{2019}re linked.", "\u{2713} {count} roles, with names and colours. People get theirs when they\u{2019}re linked."),
        trn!(linked, "\u{2713} {count} channel, with names, topics, folders and order. Voice channels too, without the voice.", "\u{2713} {count} channels, with names, topics, folders and order. Voice channels too, without the voice."),
    ];
    if p.emoji > 0 {
        out.push(trn!(p.emoji, "\u{2713} {count} custom emoji", "\u{2713} {count} custom emoji"));
    }
    out.push(tr("\u{2713} Every message, back to the first one, with replies, reactions, pins, threads and files").into());
    out
}

pub fn becomes_copy(guild: Option<&str>) -> String {
    guild.map_or_else(|| tr("This server is still empty, so it becomes a copy of the Discord server.").into(), |server| trf!("This server is still empty, so it becomes a copy of {server}.", server))
}

pub fn keep_or_take(p: &Preview, guild: Option<&str>) -> String {
    trf!(
        "Keep \u{201c}{mine}\u{201d}, or take {theirs}\u{2019}s name and icon.",
        mine = p.name.as_deref().unwrap_or(tr("this server")),
        theirs = guild.unwrap_or(tr("the Discord server"))
    )
}

pub const HISTORY_BODY: Msg = msg("Every Discord message back to the first one, with files and reactions. It slots in by date around the messages already here. Messages from before today don\u{2019}t go to Discord.");

pub fn emoji_line(p: &Preview) -> String {
    let mut s = if p.emoji == 0 { tr("The Discord server has none.").to_string() } else { trn!(p.emoji, "{count} come over.", "{count} come over.") };
    if !p.emoji_clashes.is_empty() {
        let names: Vec<String> = p.emoji_clashes.iter().map(|n| format!(":{n}:")).collect();
        s.push(' ');
        s.push_str(&trn!(
            p.emoji_clashes.len(),
            "{count} share a name with yours ({names}), so those stay as yours and Discord's aren't copied.",
            "{count} share a name with yours ({names}), so those stay as yours and Discord's aren't copied.",
            names =
            names.join(", ")
        ));
    }
    s
}

pub const LINK_MENU: Msg = msg("Link Discord");
pub const LINK_TITLE_ME: Msg = msg("Link your Discord account");
pub const LINK_BODY_ME: Msg = msg("Run /link on the bot in this server\u{2019}s Discord. It gives you a code only you can see. Enter it here and your Discord messages show under your name.");
pub const CODE: Msg = msg("Code");
pub const CODE_PLACEHOLDER: &str = "ABCD2345";
pub const LINK: Msg = msg("Link");
pub const CODE_REFUSED: Msg = msg("That code didn't work. Run /link on Discord again for a new one.");

pub fn linked_toast(discord_name: Option<&str>) -> String {
    discord_name.map_or_else(|| tr("Linked. Messages from your Discord account now show as yours.").into(), |name| trf!("Linked. Messages from {name} now show as yours.", name))
}

pub const OFFER_TITLE: Msg = msg("Running a Discord server already?");
pub const OFFER_BODY: Msg = msg("Bring it here: name, picture, channels, emoji and every message. You can keep both in step afterwards.");
pub const OFFER_GO: Msg = msg("Bring a Discord server");
pub const NOT_NOW: Msg = msg("Not now");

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
        assert_eq!(refusal(b"{}"), tr(FAILED));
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
