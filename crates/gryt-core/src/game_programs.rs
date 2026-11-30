use std::collections::{HashMap, HashSet};

use serde_json::Value;

use crate::bug_report::cap_utf16;
use crate::rich_presence::CardType;
use crate::watched_programs::normalise_executable;

pub const DETECTION_KEY: &str = "gameDetection";
pub const ANSWERS_KEY: &str = "gameDetectAnswers";
pub const INTERVAL_MS: u64 = 10_000;
pub const CURATED_JSON: &str = include_str!("curated_games.json");

const GENERIC: [&str; 31] = [
    "game", "launcher", "start", "play", "client", "main", "app", "run", "setup", "install", "unity", "ue4", "ue5", "unrealengine", "godot", "java",
    "javaw", "python", "node", "electron", "chrome", "firefox", "msedge", "steam", "steamwebhelper", "update", "updater", "crashreporter", "bin",
    "win64", "win32",
];
const GENERIC_MORE: [&str; 2] = ["x64", "shipping"];
const LINUX_COMM_LENGTH: usize = 15;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Os {
    Windows,
    Mac,
    Linux,
}

impl Os {
    pub fn current() -> Self {
        if cfg!(windows) {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::Mac
        } else {
            Self::Linux
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Self::Windows => "win32",
            Self::Mac => "darwin",
            Self::Linux => "linux",
        }
    }

    pub fn from_word(word: &str) -> Option<Self> {
        [Self::Windows, Self::Mac, Self::Linux].into_iter().find(|o| o.word() == word)
    }

    fn lookups(self) -> Vec<Os> {
        if self == Self::Linux { vec![Self::Linux, Self::Windows] } else { vec![self] }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CuratedGame {
    pub name: String,
    pub ids: Vec<String>,
    pub exe: HashMap<Os, Vec<String>>,
    pub app: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ListedGame {
    pub id: String,
    pub programs: HashMap<Os, Vec<String>>,
}

fn is_id(id: &str) -> bool {
    (1..=32).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit())
}

pub fn read_game_list(value: &Value) -> Vec<CuratedGame> {
    let Some(games) = value.get("games").and_then(Value::as_array) else { return Vec::new() };
    let mut out = Vec::new();
    for entry in games {
        let name = entry.get("name").and_then(Value::as_str).map(|n| cap_utf16(crate::js::trim(n), 64).to_string()).unwrap_or_default();
        if name.is_empty() {
            continue;
        }
        let ids = entry
            .get("ids")
            .and_then(Value::as_array)
            .map(|l| l.iter().filter_map(Value::as_str).filter(|i| is_id(i)).map(String::from).collect())
            .unwrap_or_default();
        let mut exe = HashMap::new();
        for os in [Os::Windows, Os::Mac, Os::Linux] {
            let names: Vec<String> = entry
                .get("exe")
                .and_then(|e| e.get(os.word()))
                .and_then(Value::as_array)
                .map(|l| l.iter().filter_map(Value::as_str).map(crate::js::trim).filter(|n| !n.is_empty()).map(str::to_lowercase).collect())
                .unwrap_or_default();
            if !names.is_empty() {
                exe.insert(os, names);
            }
        }
        out.push(CuratedGame { name, ids, exe, app: entry.get("kind").and_then(Value::as_str) == Some("app") });
    }
    out
}

pub fn curated() -> Vec<CuratedGame> {
    serde_json::from_str(CURATED_JSON).map(|v: Value| read_game_list(&v)).unwrap_or_default()
}

pub fn name_for_app(games: &[CuratedGame], app_id: &str) -> Option<String> {
    games.iter().find(|g| g.ids.iter().any(|i| i == app_id)).map(|g| g.name.clone())
}

pub fn app_key(name: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for c in name.to_lowercase().chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            if dash && !out.is_empty() {
                out.push('-');
            }
            dash = false;
            out.push(c);
        } else {
            dash = true;
        }
    }
    format!("app:{}", out.chars().take(40).collect::<String>())
}

