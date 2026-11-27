//! `messaging.ts` and `handlers/plugins.ts`: the pipe between a client plugin and the server plugin with its id.

use std::sync::{LazyLock, Weak};

use regex::Regex;
use serde_json::{Map, Value, json};

use crate::http::State;
use crate::rate::Rule;
use crate::socket::Conn;

pub const MAX_TOPIC_LENGTH: usize = 64;
pub const MAX_PAYLOAD_BYTES: usize = 8 * 1024;
const MAX_PAYLOAD_DEPTH: usize = 8;
const MAX_PAYLOAD_NODES: usize = 512;
const FORBIDDEN_KEYS: [&str; 3] = ["__proto__", "constructor", "prototype"];

// Spelled out rather than `(?i)`: Rust's case folding lets the Kelvin sign through, JS's doesn't.
static TOPIC: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9][A-Za-z0-9._:-]{0,63}$").unwrap());

/// `RL_PLUGIN_MESSAGE`: per member, per plugin.
const RULE: Rule = Rule { limit: 30, window_ms: 10_000, ban_ms: None, score_per_action: 0.5, max_score: 10.0, score_decay_ms: 2_000 };

/// `readTopic`.
pub fn read_topic(v: Option<&Value>) -> Result<String, String> {
    let topic = v.and_then(Value::as_str).map(crate::js::trim).filter(|t| !t.is_empty()).ok_or("a topic is required")?;
    if crate::js::len(topic) > MAX_TOPIC_LENGTH {
        return Err(format!("a topic may be at most {MAX_TOPIC_LENGTH} characters"));
    }
    if !TOPIC.is_match(topic) {
        return Err("a topic may contain letters, digits, dot, dash, colon and underscore, starting with a letter or digit".into());
    }
    Ok(topic.to_string())
}

/// `inspectPayload`: structure, then size. `None` is `undefined`, which JSON can't carry.
/// shortcut: a lone surrogate never gets here, since the socket layer drops a packet serde can't parse.
pub fn inspect_payload(data: Option<&Value>) -> Result<usize, String> {
    let data = data.ok_or("that payload cannot be sent as JSON")?;
    let mut stack = vec![(data, 0)];
    let mut nodes = 0;
    while let Some((value, depth)) = stack.pop() {
        nodes += 1;
        if nodes > MAX_PAYLOAD_NODES {
            return Err(format!("a message may contain at most {MAX_PAYLOAD_NODES} values"));
        }
        match value {
            Value::Array(_) | Value::Object(_) if depth >= MAX_PAYLOAD_DEPTH => return Err(format!("a message may nest at most {MAX_PAYLOAD_DEPTH} deep")),
            Value::Array(a) => stack.extend(a.iter().map(|e| (e, depth + 1))),
            Value::Object(o) => {
                for (k, v) in o {
                    if FORBIDDEN_KEYS.contains(&k.as_str()) {
                        return Err(format!("a message may not contain a \"{k}\" key"));
                    }
                    stack.push((v, depth + 1));
                }
            }
            _ => {}
        }
    }
    let bytes = data.to_string().len();
    if bytes > MAX_PAYLOAD_BYTES {
        return Err(format!("a message may be at most {MAX_PAYLOAD_BYTES} bytes"));
    }
    Ok(bytes)
}

