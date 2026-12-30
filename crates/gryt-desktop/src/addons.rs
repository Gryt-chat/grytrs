use gryt_core::trf;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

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
    sends: BTreeMap<String, (Instant, u32)>,
}

const SENDS_PER_WINDOW: u32 = 30;
const SEND_WINDOW: Duration = Duration::from_secs(10);

fn settle(effects: Vec<(String, Effect)>, sends: &mut BTreeMap<String, (Instant, u32)>, now: Instant) -> Vec<(String, Effect)> {
    let last = |want: fn(&Effect) -> bool| -> BTreeMap<&str, usize> { effects.iter().enumerate().filter(|(_, (_, e))| want(e)).map(|(i, (id, _))| (id.as_str(), i)).collect() };
    let last_status = last(|e| matches!(e, Effect::Status(_)));
    let last_card = last(|e| matches!(e, Effect::Card(_)));
    let keep: Vec<bool> = effects
        .iter()
        .enumerate()
        .map(|(i, (id, e))| match e {
            Effect::Status(_) => last_status.get(id.as_str()) == Some(&i),
            Effect::Card(_) => last_card.get(id.as_str()) == Some(&i),
            Effect::Send { .. } => {
                let (start, n) = sends.entry(id.clone()).or_insert((now, 0));
                if now.duration_since(*start) >= SEND_WINDOW {
                    (*start, *n) = (now, 0);
                }
                *n += 1;
                if *n == SENDS_PER_WINDOW + 1 {
                    eprintln!("[addon:{id}] sent over {SENDS_PER_WINDOW} messages in {} s, so the rest are dropped", SEND_WINDOW.as_secs());
                }
                *n <= SENDS_PER_WINDOW
            }
            _ => true,
        })
        .collect();
    effects.into_iter().zip(keep).filter_map(|(e, k)| k.then_some(e)).collect()
}

static HOST: Mutex<Option<Host>> = Mutex::new(None);

fn theme() -> Value {
    let accent = crate::local_store::get_item("theme.accentColor").filter(|a| !a.is_empty()).unwrap_or_else(|| "violet".into());
    json!({ "appearance": if crate::appearance::is_dark() { "dark" } else { "light" }, "accentColor": accent })
}

pub fn start() {
    let world = World { version: env!("CARGO_PKG_VERSION").into(), theme: theme(), ..Default::default() };
    let grants: host::Grants = Arc::new(|key| crate::local_store::get_item(key));
    let (tx, effects) = channel();
    let world = Arc::new(Mutex::new(world));
    let commands = host::spawn(world.clone(), grants, tx, crate::wake);
    *HOST.lock().expect("addons") = Some(Host { commands, effects, world, running: BTreeSet::new(), playing: Vec::new(), sends: BTreeMap::new() });
    reconcile();
}

pub fn reconcile() {
    crate::addons_page::prune_grants();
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

pub fn theme_vars() -> std::collections::BTreeMap<String, String> {
    let mut out = std::collections::BTreeMap::new();
    for a in crate::addons_page::list().into_iter().filter(|a| a.text("type") == Some("theme")) {
        let Some(id) = a.text("id").filter(|id| crate::addons_page::enabled(id)) else { continue };
        let Some(root) = a.dir.canonicalize().ok() else { continue };
        let styles = a.manifest.get("styles").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str);
        for file in styles {
            let Some(path) = root.join(file).canonicalize().ok().filter(|p| p.starts_with(&root)) else { continue };
            match std::fs::read_to_string(&path) {
                Ok(css) => out.extend(gryt_vars(&css)),
                Err(e) => eprintln!("theme addon {id}: {file}: {e}"),
            }
        }
    }
    out
}

fn gryt_vars(css: &str) -> Vec<(String, String)> {
    let mut plain = String::new();
    let mut rest = css;
    while let Some(i) = rest.find("/*") {
        plain.push_str(&rest[..i]);
        rest = rest[i..].find("*/").map_or("", |j| &rest[i + j + 2..]);
    }
    plain.push_str(rest);
    plain
        .split(|c: char| matches!(c, ';' | '{' | '}'))
        .filter_map(|decl| {
            let (name, value) = decl.split_once(':')?;
            let name = name.trim();
            name.starts_with("--gryt-").then(|| (name.to_string(), value.trim().trim_end_matches("!important").trim().to_string()))
        })
        .collect()
}

pub fn theme_changed() {
    if let Some(h) = HOST.lock().expect("addons").as_ref() {
        let _ = h.commands.send(Command::Theme(theme()));
    }
}

