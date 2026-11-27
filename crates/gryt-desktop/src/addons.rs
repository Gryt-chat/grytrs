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
    world: Arc<Mutex<World>>,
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
    let world = Arc::new(Mutex::new(world));
    let commands = host::spawn(world.clone(), grants, tx, crate::wake);
    *HOST.lock().expect("addons") = Some(Host { commands, effects, world, running: BTreeSet::new(), playing: Vec::new() });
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

/// `setAnnouncedPlugins`: what a server's `server:details` says it runs, replaced each time.
pub fn announce(server: &str, plugins: &[gryt_core::server_plugins::Announced]) {
    if let Some(h) = HOST.lock().expect("addons").as_ref() {
        h.world.lock().expect("addon world").servers.insert(server.to_string(), plugins.iter().map(|p| p.id.clone()).collect());
    }
}

/// A server that's gone, so `messaging.servers` stops naming it.
pub fn forget(server: &str) {
    if let Some(h) = HOST.lock().expect("addons").as_ref() {
        h.world.lock().expect("addon world").servers.remove(server);
    }
}

/// `deliverPluginMessage`: one message in from a server, for the addon with the id the server stamped.
pub fn deliver(server: &str, id: String, topic: String, data: Value) {
    if let Some(h) = HOST.lock().expect("addons").as_ref() {
        let _ = h.commands.send(Command::Message { id, host: server.to_string(), topic, data });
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
            // `setPluginApiMessageSender`: the one host, or every server. One running no plugin with this id drops it.
            Effect::Send { topic, data, host } => {
                for s in c.servers.iter().filter(|s| host.as_ref().is_none_or(|h| *h == s.host)) {
                    if s.shared.lock().expect("ui state").link == gryt_core::server_ring::Link::Up {
                        let _ = s.commands.send(gryt_core::session::Command::PluginMessage { plugin_id: id.clone(), topic: topic.clone(), data: data.clone() });
                    }
                }
            }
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
