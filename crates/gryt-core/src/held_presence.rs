//! `heldVoicePresence.ts`: a member whose socket changed, a restarted server or
//! a reconnect, keeps the voice state they had until the new socket says where
//! they are or their media stops arriving.
//!
//! The roster is `server:clients` as `(socket id, client)` in the order the
//! object has, since which of a member's two sockets wins depends on it. Clients
//! stay JSON so every field the server sends comes through.

use serde_json::{Map, Value};

pub type Roster = Vec<(String, Value)>;

/// A member's last `hasJoinedChannel` entry and the socket that sent it, by serverUserId.
pub type HeldPresence = Vec<(String, Held)>;

#[derive(Debug, Clone, PartialEq)]
pub struct Held {
    pub socket_id: String,
    pub client: Value,
}

/// What a restarted server forgets until the member announces again.
const HELD_FIELDS: [&str; 11] = [
    "hasJoinedChannel",
    "voiceChannelId",
    "isConnectedToVoice",
    "streamID",
    "isMuted",
    "isDeafened",
    "cameraEnabled",
    "cameraStreamID",
    "screenShareEnabled",
    "screenShareVideoStreamID",
    "screenShareAudioStreamID",
];

/// JavaScript truthiness for a JSON value.
fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Some(Value::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

fn user_of(client: &Value) -> Option<&str> {
    client.get("serverUserId").and_then(Value::as_str)
}

fn joined(client: &Value) -> bool {
    truthy(client.get("hasJoinedChannel"))
}

/// Sets `key` in an ordered list: in place when it's there, at the end when it isn't, as an object does.
fn upsert<T>(list: &mut Vec<(String, T)>, key: &str, value: T) {
    match list.iter_mut().find(|(k, _)| k == key) {
        Some(slot) => slot.1 = value,
        None => list.push((key.to_string(), value)),
    }
}

/// `holdVoicePresence`: the roster to draw, and what to hold for the next one.
pub fn hold_voice_presence(fresh: &Roster, held: &HeldPresence, media_live: &dyn Fn(&Value) -> bool) -> (Roster, HeldPresence) {
    let mut next: HeldPresence = Vec::new();
    let mut socket_by_user: Vec<(String, String)> = Vec::new();
    for (socket_id, client) in fresh {
        let Some(user) = user_of(client).filter(|u| !u.is_empty()) else { continue };
        // A second socket for one user is a second device; the one in voice wins.
        if !socket_by_user.iter().any(|(u, _)| u == user) || joined(client) {
            upsert(&mut socket_by_user, user, socket_id.clone());
        }
        if joined(client) {
            upsert(&mut next, user, Held { socket_id: socket_id.clone(), client: client.clone() });
        }
    }

    let mut clients = fresh.clone();
    for (user, last) in held {
        if next.iter().any(|(u, _)| u == user) {
            continue;
        }
        let socket_id = socket_by_user.iter().find(|(u, _)| u == user).map(|(_, s)| s.clone());
        // The same socket saying it isn't in voice is somebody who left.
        if socket_id.as_deref() == Some(last.socket_id.as_str()) || !media_live(&last.client) {
            continue;
        }
        next.push((user.clone(), last.clone()));
        let base = socket_id
            .as_deref()
            .and_then(|s| fresh.iter().find(|(id, _)| id == s))
            .map_or(&last.client, |(_, c)| c);
        let mut merged: Map<String, Value> = base.as_object().cloned().unwrap_or_default();
        for key in HELD_FIELDS {
            if let Some(v) = last.client.get(key) {
                merged.insert(key.to_string(), v.clone());
            }
        }
        upsert(&mut clients, socket_id.as_deref().unwrap_or(&last.socket_id), Value::Object(merged));
    }
    (clients, next)
}

/// `resolveSelfClientId`: your socket's entry while the roster has it, otherwise
/// the one with your serverUserId, the one in voice first.
pub fn resolve_self_client_id(clients: &Roster, socket_id: Option<&str>, self_user: Option<&str>) -> Option<String> {
    if let Some(s) = socket_id.filter(|s| !s.is_empty() && clients.iter().any(|(id, _)| id == s)) {
        return Some(s.to_string());
    }
    let Some(me) = self_user.filter(|u| !u.is_empty()) else { return socket_id.map(str::to_string) };
    let mine: Vec<&(String, Value)> = clients.iter().filter(|(_, c)| user_of(c) == Some(me)).collect();
    mine.iter()
        .find(|(_, c)| joined(c))
        .or(mine.first())
        .map(|(id, _)| id.clone())
        .or_else(|| socket_id.map(str::to_string))
}

/// `heldKey`: a member's serverUserId, or the socket when they have none.
pub fn held_key<'a>(client_id: &'a str, client: &'a Value) -> &'a str {
    match client.get("serverUserId") {
        Some(Value::String(s)) => s,
        _ => client_id,
    }
}

/// `keepInVoice`: drops members the roster no longer has in voice, so a rejoin starts clean.
pub fn keep_in_voice<T: Clone>(by_user: &[(String, T)], roster: &Roster) -> Vec<(String, T)> {
    let in_voice: Vec<&str> = roster.iter().filter(|(_, c)| joined(c)).map(|(id, c)| held_key(id, c)).collect();
    by_user.iter().filter(|(k, _)| in_voice.contains(&k.as_str())).cloned().collect()
}

/// `byRosterClientId`: the same reports keyed by the roster's socket ids, as tiles look them up.
pub fn by_roster_client_id<T: Clone>(by_user: &[(String, T)], roster: &Roster) -> Vec<(String, T)> {
    roster
        .iter()
        .filter_map(|(id, c)| by_user.iter().find(|(k, _)| k == held_key(id, c)).map(|(_, v)| (id.clone(), v.clone())))
        .collect()
}