/// `send` on a plugin's messaging: false when refused, with the reason in the log.
pub(super) fn send(state: &Weak<State>, id: &str, req: &Value) -> bool {
    let warn = |what: String| eprintln!("[{id}] plugin {id} {what}");
    let Some(state) = state.upgrade() else {
        warn("sent a message before the server was accepting connections".into());
        return false;
    };
    let topic = match read_topic(req.get("topic")) {
        Ok(t) => t,
        Err(r) => {
            warn(format!("tried to send on an invalid topic: {r}"));
            return false;
        }
    };
    let data = req.get("data").cloned().unwrap_or(Value::Null);
    if let Err(r) = inspect_payload(Some(&data)) {
        warn(format!("tried to send a message it cannot: {r}"));
        return false;
    }
    let wanted: Option<Vec<&str>> = req.get("to").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).collect());
    let envelope = json!({ "pluginId": id, "topic": topic, "data": data });
    let mut clients: Vec<(String, crate::http::Client)> = state.clients.lock().unwrap().iter().map(|(k, c)| (k.clone(), c.clone())).collect();
    clients.sort_by_key(|(_, c)| c.seq);
    let sockets = state.sockets.lock().unwrap();
    for (socket_id, c) in clients {
        // Somebody mid-join has a temporary id and no member behind it yet.
        let Some(sid) = c.server_user_id.filter(|s| !s.is_empty() && !s.starts_with("temp_")) else { continue };
        if wanted.as_ref().is_some_and(|w| !w.contains(&sid.as_str())) {
            continue;
        }
        if let Some(s) = sockets.get(&socket_id) {
            s.emit("plugin:message", envelope.clone());
        }
    }
    true
}

fn refuse(conn: &Conn, error: &str, plugin_id: &str, extra: Map<String, Value>, message: &str) {
    let mut e = Map::new();
    e.insert("error".into(), error.into());
    e.insert("pluginId".into(), plugin_id.into());
    e.extend(extra);
    e.insert("message".into(), message.into());
    conn.emit("plugin:error", Value::Object(e));
}

/// `plugin:message` from a member's client. Checks the sender, the plugin id, the topic and the size.
pub(crate) fn from_client(state: &State, conn: &Conn, p: &Value) {
    let Some(db) = &state.db else { return };
    let auth = match crate::send::require_auth(&db.lock().unwrap(), state, conn, p, crate::time::now_ms()) {
        Ok(Some(a)) => a,
        Ok(None) => return,
        Err(e) => return eprintln!("plugin:message failed {e}"),
    };
    let plugin_id = p.get("pluginId").and_then(Value::as_str).map(crate::js::trim).unwrap_or_default();
    // Before the rate limit: a client running a plugin this server doesn't isn't misbehaving.
    if plugin_id.is_empty() || !super::is_listening(plugin_id) {
        return;
    }
    let v = crate::rate::check_as(state, &format!("plugin:message:{plugin_id}"), Some(&auth.server_user_id), None, &RULE);
    if !v.allowed {
        let extra = v.retry_after_ms.map(|ms| Map::from_iter([("retryAfterMs".to_string(), json!(ms))])).unwrap_or_default();
        return refuse(conn, "rate_limited", plugin_id, extra, "Too many plugin messages. Slow down.");
    }
    let topic = match read_topic(p.get("topic")) {
        Ok(t) => t,
        Err(r) => return refuse(conn, "invalid_topic", plugin_id, Map::new(), &r),
    };
    if let Err(r) = inspect_payload(p.get("data")) {
        return refuse(conn, "invalid_payload", plugin_id, Map::from_iter([("limit".to_string(), json!(MAX_PAYLOAD_BYTES))]), &r);
    }
    let nickname = state.clients.lock().unwrap().get(&conn.id).and_then(|c| c.nickname.clone());
    super::deliver(plugin_id, json!({ "topic": topic, "data": p.get("data"), "userId": auth.server_user_id, "nickname": nickname }));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `messaging_corpus.json` is `readTopic` and `inspectPayload` run by the TS server on each input.
    #[test]
    fn topics_and_payloads_are_judged_as_ts_judges_them() {
        let corpus: Value = serde_json::from_str(include_str!("messaging_corpus.json")).unwrap();
        for case in corpus["topics"].as_array().unwrap() {
            let got = match read_topic(case.get("input")) {
                Ok(topic) => json!({ "ok": true, "topic": topic }),
                Err(reason) => json!({ "ok": false, "reason": reason }),
            };
            assert_eq!(got, case["output"], "{}", case["input"]);
        }
        for case in corpus["payloads"].as_array().unwrap() {
            let got = match inspect_payload(case.get("input")) {
                Ok(bytes) => json!({ "ok": true, "bytes": bytes }),
                Err(reason) => json!({ "ok": false, "reason": reason }),
            };
            assert_eq!(got, case["output"], "{:?}", case.get("input"));
        }
    }
}
