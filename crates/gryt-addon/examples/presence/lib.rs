//! The client half of `presence`, ported from the TS client's `examples/presence`. The server half is
//! `gryt-plugin`'s example. There's no network in here, so the game comes from your listed programs.

use std::cell::RefCell;
use std::collections::BTreeMap;

use gryt_addon::{Value, after, json, log, messaging, on, processes, set_activity, ui};

/// How often to look. Under a second and you're hammering your own machine.
const POLL_MS: u64 = 15_000;
/// Bump this if you change what the two halves say to each other.
const PROTOCOL: u32 = 1;

#[derive(Default)]
struct State {
    game: Option<String>,
    stopped: bool,
    /// Hosts introduced to already. One that never heard from us needs a hello, or joining mid-session leaves you off.
    greeted: Vec<String>,
    /// Who is playing what, per server. `roster` arrives per host and replaces that host's part.
    rosters: BTreeMap<String, Vec<(String, String)>>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

/// JS's `trim().slice(0, 80)`: this string ends up in front of other people.
fn trimmed(s: &str) -> Option<String> {
    let mut units = 0;
    let g: String = s.trim().chars().take_while(|c| { units += c.len_utf16(); units <= 80 }).collect();
    (!g.is_empty()).then_some(g)
}

/// The first of your listed programs that's running, or nothing, which is the normal case.
fn read_game() -> Option<String> {
    processes::running().ok()?.first().and_then(|g| trimmed(g))
}

fn draw() -> Result<(), String> {
    let rows: Vec<Value> = STATE.with(|s| {
        let s = s.borrow();
        let several = s.rosters.len() > 1;
        // The host in the value, so somebody on two servers can tell them apart.
        s.rosters.iter().flat_map(|(host, entries)| entries.iter().map(move |(who, game)| json!({ "label": who, "value": if several { format!("{game} · {host}") } else { game.clone() } }))).collect()
    });
    if rows.is_empty() { ui::clear() } else { ui::panel(&json!({ "title": "Playing now", "rows": rows })) }
}

fn sync(changed: bool) -> Result<(), String> {
    let hosts = messaging::servers()?;
    // A server we left gets a hello again if we come back, and its people leave the panel with it.
    let gone: Vec<String> = STATE.with(|s| s.borrow().greeted.iter().filter(|h| !hosts.contains(h)).cloned().collect());
    for host in gone {
        let dropped = STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.greeted.retain(|h| *h != host);
            s.rosters.remove(&host).is_some()
        });
        if dropped {
            let _ = draw();
        }
    }
    let game = STATE.with(|s| s.borrow().game.clone());
    for host in &hosts {
        let new = STATE.with(|s| !s.borrow().greeted.contains(host));
        if !new && !changed {
            continue;
        }
        if new {
            STATE.with(|s| s.borrow_mut().greeted.push(host.clone()));
            messaging::send("hello", &json!({ "v": PROTOCOL }), Some(host))?;
        }
        messaging::send("playing", &json!({ "v": PROTOCOL, "game": game }), Some(host))?;
    }
    Ok(())
}

fn tick() -> Result<(), String> {
    let current = read_game();
    let changed = STATE.with(|s| {
        let mut s = s.borrow_mut();
        let changed = s.game != current;
        s.game = current.clone();
        changed
    });
    // Your own status line needs no server plugin. Thirty messages per ten seconds is the limit, so sync sends on a change or a new server.
    let r = if changed { set_activity(&current.map(|g| format!("🎮 {g}")).unwrap_or_default()) } else { Ok(()) }.and_then(|_| sync(changed));
    if let Err(e) = r {
        log::error(&format!("presence: {e}"));
    }
    if !STATE.with(|s| s.borrow().stopped) {
        after(POLL_MS, tick)?;
    }
    Ok(())
}

fn activate() -> Result<(), String> {
    // Refused without `messaging`; the status line still works, as in TS.
    let _ = messaging::on("roster", |m| {
        // From your own server half, built out of other people's messages. Checked anyway.
        let Some(list) = m.data.as_array() else { return Ok(()) };
        let entries = list.iter().filter_map(|e| Some((e["who"].as_str()?.to_string(), e["game"].as_str()?.to_string()))).collect();
        STATE.with(|s| s.borrow_mut().rosters.insert(m.host, entries));
        draw()
    });
    on("cleanup", |_| {
        STATE.with(|s| s.borrow_mut().stopped = true);
        // Turning it off takes the status line and the panel with it, or you're Factorio forever.
        let _ = set_activity("");
        let _ = ui::clear();
        Ok(())
    })?;
    tick()
}

gryt_addon::export!(activate);
