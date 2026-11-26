//! `notificationPrefs.ts`: how loud each server, folder and channel is, on
//! this device. Local and never sent; most-specific wins, under a global
//! level that can only quieten.

use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Level {
    #[default]
    All,
    Mentions,
    None,
}

impl Level {
    pub fn parse(s: &str) -> Option<Level> {
        match s {
            "all" => Some(Level::All),
            "mentions" => Some(Level::Mentions),
            "none" => Some(Level::None),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Level::All => "all",
            Level::Mentions => "mentions",
            Level::None => "none",
        }
    }

    fn loudness(self) -> u8 {
        match self {
            Level::All => 2,
            Level::Mentions => 1,
            Level::None => 0,
        }
    }
}

/// `quieterOf`. The global ceiling is applied with this.
pub fn quieter_of(a: Level, b: Level) -> Level {
    if a.loudness() <= b.loudness() { a } else { b }
}

/// `isDmConversation`: a DM keeps its own level and never takes its server's or a folder's.
pub fn is_dm_conversation(id: &str) -> bool {
    id.starts_with("dm_")
}

/// A message just arrived, as `shouldNotifyForMessage` is asked about it.
pub struct Arrival<'a> {
    pub sender: Option<&'a str>,
    pub me: Option<&'a str>,
    pub in_thread: bool,
    pub viewing_this_server: bool,
    pub window_focused: bool,
    pub mentions_me: bool,
}

/// `shouldNotifyForMessage`: whether it badges, sounds and notifies, at the conversation's level under the ceiling.
pub fn should_notify(level: Level, a: &Arrival) -> bool {
    if a.me.is_some() && a.sender == a.me {
        return false;
    }
    // On screen in a focused window: in view, or one click away.
    if a.viewing_this_server && a.window_focused {
        return false;
    }
    if a.mentions_me {
        return level != Level::None;
    }
    // A plain thread reply is news about the thread, and the thread tracker holds it.
    !a.in_thread && level == Level::All
}

