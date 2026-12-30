use crate::lang::{Msg, msg, tr};
use crate::trf;
use std::collections::BTreeMap;

use serde_json::Value;

pub const NAMES_KEY: &str = "richPresenceNames";
pub const NAME_MAX: usize = 64;
pub const HELD_NOTICE_KEY: &str = "richPresenceHeldNotice";

pub const TITLE: Msg = msg("Rich Presence");
pub const ASK: Msg = msg("Lots of games tell Discord what you\u{2019}re up to, like the map you\u{2019}re on or how full your party is. Gryt can pick that up and show it under your name.");
pub const HOW_1: Msg = msg("To do it, Gryt opens the same local connection Discord listens on. While Gryt has it, games report to Gryt instead of Discord. Any program on this computer can talk to that connection, not only games, so you can hide one here once it shows up.");
pub const HOW_2: Msg = msg("People on your servers see the game\u{2019}s name and what it says about your game. When a game sends an app number Gryt has no name for, Gryt sends us that number and nothing else, so it has a name for everyone the next day. Nothing else leaves this computer.");
pub const TURN_ON: Msg = msg("Turn on");
pub const TURN_OFF: Msg = msg("Turn off");
pub const TURN_OFF_TEXT: Msg = msg("Gryt lets go of the connection, and Discord gets it back the next time it starts.");
pub const SHOWING_NOW: Msg = msg("Showing now:");
pub const HIDDEN: &str = "hidden";
pub const SHOW: Msg = msg("Show");
pub const HIDE: Msg = msg("Hide");
pub const RECEIVES: Msg = msg("What Gryt receives");
pub const LOG_EMPTY: Msg = msg("Nothing yet. Start a game that has Discord Rich Presence and it shows up here within a few seconds. Games that don\u{2019}t have it, like CS2, never connect: add those under Programs you add instead.");
pub const NAME_IT: Msg = msg("Name it");
pub const RENAME: Msg = msg("Rename");
pub const SUGGEST: Msg = msg("Suggest for everyone");
pub const NAME_PLACEHOLDER: Msg = msg("Game name");
pub const DETECT_TITLE: Msg = msg("Spot games and apps");
pub const DETECT_TEXT: Msg = msg("For games like CS2 and apps like Figma. Gryt asks once for each before it shows anything.");
pub const DETECT_HOW_1: Msg = msg("Every ten seconds Gryt checks which programs are running against a public list of about 10,000 games and a few apps. The list of what you have running never leaves this computer.");
pub const DETECT_HOW_2: Msg = msg("The first time it spots a game it asks whether to show it. Say no and it never shows or asks again. A game that reports for itself always wins, since it says more.");
pub const SHOWN: Msg = msg("shown");
pub const NEVER_SHOWN: Msg = msg("never shown");
pub const DONT_SHOW: Msg = msg("Don\u{2019}t show");
pub const REMOVE: Msg = msg("Remove");
pub const HELPER_KEY: &str = "presenceHelper";
pub const HELPER_TITLE: Msg = msg("Gryt helper");
pub const HELPER_ABOUT: Msg = msg("Games only talk to whoever opens the connection first. The Gryt helper is a small program that starts when you log in, so it usually gets there before Discord does. It holds on to what games say until you open Gryt.");
pub const HELPER_COST: Msg = msg("While it has the connection, games report to Gryt instead of Discord, even when Gryt is closed.");
pub const HELPER_TURN_ON: Msg = msg("Turn on the Gryt helper");
pub const HELPER_TURN_OFF: Msg = msg("Turn off the Gryt helper");
pub const HELPER_WARNING_HINT: Msg = msg("It starts when you log in, so it can get there before Discord.");
pub const HELPER_NEEDS_APPROVAL: Msg = msg("macOS needs you to allow it first. Open System Settings, then General, then Login Items, and turn on Gryt Chat.");
pub const HELPER_OFF_NOTE: Msg = msg("Turning it off stops it now and takes it out of your startup programs.");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Socket {
    Off,
    Holding,
    Yielded,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SocketLine {
    pub text: String,
    pub warn: bool,
    pub fix: Option<String>,
}

pub fn socket_line(state: Socket, holder: Option<(&str, bool)>) -> SocketLine {
    let line = |text: &str, warn: bool, fix: Option<String>| SocketLine { text: text.into(), warn, fix };
    match (state, holder) {
        (Socket::Holding, _) => line(tr("Gryt has the game connection. Games you start now report to Gryt instead of Discord."), false, None),
        (Socket::Off, _) => line("", false, None),
        (_, Some((name, true))) => SocketLine {
            text: trf!("{name} is holding the game connection, so games report to {name} instead of Gryt.", name),
            warn: true,
            fix: Some(trf!("Quit {name} and Gryt takes the connection over a few seconds later. No restart needed.", name)),
        },
        (_, Some((name, false))) => SocketLine {
            text: trf!("{name} is holding the game connection, so games can\u{2019}t reach Gryt.", name),
            warn: true,
            fix: Some(trf!("Quit {name} and Gryt takes the connection over a few seconds later.", name)),
        },
        (_, None) => line(tr("Another program is holding the game connection, so games can\u{2019}t reach Gryt."), true, Some(tr("Gryt keeps checking, and takes the connection as soon as it\u{2019}s free.").into())),
    }
}

pub fn helper_state_line(enabled: bool, needs_approval: bool, error: Option<&str>) -> Option<(String, bool)> {
    if let Some(error) = error {
        return Some((trf!("The helper couldn\u{2019}t be set up: {why}", why = error), true));
    }
    if enabled && needs_approval {
        return Some((tr(HELPER_NEEDS_APPROVAL).to_string(), true));
    }
    enabled.then(|| (tr("The Gryt helper is on. It starts when you log in.").to_string(), false))
}

pub fn held_notice(name: &str) -> String {
    trf!("{name} got to the game connection first, so games report to {name} instead of Gryt. Settings, under Profile, says how to fix it.", name)
}

pub fn unknown_app(id: &str) -> String {
    trf!("Unknown app {id}", id)
}

pub fn suggest_url(id: &str, name: &str) -> String {
    let title = crate::cloud::encode(&trf!("Add a game: {name}", name));
    let body = crate::cloud::encode(&trf!("Discord application id: {id}\nName: {name}\n\nFound through Gryt's Rich Presence, where it showed as an unknown app.", id, name));
    format!("https://github.com/Gryt-chat/rich-presence/issues/new?title={title}&body={body}")
}

fn is_id(id: &str) -> bool {
    (1..=32).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit())
}

