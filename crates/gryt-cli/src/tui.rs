//! The interactive manager, `gryt` with no arguments: internal/app's model, update and views.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use crate::config::{Profile, SHARED_STORAGE, Store};
use crate::management::{self, Settings};
use crate::wizard::Wizard;
use crate::{docker, http, updater};

const STATUS_INTERVAL: Duration = Duration::from_secs(5);
const LOG_INTERVAL: Duration = Duration::from_secs(2);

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
    Detail,
    Remove,
    Settings,
    Wizard,
}

#[derive(Default)]
pub struct Statuses {
    states: HashMap<String, State>,
    containers: HashMap<String, bool>,
    versions: HashMap<String, String>,
    shared_up: bool,
}

pub enum Msg {
    Profiles(Result<Vec<Profile>, String>),
    Statuses(Statuses),
    Done { message: String, err: Option<String>, key: String },
    Logs { profile: String, content: String, err: Option<String> },
    Followed(String),
    UpdateFound(String),
    ServerLatest(String),
    Applied(Result<String, String>),
    PublicIp(String),
    Settings(Result<Settings, management::Error>),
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
    pub public_ip: String,
    public_checked: bool,
    pub remove_input: String,
    pub settings: Option<Settings>,
    pub settings_cursor: usize,
    pub settings_busy: bool,
    pub settings_err: String,
    pub settings_unreachable: bool,
    pub wizard: Option<Wizard>,
    refreshing: bool,
    tx: Sender<Msg>,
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

fn spawn(tx: &Sender<Msg>, work: impl FnOnce() -> Msg + Send + 'static) {
    let tx = tx.clone();
    std::thread::spawn(move || {
        let _ = tx.send(work());
    });
}

fn health(profile: &Profile) -> State {
    match http::get(&format!("http://{}/health", profile.address()), Duration::from_millis(900)) {
        Err(_) => State::Stopped,
        Ok(r) if (200..300).contains(&r.status) => State::Running,
        Ok(r) if crate::doctor::unhealthy(&r).is_some() => State::Unhealthy,
        Ok(_) => State::Unknown,
    }
}

fn shared_is_up() -> bool {
    http::get("http://127.0.0.1:5005/health", Duration::from_millis(900)).is_ok_and(|r| (200..300).contains(&r.status))
}

/// docker compose logs / docker logs: the output, trimmed, or it as the error.
fn combined(args: &[String]) -> Result<String, String> {
    let out = std::process::Command::new("docker").args(args).output().map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&[out.stdout, out.stderr].concat()).trim().to_string();
    if out.status.success() { Ok(text) } else { Err(text) }
}

fn server_logs(store: &Store, p: &Profile) -> Result<String, String> {
    let dir = store.server_dir(&p.id).to_string_lossy().to_string();
    let args = ["compose", "--project-directory", &dir, "--file", &format!("{dir}/compose.yaml"), "logs", "--no-color", "--tail", "120"];
    combined(&args.map(String::from)).map_err(|e| format!("docker compose logs: {e}"))
}