/// `globalOverrules`: whether the global level is what decides here.
pub fn global_overrules(global: Level, resolved: Level) -> bool {
    global.loudness() < resolved.loudness()
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ServerPrefs {
    pub server: Option<Level>,
    pub folders: BTreeMap<String, Level>,
    pub channels: BTreeMap<String, Level>,
}

impl ServerPrefs {
    fn is_empty(&self) -> bool {
        self.server.is_none() && self.folders.is_empty() && self.channels.is_empty()
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Prefs {
    pub global: Level,
    pub servers: BTreeMap<String, ServerPrefs>,
}

/// Where a channel sits: its folder, and what the server says it's heard at
/// until this person decides.
#[derive(Debug, Clone, Default)]
pub struct Placement {
    pub channel_id: String,
    pub parent: Option<String>,
    pub default_level: Option<Level>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    Server,
    Folder(String),
    Channel(String),
}

impl Prefs {
    /// `resolveInheritedLevel`: the folder or the server, quietened by the
    /// channel's default. The default only ever quietens.
    pub fn inherited(&self, host: &str, placement: Option<&Placement>) -> Level {
        let scope = self.servers.get(host);
        let mut level = scope.and_then(|s| s.server).unwrap_or_default();
        if let Some(folder) = placement.and_then(|p| p.parent.as_ref()).and_then(|f| scope?.folders.get(f)) {
            level = *folder;
        }
        match placement.and_then(|p| p.default_level) {
            Some(preset) => quieter_of(level, preset),
            None => level,
        }
    }

    /// `resolveLevel`: this person's own answer for the channel, else inherited.
    pub fn level(&self, host: &str, placement: Option<&Placement>) -> Level {
        let own = placement.and_then(|p| self.servers.get(host)?.channels.get(&p.channel_id));
        own.copied().unwrap_or_else(|| self.inherited(host, placement))
    }

    /// `resolveAnnounceLevel`: the level once the ceiling is applied.
    pub fn announce_level(&self, host: &str, placement: Option<&Placement>) -> Level {
        quieter_of(self.global, self.level(host, placement))
    }

    /// `conversationLevel` under the ceiling: what a message in `id` is announced at.
    pub fn conversation_level(&self, host: &str, id: &str, placement: Option<&Placement>) -> Level {
        let own = if is_dm_conversation(id) {
            self.servers.get(host).and_then(|s| s.channels.get(id)).copied().unwrap_or(Level::All)
        } else {
            self.level(host, placement)
        };
        quieter_of(self.global, own)
    }
    /// `isChannelMuted`: "Nothing", set or inherited. Not the ceiling, which
    /// quietens everything for a different reason.
    pub fn is_muted(&self, host: &str, placement: Option<&Placement>) -> bool {
        self.level(host, placement) == Level::None
    }

    /// `getOwnLevel`: what a scope is set to outright.
    pub fn own_level(&self, host: &str, scope: &Scope) -> Option<Level> {
        let entry = self.servers.get(host)?;
        match scope {
            Scope::Server => entry.server,
            Scope::Folder(id) => entry.folders.get(id).copied(),
            Scope::Channel(id) => entry.channels.get(id).copied(),
        }
    }

    /// `setNotificationLevel`. `None` clears it so it inherits again, which
    /// isn't the same as "all": a cleared channel follows its folder.
    pub fn set_level(&mut self, host: &str, scope: &Scope, level: Option<Level>) {
        let entry = self.servers.entry(host.to_string()).or_default();
        match scope {
            Scope::Server => entry.server = level,
            Scope::Folder(id) | Scope::Channel(id) => {
                let bag = if matches!(scope, Scope::Folder(_)) { &mut entry.folders } else { &mut entry.channels };
                match level {
                    Some(l) => {
                        bag.insert(id.clone(), l);
                    }
                    None => {
                        bag.remove(id);
                    }
                }
            }
        }
        if entry.is_empty() {
            self.servers.remove(host);
        }
    }
}

/// `parseStored`: the `gryt_notification_prefs` value, or the old flat map of hosts.
pub fn parse_stored(raw: &str) -> Prefs {
    use serde_json::Value;
    let Ok(Value::Object(outer)) = serde_json::from_str::<Value>(raw) else { return Prefs::default() };
    let (global, servers) = match outer.get("servers") {
        Some(Value::Object(nested)) => (outer.get("global").and_then(Value::as_str).and_then(Level::parse).unwrap_or_default(), nested.clone()),
        _ => (Level::All, outer),
    };
    let level = |v: &Value| v.as_str().and_then(Level::parse);
    let bag = |v: Option<&Value>| -> BTreeMap<String, Level> {
        v.and_then(Value::as_object).map(|m| m.iter().filter(|(id, _)| !id.is_empty()).filter_map(|(id, l)| Some((id.clone(), level(l)?))).collect()).unwrap_or_default()
    };
    let servers = servers
        .iter()
        .filter(|(host, _)| !host.is_empty())
        .filter_map(|(host, v)| {
            let v = v.as_object()?;
            let entry = ServerPrefs { server: v.get("server").and_then(level), folders: bag(v.get("folders")), channels: bag(v.get("channels")) };
            (!entry.is_empty()).then(|| (host.clone(), entry))
        })
        .collect();
    Prefs { global, servers }
}

/// What `persist` writes, in the nested shape.
pub fn stored_json(p: &Prefs) -> String {
    use serde_json::{json, Map, Value};
    let bag = |b: &BTreeMap<String, Level>| Value::Object(b.iter().map(|(id, l)| (id.clone(), json!(l.as_str()))).collect());
    let servers: Map<String, Value> = p
        .servers
        .iter()
        .map(|(host, e)| {
            let mut v = Map::new();
            if let Some(l) = e.server {
                v.insert("server".into(), json!(l.as_str()));
            }
            if !e.folders.is_empty() {
                v.insert("folders".into(), bag(&e.folders));
            }
            if !e.channels.is_empty() {
                v.insert("channels".into(), bag(&e.channels));
            }
            (host.clone(), Value::Object(v))
        })
        .collect();
    json!({ "global": p.global.as_str(), "servers": servers }).to_string()
}

pub const TITLE: &str = "Notifications";
pub const LEVEL_TITLE: &str = "Notification level";
pub const LEVEL_TEXT: &str = "Applies to every server. It can only quieten one, never make one louder \u{2014} a server you have already muted stays muted.";
pub const GLOBAL_LEVELS: &[(&str, Level)] = &[("Everything", Level::All), ("Only mentions", Level::Mentions), ("Nothing", Level::None)];
pub const PER_SERVER_TITLE: &str = "Per server";
pub const PER_SERVER_TEXT: &str = "How loud each server is on its own. Set from the right-click menu too \u{2014} this is the same setting, in one place.";
pub const NO_SERVERS: &str = "No servers yet. Join one and it will show up here.";
pub const OVERRIDES_TITLE: &str = "Channels and folders set differently";
pub const OVERRIDES_TEXT: &str = "Everything you've changed from its server's level, in one place.";
pub const NO_OVERRIDES: &str = "None yet. Right-click a channel or folder to set it differently from its server.";
pub const DESKTOP_TITLE: &str = "Desktop notifications";
pub const DESKTOP_TEXT: &str = "Show a notification when a message arrives somewhere you are not looking. Never plays its own sound \u{2014} the message sound below does that.";
pub const BADGE_TITLE: &str = "Unread message badge";
pub const BADGE_TEXT: &str = "Show an unread message count on the taskbar icon when the app is not focused.";

/// `MAX_BODY`: how much of a message goes in a notification before it is cut.
const MAX_BODY: usize = 140;

/// `notificationBody`, from the text already made plain.
pub fn notification_body(plain: &str, attachments: usize) -> String {
    let text = plain.trim();
    if !text.is_empty() {
        if text.chars().count() <= MAX_BODY {
            return text.to_string();
        }
        return text.chars().take(MAX_BODY - 1).chain(['\u{2026}']).collect();
    }
    match attachments {
        0 => "Sent a message".into(),
        1 => "Sent an attachment".into(),
        n => format!("Sent {n} attachments"),
    }
}
/// The select's options; `None` is Default.
pub const CHOICES: &[(&str, Option<Level>)] = &[("Default", None), ("Everything", Some(Level::All)), ("Only mentions", Some(Level::Mentions)), ("Nothing", Some(Level::None))];

pub fn choice_label(level: Option<Level>) -> &'static str {
    CHOICES.iter().find(|(_, l)| *l == level).map(|(n, _)| *n).unwrap_or("Default")
}

/// `LEVEL_WORDS`, for "Default (only mentions)".
pub fn level_words(level: Level) -> &'static str {
    match level {
        Level::All => "everything",
        Level::Mentions => "only mentions",
        Level::None => "nothing",
    }
}

/// `NotificationLevelMenu`'s four choices, "Default" last and saying what it
/// comes out as.
pub fn menu_choices(inherited: Level) -> Vec<(String, Option<Level>)> {
    vec![
        ("Everything".into(), Some(Level::All)),
        ("Only mentions".into(), Some(Level::Mentions)),
        ("Nothing".into(), Some(Level::None)),
        (format!("Default ({})", level_words(inherited)), None),
    ]
}

/// What the menu says when the ceiling beats the scope's own level.
pub fn menu_overruled(global: Level) -> &'static str {
    if global == Level::None { "Everything is muted in settings" } else { "Settings limits this to mentions" }
}

