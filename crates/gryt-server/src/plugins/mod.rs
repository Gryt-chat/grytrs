//! Server plugins: Rust built to wasm, run sandboxed in wasmtime. PLUGINS.md has the design.

mod actions;
mod guard;
mod host;
pub(crate) mod manifest;
pub(crate) mod messaging;

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use serde_json::{Value, json};

static ANNOUNCED: OnceLock<Vec<Value>> = OnceLock::new();
static QUEUE: OnceLock<std::sync::mpsc::Sender<Job>> = OnceLock::new();
/// Plugins with a topic subscription, so a message for any other id is dropped before it's parsed.
static LISTENING: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// `pluginEvents().emit`: queued for the plugin thread, so it never waits and never fails the caller.
pub(crate) fn emit(event: &'static str, payload: Value) {
    if let Some(q) = QUEUE.get() {
        let _ = q.send(Job::Event(event, payload));
    }
}

/// `pluginMessages().deliver`, queued the same way.
fn deliver(plugin_id: &str, message: Value) {
    if let Some(q) = QUEUE.get() {
        let _ = q.send(Job::Message(plugin_id.into(), message));
    }
}

fn is_listening(plugin_id: &str) -> bool {
    LISTENING.lock().unwrap().contains(plugin_id)
}

/// `announcedPlugins`: what joining members are told this server runs.
pub(crate) fn announced() -> Value {
    Value::Array(ANNOUNCED.get().cloned().unwrap_or_default())
}

/// `pluginsDir`: off unless `GRYT_PLUGINS_DIR` is set, relative to the working directory.
fn dir() -> Option<PathBuf> {
    let raw = std::env::var("GRYT_PLUGINS_DIR").ok()?;
    let raw = crate::js::trim(&raw);
    (!raw.is_empty()).then(|| std::env::current_dir().unwrap_or_default().join(raw))
}

enum Job {
    Event(&'static str, Value),
    /// From a member's client, for one plugin's topic subscriptions.
    Message(String, Value),
}

/// The bus: subscriptions in the order they were made, across plugins, as `createPluginBus` keeps them.
fn run(mut plugins: Vec<host::Plugin>, jobs: std::sync::mpsc::Receiver<Job>) {
    let mut bus: Vec<(usize, usize)> = vec![];
    let mut seen = vec![0; plugins.len()];
    let mut guard = guard::Guard::default();
    let mut take_new = |plugins: &[host::Plugin], bus: &mut Vec<(usize, usize)>, guard: &guard::Guard| {
        for (i, p) in plugins.iter().enumerate().filter(|(i, _)| !guard.is_disabled(*i)) {
            let subs = &p.store.data().subs;
            bus.extend((seen[i]..subs.len()).map(|n| (i, n)));
            seen[i] = subs.len();
            if subs.iter().any(|s| matches!(s, host::Sub::Topic(_))) {
                LISTENING.lock().unwrap().insert(p.store.data().manifest.id.clone());
            }
        }
    };
    take_new(&plugins, &mut bus, &guard);
    for job in jobs {
        let (targets, what, payload): (Vec<(usize, usize)>, String, Value) = match job {
            Job::Event(event, payload) => {
                let want = host::Sub::Event(event);
                (bus.iter().copied().filter(|&(i, n)| plugins[i].store.data().subs[n] == want).collect(), event.into(), payload)
            }
            Job::Message(id, message) => {
                let want = host::Sub::Topic(message["topic"].as_str().unwrap_or_default().to_string());
                let i = plugins.iter().position(|p| p.store.data().manifest.id == id);
                let subs = i.map(|i| plugins[i].store.data().subs.clone()).unwrap_or_default();
                let targets = subs.iter().enumerate().filter(|(_, s)| **s == want).map(|(n, _)| (i.unwrap(), n)).collect();
                (targets, format!("message {}", message["topic"].as_str().unwrap_or_default()), message)
            }
        };
        for (i, n) in targets {
            if guard.is_disabled(i) {
                continue;
            }
            let p = &mut plugins[i];
            let delivery = match &p.store.data().subs[n] {
                host::Sub::Event(e) => json!({ "handler": n, "event": e, "payload": payload }),
                host::Sub::Topic(t) => json!({ "handler": n, "topic": t, "payload": payload }),
            };
            if let Err(e) = p.deliver(&delivery) {
                let id = p.store.data().manifest.id.clone();
                // Dropped rather than skipped, so a dead plugin's subscriptions don't pile up.
                if guard.failed(i, &id, &what, &e) {
                    bus.retain(|(j, _)| *j != i);
                    LISTENING.lock().unwrap().remove(&id);
                }
            }
            take_new(&plugins, &mut bus, &guard);
        }
    }
}

/// `initPlugins`. Never fails the server: everything refused is logged with its folder.
pub(crate) fn start(state: std::sync::Weak<crate::http::State>) {
    let Some(dir) = dir() else { return };
    println!("Loading plugins from {}", dir.display());
    let (tx, rx) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new().name("gryt-plugins".into()).spawn(move || {
        let (found, rejected) = manifest::discover(&dir);
        for (folder, reason) in rejected {
            eprintln!("plugin folder {folder} skipped: {reason}");
        }
        let (engine, linker) = host::engine();
        let mut started = vec![];
        for f in &found {
            let m = &f.manifest;
            match host::Plugin::load(&engine, &linker, f, state.clone()).and_then(|mut p| p.activate().map(|_| p)) {
                Ok(p) => {
                    let caps = if m.capabilities.is_empty() { "no capabilities declared".into() } else { m.capabilities.join(", ") };
                    println!("plugin {} {} started ({caps})", m.id, m.version);
                    started.push(p);
                }
                Err(e) => eprintln!("plugin {} failed to start and was skipped: {e}", m.id),
            }
        }
        let (queue, jobs) = std::sync::mpsc::channel();
        if !started.is_empty() {
            let _ = QUEUE.set(queue);
        }
        let _ = tx.send(started.iter().map(|p| p.store.data().manifest.announced()).collect::<Vec<_>>());
        run(started, jobs);
    });
    let list = match spawned.map_err(|e| e.to_string()).and_then(|_| rx.recv().map_err(|e| e.to_string())) {
        Ok(list) => list,
        Err(e) => return eprintln!("Plugin loading failed; continuing without plugins {e}"),
    };
    match list.len() {
        0 => println!("No plugins loaded"),
        n => {
            let ids: Vec<&str> = list.iter().filter_map(|p| p["id"].as_str()).collect();
            println!("{n} plugin{} loaded: {}", if n == 1 { "" } else { "s" }, ids.join(", "));
        }
    }
    let _ = ANNOUNCED.set(list);
}
