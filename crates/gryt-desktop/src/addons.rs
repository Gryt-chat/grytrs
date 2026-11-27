//! `useAddonLoader` and the app's side of `pluginHost.ts`: enabled plugin addons run on the addon thread,
//! and what they ask for is applied here, once a frame.

use std::collections::BTreeSet;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use gryt_core::addons as ad;
use serde_json::{Value, json};

use crate::addon_host::{self as host, Command, Effect, World};
use crate::Client;

struct Host {
    commands: Sender<Command>,
    effects: Receiver<(String, Effect)>,
    running: BTreeSet<String>,
    playing: Vec<String>,
}

static HOST: Mutex<Option<Host>> = Mutex::new(None);

/// `setPluginHostTheme`'s `{ appearance, accentColor }`.
fn theme() -> Value {
    let accent = crate::local_store::get_item("theme.accentColor").filter(|a| !a.is_empty()).unwrap_or_else(|| "violet".into());
    json!({ "appearance": if crate::appearance::is_dark() { "dark" } else { "light" }, "accentColor": accent })
}

pub fn start() {
    let world = World { version: env!("CARGO_PKG_VERSION").into(), theme: theme(), ..Default::default() };
    let grants: host::Grants = Arc::new(|id| crate::local_store::get_item(&ad::grant_key(id)));
    let (tx, effects) = channel();
    let commands = host::spawn(Arc::new(Mutex::new(world)), grants, tx, crate::wake);
    *HOST.lock().expect("addons") = Some(Host { commands, effects, running: BTreeSet::new(), playing: Vec::new() });
    reconcile();
}

/// Start what's switched on and stop what isn't, as the loader's effect does when `enabledIds` changes.
pub fn reconcile() {
    let mut guard = HOST.lock().expect("addons");
    let Some(h) = guard.as_mut() else { return };
    let want: Vec<_> = crate::addons_page::list().into_iter().filter(|a| a.text("type") == Some("plugin")).filter_map(|a| {
        let id = a.text("id")?.to_string();
        crate::addons_page::enabled(&id).then_some((id, a))
    }).collect();
    for id in h.running.clone() {
        if !want.iter().any(|(w, _)| *w == id) {
            let _ = h.commands.send(Command::Stop(id.clone()));
            h.running.remove(&id);
        }
    }
    for (id, a) in want {
        if h.running.insert(id.clone()) {
            let _ = h.commands.send(Command::Start { id, dir: a.dir, manifest: a.manifest });
        }
    }
}

/// Called when the theme is applied again.
pub fn theme_changed() {
    if let Some(h) = HOST.lock().expect("addons").as_ref() {
        let _ = h.commands.send(Command::Theme(theme()));
    }
}

/// Once a frame: what addons asked for, and the programs list if it moved.
pub fn sync(c: &mut Client) {
    // Taken out first, so the host lock is never held with the UI state's.
    let effects: Vec<_> = {
        let mut guard = HOST.lock().expect("addons");
        let Some(h) = guard.as_mut() else { return };
        let playing = crate::watched_programs::playing();
        if playing != h.playing {
            h.playing = playing.clone();
            let _ = h.commands.send(Command::Processes(playing));
        }
        h.effects.try_iter().collect()
    };
    for (id, effect) in effects {
        match effect {
            Effect::Panel(name, panel) => c.shared.lock().expect("ui state").panels.show(&id, &name, panel),
            Effect::ClearPanel => c.shared.lock().expect("ui state").panels.hide(&id),
            Effect::Status(line) => crate::profile::set_activity(c, line),
            // shortcut: no session route for plugin:message yet, so a send goes nowhere; the messaging PR wires it.
            Effect::Send { topic, .. } => println!("addons  {id} sent {topic}, which has nowhere to go yet"),
            // shortcut: the Rust client draws no addon card yet; GRYT-2453 adds it.
            Effect::Card(card) => println!("addons  {id} card {}", card.map_or("cleared".into(), |c| c.to_string())),
        }
    }
}

/// `addons [on|off <id>]`: the switch as the Addons page flips it, then what was started.
pub fn debug(rest: &str) -> Value {
    if let Some((verb @ ("on" | "off"), id)) = rest.trim().split_once(' ') {
        crate::local_store::set_item(&format!("addons.enabled.{id}"), (verb == "on").to_string());
        reconcile();
    }
    json!({ "started": HOST.lock().expect("addons").as_ref().map(|h| h.running.clone()).unwrap_or_default() })
}