/// `OVERRULED_BY`, under a server whose own level the ceiling beats.
pub fn overruled_by(global: Level) -> &'static str {
    if global == Level::None { "Muted by your global level" } else { "Limited to mentions by your global level" }
}

/// `hiddenMutedRows`: the item ids the sidebar leaves out while muted channels are hidden, and
/// how many channels that is. Muted means "nothing"; `keep` holds channel ids drawn regardless.
pub fn hidden_muted_rows(
    prefs: &Prefs,
    host: &str,
    items: &[crate::sidebar::Item],
    defaults: &[(String, Option<Level>)],
    keep: &[String],
) -> (std::collections::BTreeSet<String>, usize) {
    use crate::sidebar::Kind;
    let folders: std::collections::HashSet<&str> =
        items.iter().filter(|i| i.kind == Kind::Folder).map(|i| i.id.as_str()).collect();
    // A later entry wins, as a `Map` built from the list does.
    let defaults: std::collections::HashMap<&str, Option<Level>> =
        defaults.iter().map(|(id, level)| (id.as_str(), *level)).collect();
    let mut rows = std::collections::BTreeSet::new();
    let mut shown_in: std::collections::HashSet<String> = Default::default();
    let mut hidden_in: Vec<String> = Vec::new();
    let mut count = 0;
    for item in items.iter().filter(|i| i.kind == Kind::Channel) {
        let channel_id = item.channel_id.clone().unwrap_or_else(|| item.id.clone());
        // A parent that isn't a real folder is the top level, as the sidebar draws it.
        let parent = item.parent_item_id.clone().filter(|p| folders.contains(p.as_str()));
        let placement = Placement {
            default_level: defaults.get(channel_id.as_str()).copied().flatten(),
            channel_id: channel_id.clone(),
            parent: parent.clone(),
        };
        let hide = prefs.level(host, Some(&placement)) == Level::None && !keep.contains(&channel_id);
        if hide {
            rows.insert(item.id.clone());
            count += 1;
        }
        if let Some(parent) = parent {
            if hide {
                hidden_in.push(parent);
            } else {
                shown_in.insert(parent);
            }
        }
    }
    // Only a folder that had channels and lost them all. An empty one isn't muted.
    for folder in hidden_in {
        if !shown_in.contains(&folder) {
            rows.insert(folder);
        }
    }
    (rows, count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_prefs_round_trip_and_read_the_old_flat_shape() {
        let mut p = Prefs { global: Level::Mentions, ..Default::default() };
        p.set_level("a:1", &Scope::Server, Some(Level::None));
        p.set_level("a:1", &Scope::Channel("c".into()), Some(Level::All));
        p.set_level("b:2", &Scope::Folder("f".into()), Some(Level::Mentions));
        assert_eq!(parse_stored(&stored_json(&p)), p);
        let flat = parse_stored(r#"{"a:1":{"server":"none","channels":{"c":"loud","d":"mentions"}},"":{"server":"none"}}"#);
        assert_eq!(flat.global, Level::All);
        assert_eq!(flat.servers.len(), 1);
        assert_eq!(flat.own_level("a:1", &Scope::Channel("d".into())), Some(Level::Mentions));
        assert_eq!(flat.own_level("a:1", &Scope::Channel("c".into())), None);
        assert_eq!(parse_stored("not json"), Prefs::default());
    }

    #[test]
    fn a_notification_body_is_the_text_cut_at_140_or_says_what_was_sent() {
        assert_eq!(notification_body("  hi  ", 2), "hi");
        let long = "a".repeat(200);
        let cut = notification_body(&long, 0);
        assert_eq!(cut.chars().count(), 140);
        assert!(cut.ends_with('\u{2026}'));
        assert_eq!(notification_body("", 0), "Sent a message");
        assert_eq!(notification_body("", 1), "Sent an attachment");
        assert_eq!(notification_body("", 3), "Sent 3 attachments");
    }

    fn at(channel: &str, parent: Option<&str>, default_level: Option<Level>) -> Placement {
        Placement { channel_id: channel.into(), parent: parent.map(str::to_string), default_level }
    }

    #[test]
    fn most_specific_wins_and_clearing_inherits() {
        let mut p = Prefs::default();
        p.set_level("h", &Scope::Server, Some(Level::Mentions));
        p.set_level("h", &Scope::Folder("f".into()), Some(Level::None));
        let c = at("c", Some("f"), None);
        assert_eq!(p.level("h", Some(&c)), Level::None);
        p.set_level("h", &Scope::Channel("c".into()), Some(Level::All));
        assert_eq!(p.level("h", Some(&c)), Level::All);
        p.set_level("h", &Scope::Channel("c".into()), None);
        assert_eq!(p.level("h", Some(&c)), Level::None);
        p.set_level("h", &Scope::Folder("f".into()), None);
        p.set_level("h", &Scope::Server, None);
        assert!(p.servers.is_empty());
    }

    #[test]
    fn a_channel_default_only_quietens() {
        let p = Prefs::default();
        assert_eq!(p.level("h", Some(&at("c", None, Some(Level::Mentions)))), Level::Mentions);
        let mut q = Prefs::default();
        q.set_level("h", &Scope::Server, Some(Level::None));
        assert_eq!(q.level("h", Some(&at("c", None, Some(Level::All)))), Level::None);
    }

    #[test]
    fn the_ceiling_quietens_but_does_not_mute() {
        let mut p = Prefs { global: Level::None, ..Default::default() };
        assert_eq!(p.announce_level("h", None), Level::None);
        assert!(!p.is_muted("h", None));
        assert!(global_overrules(Level::Mentions, Level::All));
        p.global = Level::All;
        p.set_level("h", &Scope::Server, Some(Level::None));
        assert!(p.is_muted("h", None));
    }

    #[test]
    fn a_message_notifies_unless_its_yours_in_view_or_too_quiet() {
        let a = |sender, viewing, focused, mentions, thread| Arrival { sender: Some(sender), me: Some("me"), in_thread: thread, viewing_this_server: viewing, window_focused: focused, mentions_me: mentions };
        assert!(should_notify(Level::All, &a("x", false, true, false, false)));
        assert!(should_notify(Level::All, &a("x", true, false, false, false)), "this server, but the window is in the back");
        assert!(!should_notify(Level::All, &a("me", false, false, false, false)));
        assert!(!should_notify(Level::All, &a("x", true, true, false, false)));
        assert!(!should_notify(Level::Mentions, &a("x", false, false, false, false)));
        assert!(should_notify(Level::Mentions, &a("x", false, false, true, true)), "a mention counts in a thread too");
        assert!(!should_notify(Level::All, &a("x", false, false, false, true)));
        assert!(!should_notify(Level::None, &a("x", false, false, true, false)));
    }

    #[test]
    fn a_dm_keeps_its_own_level_under_the_ceiling() {
        let mut p = Prefs::default();
        p.set_level("h", &Scope::Server, Some(Level::None));
        assert_eq!(p.conversation_level("h", "dm_abc", None), Level::All);
        p.global = Level::Mentions;
        assert_eq!(p.conversation_level("h", "dm_abc", None), Level::Mentions);
    }
}
