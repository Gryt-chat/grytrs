//! The server half of `presence`, ported from the TS server's `examples/presence`. The client half is
//! in the client repo. Gryt caps only a payload's size and depth, so the shape is this plugin's to check.

use std::cell::RefCell;

use gryt_plugin::{Value, json, log, messaging, on};

/// Bump this if you change what the two halves say to each other.
const PROTOCOL: f64 = 1.0;
/// A game name people will read, so it's kept to something that renders.
const MAX_GAME: usize = 80;

thread_local! {
    /// userId -> { who, game }, in the order they first showed up. In memory: every client says hello on reconnect.
    static PLAYING: RefCell<Vec<(String, Value)>> = const { RefCell::new(Vec::new()) };
}

fn roster() -> Value {
    PLAYING.with(|p| Value::Array(p.borrow().iter().map(|(_, v)| v.clone()).collect()))
}

/// Gone from the roster; false when they weren't on it.
fn remove(user_id: &str) -> bool {
    PLAYING.with(|p| {
        let mut p = p.borrow_mut();
        let before = p.len();
        p.retain(|(id, _)| id != user_id);
        p.len() != before
    })
}

/// JS's `trim().slice(0, n)`: its whitespace, and n UTF-16 units.
fn trimmed(s: &str, n: usize) -> String {
    let s = s.trim_matches(|c: char| (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}');
    let mut units = 0;
    s.chars().take_while(|c| { units += c.len_utf16(); units <= n }).collect()
}

fn activate() -> Result<(), String> {
    messaging::on("playing", |m| {
        // Somebody else's bytes.
        if m.data["v"].as_f64() != Some(PROTOCOL) {
            return Ok(());
        }
        let game = m.data["game"].as_str().map(|g| trimmed(g, MAX_GAME)).unwrap_or_default();
        // Off the connection, not the payload, so nobody puts somebody else on the roster.
        let who = m.nickname.unwrap_or_else(|| "Somebody".into());
        if !game.is_empty() {
            let entry = json!({ "who": who, "game": game });
            PLAYING.with(|p| {
                let mut p = p.borrow_mut();
                match p.iter_mut().find(|(id, _)| *id == m.user_id) {
                    Some(slot) => slot.1 = entry,
                    None => p.push((m.user_id.clone(), entry)),
                }
            });
        } else if !remove(&m.user_id) {
            return Ok(());
        }
        messaging::send("roster", &roster(), None);
        Ok(())
    });

    // `member:joined` fires for a new member, not for the reconnects an existing one makes all day.
    messaging::on("hello", |m| {
        if PLAYING.with(|p| p.borrow().is_empty()) {
            return Ok(());
        }
        messaging::send("roster", &roster(), Some(&[m.user_id.as_str()]));
        Ok(())
    });

    // Gone means gone, or the roster keeps them until the server restarts.
    on("member:left", |member| {
        if remove(member["userId"].as_str().unwrap_or_default()) {
            messaging::send("roster", &roster(), None);
        }
        Ok(())
    });

    log::info("presence ready");
    Ok(())
}

gryt_plugin::export!(activate);