pub fn is_key(key: &str) -> bool {
    is_id(key) || key.strip_prefix("app:").is_some_and(|k| (1..=40).contains(&k.len()) && k.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'))
}

#[derive(Debug, Clone, PartialEq)]
pub struct KnownApp {
    pub name: Option<String>,
    pub app: bool,
    pub rpc_ids: Vec<String>,
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct ProgramIndex {
    pub by_program: HashMap<String, String>,
    pub known: HashMap<String, KnownApp>,
}

fn keys_for_name(raw: &str, os: Os) -> Vec<String> {
    let key = normalise_executable(raw);
    if key.encode_utf16().count() < 3 || GENERIC.contains(&key.as_str()) || GENERIC_MORE.contains(&key.as_str()) {
        return Vec::new();
    }
    let mut out = vec![key.clone()];
    if os == Os::Linux && key.encode_utf16().count() > LINUX_COMM_LENGTH {
        out.push(cap_utf16(&key, LINUX_COMM_LENGTH).to_string());
    }
    out
}

pub fn build_program_index(entries: &[ListedGame], os: Os, curated: &[CuratedGame]) -> ProgramIndex {
    let mut known: HashMap<String, KnownApp> = HashMap::new();
    let claim = |owners: &mut Vec<(String, Vec<String>)>, raw: &str, key: &str| {
        for name in keys_for_name(raw, os) {
            match owners.iter_mut().find(|(n, _)| *n == name) {
                Some((_, ids)) => {
                    if !ids.iter().any(|i| i == key) {
                        ids.push(key.to_string());
                    }
                }
                None => owners.push((name, vec![key.to_string()])),
            }
        }
    };
    let mut ours: Vec<(String, Vec<String>)> = Vec::new();
    for entry in curated {
        let key = entry.ids.first().cloned().unwrap_or_else(|| app_key(&entry.name));
        if !is_key(&key) {
            continue;
        }
        known.insert(key.clone(), KnownApp { name: Some(entry.name.clone()), app: entry.app, rpc_ids: entry.ids.clone() });
        for lookup in os.lookups() {
            for raw in entry.exe.get(&lookup).into_iter().flatten() {
                claim(&mut ours, raw, &key);
            }
        }
    }
    let mut theirs: Vec<(String, Vec<String>)> = Vec::new();
    for entry in entries {
        for lookup in os.lookups() {
            for raw in entry.programs.get(&lookup).into_iter().flatten() {
                claim(&mut theirs, raw, &entry.id);
            }
        }
    }
    let mut by_program = HashMap::new();
    for (name, ids) in &theirs {
        if ids.len() != 1 {
            continue;
        }
        by_program.insert(name.clone(), ids[0].clone());
        known.entry(ids[0].clone()).or_insert_with(|| KnownApp { name: None, app: false, rpc_ids: vec![ids[0].clone()] });
    }
    for (name, ids) in &ours {
        if ids.len() == 1 {
            by_program.insert(name.clone(), ids[0].clone());
        } else {
            by_program.remove(name);
        }
    }
    ProgramIndex { by_program, known }
}

fn running_keys(raw: &str, os: Os) -> Vec<String> {
    let path = raw.trim().replace('\\', "/");
    let mut keys = vec![normalise_executable(&path)];
    if os == Os::Mac {
        keys.extend(path.split('/').filter(|s| s.to_lowercase().ends_with(".app")).map(str::to_lowercase));
    }
    keys.retain(|k| !k.is_empty());
    keys
}

pub fn running_apps(running: &[String], index: &HashMap<String, String>, os: Os) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for raw in running {
        for key in running_keys(raw, os) {
            if let Some(id) = index.get(&key)
                && !found.contains(id)
            {
                found.push(id.clone());
            }
        }
    }
    found
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Show,
    Hide,
}

pub fn read_answers(value: Option<&Value>) -> Vec<(String, Answer)> {
    let Some(map) = value.and_then(Value::as_object) else { return Vec::new() };
    map.iter()
        .take(2000)
        .filter(|(id, _)| is_key(id))
        .filter_map(|(id, a)| match a.as_str() {
            Some("show") => Some((id.clone(), Answer::Show)),
            Some("hide") => Some((id.clone(), Answer::Hide)),
            _ => None,
        })
        .collect()
}

pub fn answers_json(answers: &[(String, Answer)]) -> Value {
    Value::Object(answers.iter().map(|(id, a)| (id.clone(), Value::String(if *a == Answer::Show { "show" } else { "hide" }.into()))).collect())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shown {
    pub app_id: String,
    pub since: i64,
}

#[derive(Debug, Default, PartialEq)]
pub struct Poll {
    pub asks: Vec<String>,
    pub changed: Option<Vec<Shown>>,
}

#[derive(Default)]
pub struct Detector {
    since: Vec<(String, i64)>,
    last: String,
}

impl Detector {
    pub fn poll(&mut self, running: &[String], index: &HashMap<String, String>, os: Os, answers: &[(String, Answer)], reporting: &HashSet<String>, now: i64) -> Poll {
        let apps = running_apps(running, index, os);
        self.since.retain(|(id, _)| apps.contains(id));
        let mut shown = Vec::new();
        let mut asks = Vec::new();
        for id in &apps {
            if !self.since.iter().any(|(s, _)| s == id) {
                self.since.push((id.clone(), now));
            }
            if reporting.contains(id) {
                continue;
            }
            match answers.iter().find(|(a, _)| a == id).map(|(_, a)| *a) {
                Some(Answer::Show) => shown.push(Shown { app_id: id.clone(), since: self.since.iter().find(|(s, _)| s == id).map_or(now, |(_, t)| *t) }),
                Some(Answer::Hide) => {}
                None => asks.push(id.clone()),
            }
        }
        shown.sort_by(|a, b| a.app_id.encode_utf16().cmp(b.app_id.encode_utf16()));
        let key = format!("{shown:?}");
        let changed = (key != self.last).then(|| {
            self.last = key;
            shown
        });
        Poll { asks, changed }
    }
}

pub fn detected_kind(index: &ProgramIndex, key: &str) -> Option<CardType> {
    index.known.get(key).is_some_and(|k| k.app).then_some(CardType::Using)
}