pub fn announce(server: &str, plugins: &[gryt_core::server_plugins::Announced]) {
    if let Some(h) = HOST.lock().expect("addons").as_ref() {
        h.world.lock().expect("addon world").servers.insert(server.to_string(), plugins.iter().map(|p| p.id.clone()).collect());
    }
}

pub fn forget(server: &str) {
    if let Some(h) = HOST.lock().expect("addons").as_ref() {
        h.world.lock().expect("addon world").servers.remove(server);
    }
}

pub fn deliver(server: &str, id: String, topic: String, data: Value) {
    if let Some(h) = HOST.lock().expect("addons").as_ref() {
        let _ = h.commands.send(Command::Message { id, host: server.to_string(), topic, data });
    }
}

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
        let effects = h.effects.try_iter().collect();
        settle(effects, &mut h.sends, Instant::now())
    };
    for (id, effect) in effects {
        match effect {
            Effect::Panel(name, panel) => c.shared.lock().expect("ui state").panels.show(&id, &name, panel),
            Effect::ClearPanel => c.shared.lock().expect("ui state").panels.hide(&id),
            Effect::Status(line) => crate::profile::set_activity(c, line),
            Effect::Send { topic, data, host } => {
                for s in c.servers.iter().filter(|s| host.as_ref().is_none_or(|h| *h == s.host)) {
                    if s.shared.lock().expect("ui state").link == gryt_core::server_ring::Link::Up {
                        let _ = s.commands.send(gryt_core::session::Command::PluginMessage { plugin_id: id.clone(), topic: topic.clone(), data: data.clone() });
                    }
                }
            }
            Effect::Card(card) => crate::rich_presence::set_addon_card(&id, card.and_then(|c| ad::addon_card(&id, &c, crate::rich_presence::now_ms()))),
            Effect::Media(on) => crate::now_playing::want(on),
            Effect::Stopped(name) => {
                turn_off(&id);
                c.toast_bad("addon-stopped", &trf!("{name} was turned off because it used too much processing time.", name));
            }
        }
    }
}

pub fn media(playing: Value) {
    if let Some(h) = HOST.lock().expect("addons").as_ref() {
        let _ = h.commands.send(Command::Media(playing));
    }
}

fn turn_off(id: &str) {
    crate::local_store::set_item(&format!("addons.enabled.{id}"), "false".into());
    reconcile();
}

pub fn debug(rest: &str) -> Value {
    if let Some((verb @ ("on" | "off"), id)) = rest.trim().split_once(' ') {
        crate::local_store::set_item(&format!("addons.enabled.{id}"), (verb == "on").to_string());
        reconcile();
    }
    json!({ "started": HOST.lock().expect("addons").as_ref().map(|h| h.running.clone()).unwrap_or_default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_addon_stopped_for_its_budget_stays_off() {
        crate::local_store::set_item("addons.enabled.slow", "true".into());
        turn_off("slow");
        assert!(!crate::addons_page::enabled("slow"));
    }

    #[test]
    fn only_the_latest_status_goes_out_and_sends_are_rate_limited() {
        let status = |id: &str, s: &str| (id.to_string(), Effect::Status(s.into()));
        let send = |id: &str| (id.to_string(), Effect::Send { topic: "t".into(), data: Value::Null, host: None });
        let card = |id: &str, c: Option<Value>| (id.to_string(), Effect::Card(c));
        let mut effects = vec![card("a", Some(json!({ "name": "x" }))), status("a", "1"), status("b", "1"), status("a", "2"), (String::from("a"), Effect::ClearPanel), card("a", None)];
        effects.extend((0..SENDS_PER_WINDOW + 5).map(|_| send("a")));
        effects.push(send("b"));
        let mut sends = BTreeMap::new();
        let now = Instant::now();
        let got = settle(effects, &mut sends, now);
        assert_eq!(got[..4], [status("b", "1"), status("a", "2"), (String::from("a"), Effect::ClearPanel), card("a", None)]);
        assert_eq!(got.iter().filter(|(id, e)| id == "a" && matches!(e, Effect::Send { .. })).count(), SENDS_PER_WINDOW as usize);
        assert_eq!(got.last(), Some(&send("b")));
        assert!(settle(vec![send("a")], &mut sends, now + Duration::from_secs(1)).is_empty());
        assert_eq!(settle(vec![send("a")], &mut sends, now + SEND_WINDOW).len(), 1);
    }

    #[test]
    fn reads_gryt_variables_and_skips_comments() {
        let css = ":root { --gryt-accent: #ff0000; /* --gryt-bg: #000000; */ color: red; --gryt-radius-md:4px !important }";
        assert_eq!(gryt_vars(css), vec![("--gryt-accent".to_string(), "#ff0000".to_string()), ("--gryt-radius-md".to_string(), "4px".to_string())]);
    }
}