pub fn read_names(value: Option<&Value>) -> BTreeMap<String, String> {
    let Some(map) = value.and_then(Value::as_object) else { return BTreeMap::new() };
    map.iter()
        .take(500)
        .filter(|(id, _)| is_id(id))
        .filter_map(|(id, name)| {
            let name = crate::bug_report::cap_utf16(name.as_str()?.trim(), NAME_MAX);
            (!name.is_empty()).then(|| (id.clone(), name.to_string()))
        })
        .collect()
}

pub fn with_name(mut names: BTreeMap<String, String>, id: &str, name: &str) -> Option<BTreeMap<String, String>> {
    if !is_id(id) {
        return None;
    }
    let clean = crate::bug_report::cap_utf16(name.trim(), NAME_MAX);
    if clean.is_empty() {
        names.remove(id);
    } else {
        names.insert(id.to_string(), clean.to_string());
    }
    Some(names)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_discord_holder_gets_the_restart_free_fix() {
        let line = socket_line(Socket::Yielded, Some(("Discord", true)));
        assert!(line.warn);
        assert!(line.fix.unwrap().ends_with("No restart needed."));
        assert_eq!(socket_line(Socket::Off, None).text, "");
        assert!(!socket_line(Socket::Holding, Some(("Discord", true))).warn);
    }

    #[test]
    fn the_helper_line_says_what_went_wrong_or_that_it_is_on() {
        assert_eq!(helper_state_line(false, false, None), None);
        assert_eq!(helper_state_line(true, false, None), Some(("The Gryt helper is on. It starts when you log in.".into(), false)));
        assert!(helper_state_line(true, false, Some("no")).unwrap().1);
        assert_eq!(helper_state_line(true, true, None), Some((tr(HELPER_NEEDS_APPROVAL).into(), true)));
        assert_eq!(helper_state_line(false, true, None), None);
    }

    #[test]
    fn names_are_kept_for_numeric_ids_and_trimmed() {
        let read = read_names(Some(&json!({ "123": " Factorio ", "abc": "No", "7": "  ", "8": 5 })));
        assert_eq!(read, BTreeMap::from([("123".to_string(), "Factorio".to_string())]));
        let next = with_name(read, "9", "New").unwrap();
        assert_eq!(next.len(), 2);
        assert_eq!(with_name(next, "9", " ").unwrap().len(), 1);
        assert!(with_name(BTreeMap::new(), "x", "y").is_none());
    }

    #[test]
    fn the_suggestion_link_carries_the_id() {
        let url = suggest_url("5", "A B");
        assert!(url.contains("title=Add%20a%20game%3A%20A%20B") && url.contains("Discord%20application%20id%3A%205"));
    }
}
