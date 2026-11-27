//! The interactive manager, `gryt` with no arguments: internal/app's model, update and views.

use std::collections::{HashMap, HashSet};

use crate::config::{Profile, SHARED_STORAGE, Store};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum State {
    Running,
    Stopped,
    Unknown,
    Unhealthy,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    Dashboard,
    Logs,
}

pub struct App {
    pub store: Store,
    version: String,
    pub profiles: Vec<Profile>,
    pub states: HashMap<String, State>,
    pub selected: usize,
    pub width: usize,
    pub height: usize,
    pub mode: Mode,
    pub logs: String,
    pub busy: bool,
    pub notice: String,
    pub err: String,
    pub update_tag: String,
    pub updating: bool,
    pub shared_up: bool,
    pub versions: HashMap<String, String>,
    pub server_latest: String,
    pub containers: HashMap<String, bool>,
    pub working: HashSet<String>,
}

#[derive(Clone)]
pub(crate) struct Entry {
    pub profile: Option<Profile>,
    pub label: &'static str,
    pub container: &'static str,
    pub role: &'static str,
}

impl Entry {
    pub fn key(&self) -> String {
        self.profile.as_ref().map_or(self.container.to_string(), |p| p.id.clone())
    }
}

pub(crate) struct Actions {
    pub start: bool,
    pub stop: bool,
    pub restart: bool,
}

pub(crate) fn available_actions(running: bool, unknown: bool) -> Actions {
    if unknown {
        Actions { start: true, stop: true, restart: true }
    } else if running {
        Actions { start: false, stop: true, restart: true }
    } else {
        Actions { start: true, stop: false, restart: false }
    }
}

impl App {
    pub fn new(store: Store, version: &str) -> App {
        App {
            store,
            version: version.into(),
            profiles: Vec::new(),
            states: HashMap::new(),
            selected: 0,
            width: 100,
            height: 30,
            mode: Mode::Dashboard,
            logs: String::new(),
            busy: false,
            notice: String::new(),
            err: String::new(),
            update_tag: String::new(),
            updating: false,
            shared_up: false,
            versions: HashMap::new(),
            server_latest: String::new(),
            containers: HashMap::new(),
            working: HashSet::new(),
        }
    }

    pub(crate) fn entries(&self) -> Vec<Entry> {
        let mut list: Vec<Entry> = self
            .profiles
            .iter()
            .map(|p| Entry { profile: Some(p.clone()), label: "", container: "", role: "" })
            .collect();
        if self.profiles.is_empty() {
            return list;
        }
        list.push(Entry { profile: None, label: "Voice (SFU)", container: "gryt-sfu", role: "carries voice for every server here" });
        if self.profiles.iter().any(|p| p.storage_backend == SHARED_STORAGE) {
            list.push(Entry {
                profile: None,
                label: "Object store",
                container: "gryt-minio",
                role: "holds uploads for the servers set up on it",
            });
        }
        list
    }

    pub(crate) fn selected_entry(&self) -> Option<Entry> {
        self.entries().get(self.selected).cloned()
    }

    pub(crate) fn selected_profile(&self) -> Option<Profile> {
        self.selected_entry()?.profile?;
        self.profiles.get(self.selected).cloned()
    }
}