impl App {
    pub fn new(store: Store, version: &str, tx: Sender<Msg>) -> App {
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
            public_ip: String::new(),
            public_checked: false,
            remove_input: String::new(),
            settings: None,
            settings_cursor: 0,
            settings_busy: false,
            settings_err: String::new(),
            settings_unreachable: false,
            wizard: None,
            refreshing: false,
            tx,
        }
    }

    pub fn init(&self) {
        self.load_profiles();
        let (current, beta) = (self.version.clone(), self.store.preferences().is_beta());
        spawn(&self.tx, move || match crate::update::check_channel(beta, Duration::from_secs(6)) {
            Ok(tag) if updater::newer(&current, &tag) => Msg::UpdateFound(tag),
            _ => Msg::UpdateFound(String::new()),
        });
        spawn(&self.tx, move || {
            Msg::ServerLatest(updater::latest_server_release(beta, Duration::from_secs(6)).unwrap_or_default())
        });
    }

    fn load_profiles(&self) {
        let store = self.store.clone();
        spawn(&self.tx, move || Msg::Profiles(store.list()));
    }

    fn load_statuses(&self) {
        let profiles = self.profiles.clone();
        spawn(&self.tx, move || {
            let mut s = Statuses::default();
            for p in &profiles {
                s.states.insert(p.id.clone(), health(p));
            }
            for p in &profiles {
                if s.states[&p.id] == State::Running {
                    s.versions.insert(p.id.clone(), docker::container_env(&format!("gryt-{}", p.id), "SERVER_VERSION"));
                }
            }
            for name in ["gryt-sfu", "gryt-minio"] {
                s.containers.insert(name.into(), docker::running(name));
            }
            s.shared_up = shared_is_up();
            Msg::Statuses(s)
        });
    }

    fn start_work(&mut self, key: String) {
        self.working.insert(key);
        self.notice.clear();
        self.err.clear();
    }

    fn run_operation(&mut self, action: &'static str, profile: Profile) {
        self.start_work(profile.id.clone());
        let store = self.store.clone();
        spawn(&self.tx, move || {
            let key = profile.id.clone();
            let done = |r: Result<(), String>| match r {
                Ok(()) => {
                    let title = action[..1].to_uppercase() + &action[1..];
                    Msg::Done { message: format!("{title} {}", profile.name), err: None, key: key.clone() }
                }
                Err(e) => Msg::Done { message: String::new(), err: Some(e), key: key.clone() },
            };
            let dir = store.server_dir(&profile.id);
            let result = docker::available().and_then(|()| match action {
                "start" => {
                    store.settle_all_storage()?;
                    let profile = match store.settle_storage(profile.clone()) {
                        Ok(Some(settled)) => settled,
                        _ => profile.clone(),
                    };
                    store.write_shared_compose()?;
                    docker::compose(&store.shared_dir(), &["up", "--detach", "--remove-orphans"])
                        .map_err(|e| format!("starting the shared SFU: {e}"))?;
                    store.write_compose(&profile)?;
                    docker::compose(&dir, &["up", "--detach", "--remove-orphans"])
                }
                "stop" => docker::compose(&dir, &["down"]),
                _ => docker::compose(&dir, &["restart"]),
            });
            done(result)
        });
    }

    fn shared_operation(&mut self, entry: &Entry, start: bool) {
        let (key, label) = (entry.key(), entry.label);
        self.start_work(key.clone());
        let store = self.store.clone();
        spawn(&self.tx, move || {
            let dir = store.shared_dir();
            let result = if start {
                store.write_shared_compose().and_then(|()| docker::compose(&dir, &["up", "--detach", "--remove-orphans"]))
            } else {
                docker::compose(&dir, &["down"])
            };
            let message = if start {
                "Started the shared services".to_string()
            } else {
                format!("Stopped {label} — voice and uploads are down for every server here")
            };
            match result {
                Ok(()) => Msg::Done { message, err: None, key },
                Err(e) => Msg::Done { message: String::new(), err: Some(e), key },
            }
        });
    }

    pub fn update(&mut self, msg: Msg) {
        match msg {
            Msg::Profiles(Err(e)) => {
                self.busy = false;
                self.err = e;
            }
            Msg::Profiles(Ok(profiles)) => {
                self.busy = false;
                self.profiles = profiles;
                if self.selected >= self.profiles.len() {
                    self.selected = self.profiles.len().saturating_sub(1);
                }
                self.load_statuses();
            }
            Msg::Statuses(s) => {
                self.refreshing = false;
                self.states = s.states;
                self.containers = s.containers;
                self.versions = s.versions;
                self.shared_up = s.shared_up;
            }
            Msg::Done { message, err, key } => {
                self.busy = false;
                self.working.remove(&key);
                if self.mode == Mode::Wizard {
                    if let (Some(e), Some(w)) = (&err, &mut self.wizard) {
                        w.err = e.clone();
                        return;
                    }
                    self.mode = Mode::Dashboard;
                }
                match err {
                    Some(e) => (self.err, self.notice) = (e, String::new()),
                    None => (self.notice, self.err) = (message, String::new()),
                }
                self.load_profiles();
                // Go sends only the states 800 ms later, which blanks voice and versions (GRYT-2412).
                let states = self.states.clone();
                let tx = self.tx.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(800));
                    let _ = tx.send(Msg::Statuses(Statuses { states, ..Default::default() }));
                });
            }
            Msg::Followed(content) => {
                self.refreshing = false;
                if !content.is_empty() {
                    self.logs = content;
                }
            }
            Msg::Logs { profile, content, err } => {
                self.busy = false;
                match err {
                    Some(e) => (self.err, self.mode) = (e, Mode::Dashboard),
                    None => (self.logs, self.notice, self.mode) = (content, format!("Logs · {profile}"), Mode::Logs),
                }
            }
            Msg::UpdateFound(tag) => {
                if !tag.is_empty() {
                    self.update_tag = tag;
                }
            }
            Msg::ServerLatest(tag) => {
                if !tag.is_empty() {
                    self.server_latest = tag;
                }
            }
            Msg::Settings(result) => {
                self.settings_busy = false;
                match result {
                    Err(e) => (self.settings_err, self.settings_unreachable) = (e.text(), matches!(e, management::Error::Unreachable)),
                    Ok(s) => (self.settings, self.settings_err, self.settings_unreachable) = (Some(s), String::new(), false),
                }
            }
            Msg::PublicIp(ip) => {
                if !ip.is_empty() {
                    self.public_ip = ip;
                }
            }
            Msg::Applied(result) => {
                self.updating = false;
                match result {
                    Err(e) => (self.err, self.notice) = (e, String::new()),
                    Ok(tag) => {
                        self.update_tag.clear();
                        (self.notice, self.err) = (format!("Updated to {tag}. Restart gryt to run it."), String::new());
                    }
                }
            }
        }
    }

    /// The periodic refresh: statuses on the dashboard, the log tail on the logs page.
    pub fn tick(&mut self) -> Duration {
        if self.busy || self.refreshing {
            return STATUS_INTERVAL;
        }
        if self.mode == Mode::Logs {
            if let Some(p) = self.selected_profile() {
                self.refreshing = true;
                let store = self.store.clone();
                spawn(&self.tx, move || Msg::Followed(server_logs(&store, &p).unwrap_or_default()));
            }
            return LOG_INTERVAL;
        }
        if self.mode == Mode::Dashboard && !self.profiles.is_empty() {
            self.refreshing = true;
            self.load_statuses();
        }
        STATUS_INTERVAL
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

    /// The remove screen: the server's id typed out before enter does anything.
    fn remove_key(&mut self, key: &str, text: &str) -> bool {
        let Some(profile) = self.selected_profile() else {
            self.mode = Mode::Dashboard;
            return false;
        };
        match key {
            "ctrl+c" => return true,
            "esc" => (self.mode, self.remove_input) = (Mode::Dashboard, String::new()),
            "backspace" => {
                self.remove_input.pop();
            }
            "enter" if self.remove_input == profile.id => {
                (self.mode, self.remove_input) = (Mode::Dashboard, String::new());
                self.start_work(profile.id.clone());
                let store = self.store.clone();
                spawn(&self.tx, move || match crate::remove::quietly(&store, &profile.id) {
                    Ok(last) => {
                        let tail = if last { ", and the shared voice server with it" } else { "" };
                        Msg::Done { message: format!("Removed {}{tail}", profile.name), err: None, key: profile.id }
                    }
                    Err(e) => Msg::Done { message: String::new(), err: Some(e), key: profile.id },
                });
            }
            "enter" => {}
            _ if text.len() == 1 && self.remove_input.len() < 64 => self.remove_input += text,
            _ => {}
        }
        false
    }

    /// saveProfile: write the files, and recreate the server when it runs and they changed.
    fn save_profile(&mut self, mut profile: Profile) {
        let running = self.states.get(&profile.id) == Some(&State::Running);
        let store = self.store.clone();
        spawn(&self.tx, move || {
            let dir = store.server_dir(&profile.id);
            let files = || {
                let read = |f: &str| std::fs::read_to_string(dir.join(f)).unwrap_or_default();
                read(".env") + "\0" + &read("compose.yaml")
            };
            let before = files();
            let failed = |e: String| Msg::Done { message: String::new(), err: Some(e), key: String::new() };
            if let Err(e) = store.save(&mut profile).and_then(|()| store.write_env(&profile)).and_then(|_| store.write_compose(&profile)) {
                return failed(e);
            }
            if !running || files() == before {
                return Msg::Done { message: format!("Saved {}", profile.name), err: None, key: String::new() };
            }
            match docker::compose(&dir, &["up", "--detach", "--remove-orphans"]) {
                Err(e) => failed(format!("saved, but applying it failed: {e}")),
                Ok(()) => Msg::Done {
                    message: format!("Saved {} and restarted it to apply the change", profile.name),
                    err: None,
                    key: String::new(),
                },
            }
        });
    }

    fn wizard_key(&mut self, key: &str, text: &str) -> bool {
        let Some(w) = &mut self.wizard else { return false };
        match key {
            "ctrl+c" => return true,
            "esc" => (self.mode, self.err) = (Mode::Dashboard, String::new()),
            "shift+tab" => w.previous(),
            "enter" if w.on_last_step() => match w.profile() {
                Err(e) => w.err = e,
                Ok(p) => {
                    (self.busy, w.err) = (true, String::new());
                    self.save_profile(p);
                }
            },
            "enter" => w.next(),
            _ => w.key(key, text),
        }
        false
    }

    fn settings_call(&self, profile: Profile, patch: Option<serde_json::Value>) {
        let limit = Duration::from_secs(if patch.is_some() { 10 } else { 6 });
        spawn(&self.tx, move || Msg::Settings(management::call(&profile, patch, limit)));
    }

    /// The settings screen: one key changed at a time, shown at once, then what the server says.
    fn settings_key(&mut self, key: &str, profile: Profile) {
        let rows = self.setting_rows();
        match key {
            "esc" | "q" => self.mode = Mode::Dashboard,
            "up" | "k" => self.settings_cursor = self.settings_cursor.saturating_sub(1),
            "down" | "j" if self.settings_cursor + 1 < rows.len() => self.settings_cursor += 1,
            " " | "space" | "left" | "right" | "h" | "l" | "enter" if !rows.is_empty() && !self.settings_busy => {
                let row = &rows[self.settings_cursor];
                let at = row.options.iter().position(|o| *o == row.value).map_or(0, |i| (i + 1) % row.options.len());
                let next = row.options[at];
                let toggle = row.options.len() == 2 && row.options[0] == "on";
                let send = if toggle { serde_json::Value::Bool(next == "on") } else { next.into() };
                if let Some(s) = &mut self.settings {
                    match row.key {
                        "joinPolicy" => s.join_policy = next.into(),
                        "discoverable" => s.discoverable = next == "on",
                        "lanOpen" => s.lan_open = next == "on",
                        _ => s.profanity_mode = next.into(),
                    }
                }
                (self.settings_busy, self.settings_err) = (true, String::new());
                self.settings_call(profile, Some(serde_json::json!({ row.key: send })));
            }
            _ => {}
        }
    }

    /// Handles one key, named as bubbletea names it, with the text it types. True means quit.
    pub fn key(&mut self, key: &str, text: &str) -> bool {
        if self.mode == Mode::Wizard {
            return self.wizard_key(key, text);
        }
        if self.mode == Mode::Logs {
            if key == "esc" || key == "q" {
                self.mode = Mode::Dashboard;
                self.logs.clear();
            }
            return false;
        }
        if self.mode == Mode::Remove {
            return self.remove_key(key, text);
        }
        if self.mode == Mode::Settings {
            match self.selected_profile() {
                Some(p) => self.settings_key(key, p),
                None => self.mode = Mode::Dashboard,
            }
            return false;
        }
        if self.mode == Mode::Detail && (key == "esc" || key == "q") {
            self.mode = Mode::Dashboard;
            return false;
        }
        let profile = self.selected_profile();
        let selected = self.selected_entry();
        let (mut can, mut busy_here) = (available_actions(false, false), false);
        if let Some(e) = &selected {
            let (_, word, _) = self.entry_state(e);
            can = available_actions(word == "running", word == "unknown" || word == "unhealthy");
            busy_here = self.working.contains(&e.key());
        }
        let can = if selected.is_some() { can } else { Actions { start: false, stop: false, restart: false } };
        let shared = selected.as_ref().filter(|e| e.profile.is_none());
        match key {
            "q" | "ctrl+c" => return true,
            "up" | "k" => self.selected = self.selected.saturating_sub(1),
            "down" | "j" => {
                if self.selected + 1 < self.entries().len() {
                    self.selected += 1;
                }
            }
            "s" if can.start && !busy_here => match (shared, profile) {
                (Some(e), _) => self.shared_operation(&e.clone(), true),
                (None, Some(p)) => self.run_operation("start", p),
                _ => {}
            },
            "x" if can.stop && !busy_here => match (shared, profile) {
                (Some(e), _) => self.shared_operation(&e.clone(), false),
                (None, Some(p)) => self.run_operation("stop", p),
                _ => {}
            },
            "r" if can.restart && !busy_here => {
                if let Some(p) = profile {
                    self.run_operation("restart", p);
                }
            }
            "l" => {
                if let Some(e) = shared {
                    (self.notice, self.err, self.mode) = (format!("Logs · {}", e.label), String::new(), Mode::Logs);
                    let (name, label) = (e.container, e.label);
                    let tail = ["logs", "--tail", "120", name].map(String::from);
                    spawn(&self.tx, move || match combined(&tail) {
                        Ok(content) => Msg::Logs { profile: name.into(), content, err: None },
                        Err(e) => Msg::Logs { profile: label.into(), content: String::new(), err: Some(format!("docker logs {name}: {e}")) },
                    });
                } else if let Some(p) = profile {
                    let store = self.store.clone();
                    spawn(&self.tx, move || {
                        let result = docker::available().and_then(|()| server_logs(&store, &p));
                        match result {
                            Ok(content) => Msg::Logs { profile: p.name, content, err: None },
                            Err(e) => Msg::Logs { profile: p.name, content: String::new(), err: Some(e) },
                        }
                    });
                }
            }
            "u" if !self.update_tag.is_empty() && !self.updating => {
                self.updating = true;
                self.notice.clear();
                self.err.clear();
                spawn(&self.tx, || Msg::Applied(crate::update::apply_newest()));
            }
            "enter" if profile.is_some() => {
                self.mode = Mode::Detail;
                if !self.public_checked {
                    self.public_checked = true;
                    spawn(&self.tx, || {
                        let limit = Duration::from_secs(4);
                        Msg::PublicIp(crate::stun::public_address(crate::stun::DEFAULT_STUN_SERVER, limit).unwrap_or_default())
                    });
                }
            }
            "D" if profile.is_some() && !busy_here => {
                (self.mode, self.remove_input) = (Mode::Remove, String::new());
                self.notice.clear();
                self.err.clear();
            }
            "n" => {
                (self.mode, self.wizard) = (Mode::Wizard, Some(Wizard::new(&crate::config::ports_in_use(&self.profiles))));
                (self.notice, self.err) = (String::new(), String::new());
            }
            "e" => {
                if let Some(p) = &profile {
                    (self.mode, self.wizard) = (Mode::Wizard, Some(Wizard::from_profile(p)));
                    (self.notice, self.err) = (String::new(), String::new());
                }
            }
            "c" => {
                if let Some(p) = profile {
                    self.mode = Mode::Settings;
                    (self.settings, self.settings_err, self.settings_unreachable, self.settings_cursor) = (None, String::new(), false, 0);
                    self.settings_call(p, None);
                }
            }
            "g" => self.load_statuses(),
            _ => {}
        }
        false
    }

}

