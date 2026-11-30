use std::collections::{BTreeMap, BTreeSet};

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::Aes256Gcm;
use serde_json::{json, Map, Value};

use crate::notification_prefs::{quieter_of, Level, Placement, Prefs};
use crate::server_pins::base64url_decode;

pub const CAPABILITY_REFRESH_MS: i64 = 30 * 24 * 60 * 60 * 1000;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct DmKeys {
    pub device: String,
    pub keys: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PushState {
    pub token: Option<String>,
    pub caps: BTreeMap<String, String>,
    pub issued: BTreeMap<String, f64>,
    pub keys: BTreeMap<String, String>,
    pub opens: BTreeSet<String>,
    pub dm: BTreeMap<String, DmKeys>,
}

pub fn is_preview_key(s: &str) -> bool {
    s.len() == 43 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn entries(v: Option<&Value>) -> Vec<(String, Value)> {
    match v {
        Some(Value::Object(m)) => m.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
        Some(Value::Array(a)) => a.iter().enumerate().map(|(i, v)| (i.to_string(), v.clone())).collect(),
        Some(Value::String(s)) => s.chars().enumerate().map(|(i, c)| (i.to_string(), Value::String(c.into()))).collect(),
        _ => Vec::new(),
    }
}

fn js_number(n: f64) -> Value {
    if n.fract() == 0.0 && n.abs() < 9e15 { json!(n as i64) } else { json!(n) }
}

impl PushState {
    pub fn parse(raw: Option<&str>) -> PushState {
        let Some(Ok(Value::Object(value))) = raw.map(serde_json::from_str::<Value>) else { return PushState::default() };
        let mut s = PushState { token: value.get("token").and_then(Value::as_str).map(String::from), ..Default::default() };
        for (host, cap) in entries(value.get("caps")) {
            if let Value::String(cap) = cap {
                s.caps.insert(host, cap);
            }
        }
        let has_cap = |caps: &BTreeMap<String, String>, host: &str| caps.get(host).is_some_and(|c| !c.is_empty());
        for (host, at) in entries(value.get("issued")) {
            if let (Some(at), true) = (at.as_f64(), has_cap(&s.caps, &host)) {
                s.issued.insert(host, at);
            }
        }
        for (host, key) in entries(value.get("keys")) {
            if let (Some(key), true) = (key.as_str().filter(|k| is_preview_key(k)), has_cap(&s.caps, &host)) {
                s.keys.insert(host, key.to_string());
            }
        }
        for (host, yes) in entries(value.get("opens")) {
            if yes == Value::Bool(true) && has_cap(&s.caps, &host) {
                s.opens.insert(host);
            }
        }
        for (host, v) in entries(value.get("dm")) {
            let keys: Vec<String> = match v.get("k") {
                Some(Value::Array(k)) => k.iter().filter_map(Value::as_str).filter(|k| is_preview_key(k)).map(String::from).collect(),
                _ => Vec::new(),
            };
            if let (Some(device), true) = (v.get("d").and_then(Value::as_str), has_cap(&s.caps, &host) && !keys.is_empty()) {
                s.dm.insert(host, DmKeys { device: device.to_string(), keys });
            }
        }
        s
    }

    pub fn to_json(&self) -> Value {
        let mut out = json!({
            "token": self.token,
            "caps": self.caps,
            "issued": self.issued.iter().map(|(h, at)| (h.clone(), js_number(*at))).collect::<Map<_, _>>(),
            "keys": self.keys,
        });
        if !self.opens.is_empty() {
            out["opens"] = self.opens.iter().map(|h| (h.clone(), Value::Bool(true))).collect::<Map<_, _>>().into();
        }
        if !self.dm.is_empty() {
            out["dm"] = self.dm.iter().map(|(h, d)| (h.clone(), json!({ "d": d.device, "k": d.keys }))).collect::<Map<_, _>>().into();
        }
        out
    }

    pub fn capability_is_fresh(&self, host: &str, now: i64) -> bool {
        self.caps.get(host).is_some_and(|c| !c.is_empty()) && self.issued.get(host).is_some_and(|at| (now as f64) - at < CAPABILITY_REFRESH_MS as f64)
    }
}

pub fn push_level(prefs: &Prefs, host: &str) -> Level {
    quieter_of(prefs.global, prefs.servers.get(host).and_then(|s| s.server).unwrap_or(Level::All))
}

pub fn is_background(app_state: &str) -> bool {
    app_state == "background"
}

fn field_candidates<'a>(response: &'a Value, field: &str) -> [Option<&'a Value>; 3] {
    let request = response.get("notification").and_then(|n| n.get("request"));
    let at = |path: &[&str]| path.iter().try_fold(request?, |v, k| v.get(*k));
    [at(&["content", "data", field]), at(&["trigger", "payload", field]), at(&["trigger", "remoteMessage", "data", field])]
}

pub fn tag_from_response(response: &Value) -> Option<String> {
    let is_tag = |s: &str| s.len() == 16 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    field_candidates(response, "c").into_iter().flatten().filter_map(Value::as_str).find(|s| is_tag(s)).map(String::from)
}

pub fn preview_from_response(response: &Value) -> Option<String> {
    field_candidates(response, "p").into_iter().flatten().filter_map(Value::as_str).find(|s| !s.is_empty()).map(String::from)
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Preview {
    pub t: String,
    pub s: Option<String>,
    pub b: String,
    pub o: Option<String>,
    pub m: Option<String>,
    pub dm: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Tap {
    Friends,
    You,
    Conversation { id: String, at: Option<String> },
    Channel { id: String, at: Option<String> },
}

pub fn tap_target(preview: Option<&Preview>) -> Option<Tap> {
    let p = preview?;
    let o = p.o.as_deref().filter(|o| !o.is_empty())?;
    if o.starts_with("friend:") {
        return Some(Tap::Friends);
    }
    if o.starts_with("device:") {
        return Some(Tap::You);
    }
    let (id, at) = (o.to_string(), p.m.clone().filter(|m| !m.is_empty()));
    Some(if p.dm { Tap::Conversation { id, at } } else { Tap::Channel { id, at } })
}

pub fn muted_conversations(prefs: &Prefs, host: &str, channels: &[(&str, Option<Level>)]) -> Vec<String> {
    let mut muted = BTreeSet::new();
    for (id, default_level) in channels {
        let placement = Placement { channel_id: id.to_string(), parent: None, default_level: *default_level };
        if prefs.level(host, Some(&placement)) == Level::None {
            muted.insert(id.to_string());
        }
    }
    for (id, level) in prefs.servers.get(host).map(|s| &s.channels).into_iter().flatten() {
        if *level == Level::None {
            muted.insert(id.clone());
        }
    }
    muted.into_iter().collect()
}

pub fn loud_conversations(prefs: &Prefs, host: &str, channels: &[(&str, Option<Level>)]) -> Vec<String> {
    let mut loud: Vec<String> = channels
        .iter()
        .filter(|(id, default_level)| {
            let placement = Placement { channel_id: id.to_string(), parent: None, default_level: *default_level };
            prefs.announce_level(host, Some(&placement)) == Level::All
        })
        .map(|(id, _)| id.to_string())
        .collect();
    loud.sort();
    loud
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PushChoice {
    Yes,
    No,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PushStep {
    Ask,
    Register,
    Unregister,
    Wait,
}

pub fn push_step(level: Level, choice: Option<PushChoice>, os_allows: bool, on_screen: bool) -> PushStep {
    if level == Level::None || choice == Some(PushChoice::No) || !os_allows {
        return PushStep::Unregister;
    }
    if choice == Some(PushChoice::Yes) {
        return PushStep::Register;
    }
    if on_screen { PushStep::Ask } else { PushStep::Wait }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PushFields {
    pub c: Option<String>,
    pub p: Option<String>,
    pub t: Option<String>,
    pub b: Option<String>,
}

pub fn push_fields(payload: &Value) -> Option<PushFields> {
    let payload = payload.as_object().filter(|p| !p.contains_key("actionIdentifier"))?;
    let mut fields = payload.get("data")?.as_object()?.clone();
    if let Some(Value::String(inner)) = fields.get("dataString") {
        if let Value::Object(inner) = serde_json::from_str::<Value>(inner).ok()? {
            fields.extend(inner);
        }
    }
    let text = |k: &str| fields.get(k).and_then(Value::as_str).map(String::from);
    let out = PushFields { c: text("c"), p: text("p"), t: text("t"), b: text("b") };
    let filled = |v: &Option<String>| v.as_deref().is_some_and(|s| !s.is_empty());
    (filled(&out.c) && filled(&out.b)).then_some(out)
}

fn strict_base64url(text: &str) -> Option<Vec<u8>> {
    let shaped = !text.is_empty() && text.len() % 4 != 1 && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    shaped.then(|| base64url_decode(text)).flatten()
}

pub(crate) fn preview_from_plain(plain: &[u8]) -> Option<Preview> {
    let value: Value = serde_json::from_str(&String::from_utf8_lossy(plain)).ok()?;
    let text = |k: &str| value.get(k).and_then(Value::as_str).map(String::from);
    Some(Preview { t: text("t")?, b: text("b")?, s: text("s"), o: text("o"), m: text("m"), dm: value.get("d").and_then(Value::as_f64) == Some(1.0) })
}

pub fn open_preview(blob: &str, tag: &str, key: &str) -> Option<Preview> {
    let raw = strict_base64url(blob)?;
    let secret: [u8; 32] = strict_base64url(key)?.try_into().ok()?;
    if raw.len() <= 29 || raw[0] != 1 {
        return None;
    }
    let aad = format!("gryt-push-1|{tag}");
    let nonce: [u8; 12] = raw[1..13].try_into().ok()?;
    let plain = Aes256Gcm::new(&secret.into()).decrypt(&nonce.into(), Payload { msg: &raw[13..], aad: aad.as_bytes() }).ok()?;
    preview_from_plain(&plain)
}
