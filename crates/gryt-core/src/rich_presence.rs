use crate::lang::{Msg, msg, tr};
use std::collections::HashSet;

use serde::Serialize;
use serde_json::{Map, Number, Value};

use crate::bug_report::cap_utf16;
use crate::discord_ipc::ActivityEvent;

pub const UNKNOWN_GAME: Msg = msg("A game");
pub const MIN_INTERVAL_MS: i64 = 15_000;
pub const LOG_MAX: usize = 50;
pub const CONSENT_KEY: &str = "richPresenceConsent";
pub const HIDDEN_KEY: &str = "richPresenceHidden";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CardType {
    Playing,
    Listening,
    Watching,
    Competing,
    Using,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CardParty {
    pub size: Number,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<Number>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CardButton {
    pub label: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RichCard {
    #[serde(rename = "type")]
    pub kind: CardType,
    pub name: String,
    #[serde(rename = "appId", skip_serializing_if = "Option::is_none")]
    pub app_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    #[serde(rename = "startedAt", skip_serializing_if = "Option::is_none")]
    pub started_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub party: Option<CardParty>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub buttons: Option<Vec<CardButton>>,
}

fn line(value: Option<&Value>, max: usize) -> Option<String> {
    let text = value?.as_str()?;
    let words: Vec<&str> = text.split(crate::js::is_space).filter(|w| !w.is_empty()).collect();
    let clean = words.join(" ");
    (!clean.is_empty()).then(|| cap_utf16(&clean, max).to_string())
}

fn to_ms(value: Option<&Value>) -> Option<i64> {
    let n = value?.as_f64().filter(|n| n.is_finite() && *n > 0.0)?;
    Some(if n < 1e12 { (n * 1000.0).floor() as i64 } else { n.floor() as i64 })
}

fn kind_of(value: Option<&Value>) -> CardType {
    match value.map(crate::js::string).as_deref() {
        Some("2") => CardType::Listening,
        Some("3") => CardType::Watching,
        Some("5") => CardType::Competing,
        _ => CardType::Playing,
    }
}

fn plain(n: &Number) -> Number {
    match n.as_f64() {
        Some(f) if f.fract() == 0.0 && f.abs() < 9e15 => Number::from(f as i64),
        _ => n.clone(),
    }
}

fn is_app_id(id: &str) -> bool {
    (1..=32).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit())
}

pub fn card_from_activity(activity: &Map<String, Value>, name: &str, app_id: Option<&str>) -> RichCard {
    let timestamps = activity.get("timestamps").and_then(Value::as_object);
    let size = activity.get("party").and_then(Value::as_object).and_then(|p| p.get("size")).and_then(Value::as_array);
    let party = size.and_then(|list| match (list.first(), list.get(1)) {
        (Some(Value::Number(size)), second) => Some(CardParty { size: plain(size), max: match second {
            Some(Value::Number(max)) => Some(plain(max)),
            _ => None,
        } }),
        _ => None,
    });
    let buttons: Vec<CardButton> = activity
        .get("buttons")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(Value::as_object)
                .filter_map(|b| Some((b.get("label")?.as_str()?, b.get("url")?.as_str()?)))
                .take(2)
                .map(|(label, url)| CardButton { label: cap_utf16(label, 32).to_string(), url: cap_utf16(url, 512).to_string() })
                .collect()
        })
        .unwrap_or_default();
    RichCard {
        kind: kind_of(activity.get("type")),
        name: cap_utf16(name, 64).to_string(),
        app_id: app_id.filter(|id| is_app_id(id)).map(String::from),
        details: line(activity.get("details"), 128),
        state: line(activity.get("state"), 128),
        started_at: to_ms(timestamps.and_then(|t| t.get("start"))),
        party,
        buttons: (!buttons.is_empty()).then_some(buttons),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SeenApp {
    pub id: String,
    pub name: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LogEntry {
    pub at: i64,
    pub app_id: Option<String>,
    pub name: Option<String>,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DetectedApp {
    pub app_id: String,
    pub since: i64,
    pub name: Option<String>,
    pub kind: Option<CardType>,
    pub details: Option<String>,
    pub state: Option<String>,
}

struct Live {
    connection: u64,
    app_id: String,
    card: RichCard,
    at: i64,
}

pub type Change = Option<RichCard>;

pub struct Board {
    name_for_app: Box<dyn Fn(&str) -> Option<String> + Send>,
    min_interval: i64,
    live: Vec<Live>,
    seen: Vec<(String, Option<String>)>,
    detected: Vec<DetectedApp>,
    hidden: HashSet<String>,
    sent: Option<RichCard>,
    sent_at: i64,
    deadline: Option<i64>,
    entries: Vec<LogEntry>,
}

impl Board {
    pub fn new(name_for_app: impl Fn(&str) -> Option<String> + Send + 'static) -> Self {
        Self {
            name_for_app: Box::new(name_for_app),
            min_interval: MIN_INTERVAL_MS,
            live: Vec::new(),
            seen: Vec::new(),
            detected: Vec::new(),
            hidden: HashSet::new(),
            sent: None,
            sent_at: i64::MIN / 2,
            deadline: None,
            entries: Vec::new(),
        }
    }

    fn add(&mut self, entry: LogEntry) {
        self.entries.push(entry);
        if self.entries.len() > LOG_MAX {
            self.entries.remove(0);
        }
    }

    fn pick(&self) -> Option<RichCard> {
        let mut best: Option<&Live> = None;
        for entry in self.live.iter().filter(|e| !self.hidden.contains(&e.app_id)) {
            if best.is_none_or(|b| entry.at >= b.at) {
                best = Some(entry);
            }
        }
        if let Some(best) = best {
            return Some(best.card.clone());
        }
        let found = self.detected.iter().find(|a| !self.hidden.contains(&a.app_id))?;
        let mut activity = Map::new();
        activity.insert("timestamps".into(), serde_json::json!({ "start": found.since }));
        if let Some(d) = &found.details {
            activity.insert("details".into(), d.clone().into());
        }
        if let Some(s) = &found.state {
            activity.insert("state".into(), s.clone().into());
        }
        let name = found.name.clone().or_else(|| (self.name_for_app)(&found.app_id)).unwrap_or_else(|| tr(UNKNOWN_GAME).to_string());
        let mut card = card_from_activity(&activity, &name, Some(&found.app_id));
        if let Some(kind) = found.kind {
            card.kind = kind;
        }
        Some(card)
    }

    fn flush(&mut self, now: i64) -> Option<Change> {
        self.deadline = None;
        let next = self.pick();
        if next == self.sent {
            return None;
        }
        self.sent = next.clone();
        self.sent_at = now;
        Some(next)
    }

    fn schedule(&mut self, now: i64) -> Option<Change> {
        let next = self.pick();
        if next == self.sent {
            self.deadline = None;
            return None;
        }
        if next.is_none() || now - self.sent_at >= self.min_interval {
            return self.flush(now);
        }
        if self.deadline.is_none() {
            self.deadline = Some((self.sent_at + self.min_interval).max(now));
        }
        None
    }

    pub fn deadline(&self) -> Option<i64> {
        self.deadline
    }

    pub fn tick(&mut self, now: i64) -> Option<Change> {
        match self.deadline {
            Some(at) if at <= now => self.flush(now),
            _ => None,
        }
    }

    pub fn update(&mut self, event: &ActivityEvent, now: i64) -> Option<Change> {
        let seen_name = |seen: &[(String, Option<String>)], id: &str| seen.iter().find(|(s, _)| s == id).and_then(|(_, n)| n.clone());
        match &event.activity {
            None => {
                self.live.retain(|e| e.connection != event.connection);
                let name = seen_name(&self.seen, &event.client_id);
                self.add(LogEntry { at: now, app_id: Some(event.client_id.clone()), name, text: tr("cleared its activity").into() });
            }
            Some(activity) => {
                let listed = (self.name_for_app)(&event.client_id);
                let given = line(activity.get("name"), 64);
                let shown = listed.or(given);
                match self.seen.iter_mut().find(|(id, _)| *id == event.client_id) {
                    Some(slot) => slot.1 = shown.clone(),
                    None => self.seen.push((event.client_id.clone(), shown.clone())),
                }
                let card = card_from_activity(activity, shown.as_deref().unwrap_or(tr(UNKNOWN_GAME)), Some(&event.client_id));
                let parts: Vec<&str> = [card.details.as_deref(), card.state.as_deref()].into_iter().flatten().filter(|s| !s.is_empty()).collect();
                let mut text = if parts.is_empty() { tr("sent an activity with no details").to_string() } else { parts.join(" \u{b7} ") };
                if self.hidden.contains(&event.client_id) {
                    text = format!("{text} {}", tr("(hidden by you)"));
                }
                let name = Some(card.name.clone());
                match self.live.iter_mut().find(|e| e.connection == event.connection) {
                    Some(previous) => {
                        let at = if previous.card == card { previous.at } else { now };
                        *previous = Live { connection: event.connection, app_id: event.client_id.clone(), card, at };
                    }
                    None => self.live.push(Live { connection: event.connection, app_id: event.client_id.clone(), card, at: now }),
                }
                self.add(LogEntry { at: now, app_id: Some(event.client_id.clone()), name, text });
            }
        }
        self.schedule(now)
    }

    pub fn set_hidden(&mut self, app_ids: &[String], now: i64) -> Option<Change> {
        self.hidden = app_ids.iter().cloned().collect();
        self.schedule(now)
    }

    pub fn set_detected(&mut self, apps: Vec<DetectedApp>, now: i64) -> Option<Change> {
        let before: HashSet<String> = self.detected.iter().map(|a| a.app_id.clone()).collect();
        for app in apps.iter().filter(|a| !before.contains(&a.app_id)) {
            let name = app.name.clone().or_else(|| (self.name_for_app)(&app.app_id));
            self.add(LogEntry { at: now, app_id: Some(app.app_id.clone()), name, text: tr("is running (spotted by its program)").into() });
        }
        self.detected = apps;
        self.schedule(now)
    }

    pub fn live_app_ids(&self) -> HashSet<String> {
        self.live.iter().map(|e| e.app_id.clone()).collect()
    }

    pub fn note(&mut self, text: &str, now: i64) {
        self.add(LogEntry { at: now, app_id: None, name: None, text: text.into() });
    }

    pub fn log(&self) -> &[LogEntry] {
        &self.entries
    }

    pub fn seen(&self) -> Vec<SeenApp> {
        self.seen.iter().map(|(id, name)| SeenApp { id: id.clone(), name: name.clone() }).collect()
    }

    pub fn current(&self) -> Option<&RichCard> {
        self.sent.as_ref()
    }

    pub fn reset(&mut self, now: i64) -> Option<Change> {
        self.live.clear();
        self.schedule(now)
    }
}

pub fn read_hidden(value: Option<&Value>) -> Vec<SeenApp> {
    let Some(list) = value.and_then(Value::as_array) else { return Vec::new() };
    let mut out: Vec<SeenApp> = Vec::new();
    for entry in list.iter().take(64) {
        let Some(id) = entry.get("id").and_then(Value::as_str).filter(|id| is_app_id(id)) else { continue };
        if out.iter().any(|a| a.id == id) {
            continue;
        }
        let name = entry.get("name").and_then(Value::as_str).map(|n| cap_utf16(n, 64).to_string());
        out.push(SeenApp { id: id.to_string(), name });
    }
    out
}
