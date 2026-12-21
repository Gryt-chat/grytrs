use std::cell::RefCell;

use gryt_addon::{Value, after, json, log, messaging, on, processes, set_activity, ui};

const POLL_MS: u64 = 15_000;
const PROTOCOL: u32 = 1;

#[derive(Default)]
struct State {
    game: Option<String>,
    stopped: bool,
    greeted: Vec<String>,
    // In the order hosts first sent one, as the TS example's Map keeps them.
    rosters: Vec<(String, Vec<(String, String)>)>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn trimmed(s: &str) -> Option<String> {
    let mut units = 0;
    let g: String = s.trim().chars().take_while(|c| { units += c.len_utf16(); units <= 80 }).collect();
    (!g.is_empty()).then_some(g)
}

fn read_game() -> Option<String> {
    processes::running().ok()?.first().and_then(|g| trimmed(g))
}

fn draw() -> Result<(), String> {
    let rows: Vec<Value> = STATE.with(|s| {
        let s = s.borrow();
        let several = s.rosters.len() > 1;
        s.rosters.iter().flat_map(|(host, entries)| entries.iter().map(move |(who, game)| json!({ "label": who, "value": if several { format!("{game} · {host}") } else { game.clone() } }))).collect()
    });
    if rows.is_empty() { ui::clear() } else { ui::panel(&json!({ "title": "Playing now", "rows": rows })) }
}

fn sync(changed: bool) -> Result<(), String> {
    let hosts = messaging::servers()?;
    let gone: Vec<String> = STATE.with(|s| s.borrow().greeted.iter().filter(|h| !hosts.contains(h)).cloned().collect());
    for host in gone {
        let dropped = STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.greeted.retain(|h| *h != host);
            let had = s.rosters.len();
            s.rosters.retain(|(h, _)| *h != host);
            s.rosters.len() != had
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
    let _ = messaging::on("roster", |m| {
        let Some(list) = m.data.as_array() else { return Ok(()) };
        let entries = list.iter().filter_map(|e| Some((e["who"].as_str()?.to_string(), e["game"].as_str()?.to_string()))).collect();
        STATE.with(|s| {
            let rosters = &mut s.borrow_mut().rosters;
            match rosters.iter_mut().find(|(h, _)| *h == m.host) {
                Some((_, held)) => *held = entries,
                None => rosters.push((m.host, entries)),
            }
        });
        draw()
    });
    on("cleanup", |_| {
        STATE.with(|s| s.borrow_mut().stopped = true);
        let _ = set_activity("");
        let _ = ui::clear();
        Ok(())
    })?;
    tick()
}

gryt_addon::export!(activate);
