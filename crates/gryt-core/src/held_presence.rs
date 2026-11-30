use serde_json::{Map, Value};

pub type Roster = Vec<(String, Value)>;

pub type HeldPresence = Vec<(String, Held)>;

#[derive(Debug, Clone, PartialEq)]
pub struct Held {
    pub socket_id: String,
    pub client: Value,
}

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

fn upsert<T>(list: &mut Vec<(String, T)>, key: &str, value: T) {
    match list.iter_mut().find(|(k, _)| k == key) {
        Some(slot) => slot.1 = value,
        None => list.push((key.to_string(), value)),
    }
}

pub fn hold_voice_presence(fresh: &Roster, held: &HeldPresence, media_live: &dyn Fn(&Value) -> bool) -> (Roster, HeldPresence) {
    let mut next: HeldPresence = Vec::new();
    let mut socket_by_user: Vec<(String, String)> = Vec::new();
    for (socket_id, client) in fresh {
        let Some(user) = user_of(client).filter(|u| !u.is_empty()) else { continue };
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

pub fn held_key<'a>(client_id: &'a str, client: &'a Value) -> &'a str {
    match client.get("serverUserId") {
        Some(Value::String(s)) => s,
        _ => client_id,
    }
}

pub fn keep_in_voice<T: Clone>(by_user: &[(String, T)], roster: &Roster) -> Vec<(String, T)> {
    let in_voice: Vec<&str> = roster.iter().filter(|(_, c)| joined(c)).map(|(id, c)| held_key(id, c)).collect();
    by_user.iter().filter(|(k, _)| in_voice.contains(&k.as_str())).cloned().collect()
}

pub fn by_roster_client_id<T: Clone>(by_user: &[(String, T)], roster: &Roster) -> Vec<(String, T)> {
    roster
        .iter()
        .filter_map(|(id, c)| by_user.iter().find(|(k, _)| k == held_key(id, c)).map(|(_, v)| (id.clone(), v.clone())))
        .collect()
}