/// Runs the manager until q or ctrl+c, in the alternate screen.
pub fn run(store: Store, version: &str) -> Result<(), String> {
    use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
    use crossterm::{cursor, execute, terminal};

    let (tx, rx): (Sender<Msg>, Receiver<Msg>) = channel();
    let mut app = App::new(store, version, tx);
    let mut out = std::io::stdout();
    terminal::enable_raw_mode().map_err(|e| e.to_string())?;
    let _ = execute!(out, terminal::EnterAlternateScreen, cursor::Hide, terminal::SetTitle("Gryt server manager"));
    if let Ok((w, h)) = terminal::size() {
        (app.width, app.height) = (w as usize, h as usize);
    }
    app.init();
    let mut next_tick = Instant::now() + STATUS_INTERVAL;
    let mut dirty = true;
    let result = loop {
        while let Ok(msg) = rx.try_recv() {
            app.update(msg);
            dirty = true;
        }
        if Instant::now() >= next_tick {
            next_tick = Instant::now() + app.tick();
        }
        if dirty {
            draw(&mut out, &app.view(), app.height);
            dirty = false;
        }
        match event::poll(Duration::from_millis(50)) {
            Ok(false) => continue,
            Err(e) => break Err(e.to_string()),
            Ok(true) => {}
        }
        match event::read() {
            Ok(Event::Resize(w, h)) => (app.width, app.height, dirty) = (w as usize, h as usize, true),
            Ok(Event::Key(k)) if k.kind != KeyEventKind::Release => {
                let text = match k.code {
                    KeyCode::Char(c) if !k.modifiers.contains(KeyModifiers::CONTROL) => c.to_string(),
                    _ => String::new(),
                };
                let name = match k.code {
                    KeyCode::Char(c) if k.modifiers.contains(KeyModifiers::CONTROL) => format!("ctrl+{c}"),
                    KeyCode::Char(' ') => "space".into(),
                    KeyCode::Char(c) => c.to_string(),
                    KeyCode::Up => "up".into(),
                    KeyCode::Down => "down".into(),
                    KeyCode::Left => "left".into(),
                    KeyCode::Right => "right".into(),
                    KeyCode::Enter => "enter".into(),
                    KeyCode::Esc => "esc".into(),
                    KeyCode::Tab => "tab".into(),
                    KeyCode::BackTab => "shift+tab".into(),
                    KeyCode::Backspace => "backspace".into(),
                    KeyCode::Delete => "delete".into(),
                    KeyCode::Home => "home".into(),
                    KeyCode::End => "end".into(),
                    _ => continue,
                };
                if app.key(&name, &text) {
                    break Ok(());
                }
                dirty = true;
            }
            Ok(_) => {}
            Err(e) => break Err(e.to_string()),
        }
    };
    let _ = execute!(out, cursor::Show, terminal::LeaveAlternateScreen);
    let _ = terminal::disable_raw_mode();
    result
}

/// Paints a whole frame from the top. A frame taller than the screen loses its top lines,
/// as bubbletea's renderer does.
fn draw(out: &mut impl std::io::Write, frame: &str, height: usize) {
    let lines: Vec<&str> = frame.split('\n').collect();
    let lines = &lines[lines.len().saturating_sub(height.max(1))..];
    let mut buf = String::from("\x1b[H");
    for (i, line) in lines.iter().enumerate() {
        buf += line;
        buf += "\x1b[K";
        if i + 1 < lines.len() {
            buf += "\r\n";
        }
    }
    buf += "\x1b[J";
    let _ = out.write_all(buf.as_bytes());
    let _ = out.flush();
}

