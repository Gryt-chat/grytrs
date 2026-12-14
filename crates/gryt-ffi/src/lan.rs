use std::collections::HashSet;
use std::sync::Mutex;

use gryt_core::lan_discovery::{addr, Change};
use gryt_session::lan_scan::LanScan;
use serde_json::{json, Value};

use crate::{push, Events};

fn change_json(change: &Change) -> Value {
    match change {
        Change::Discovered(s) => {
            json!({ "type": "lan_server", "name": s.name, "host": s.host, "port": s.port, "addr": addr(s), "version": s.version, "server_id": s.server_id })
        }
        Change::Removed { host, port } => json!({ "type": "lan_server_gone", "host": host, "port": port }),
    }
}

pub fn handle(scan: &Mutex<Option<LanScan>>, events: &Events, command: &Value) -> Option<Value> {
    let mut scan = scan.lock().expect("lan scan");
    let state = match command.get("action").and_then(Value::as_str) {
        Some("start") => {
            match scan.as_ref() {
                Some(running) => running.rescan(),
                None => {
                    let events = events.clone();
                    match LanScan::start(HashSet::new(), move |changes| changes.iter().for_each(|c| push(&events, change_json(c)))) {
                        Ok(started) => *scan = Some(started),
                        Err(e) => return Some(json!({ "type": "error", "message": format!("lan_scan couldn't start: {e}") })),
                    }
                }
            }
            "started"
        }
        Some("stop") => {
            *scan = None;
            "stopped"
        }
        _ => return Some(json!({ "type": "error", "message": "lan_scan needs an action, start or stop" })),
    };
    Some(json!({ "type": "lan_scan", "state": state }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gryt_core::lan_discovery::LanServer;

    #[test]
    fn a_found_server_has_the_address_to_type_in() {
        let found = |port| Change::Discovered(LanServer { name: "Bokhylla".into(), host: "10.0.0.7".into(), port, version: Some("1.12.7".into()), server_id: None });
        assert_eq!(change_json(&found(5098)), json!({ "type": "lan_server", "name": "Bokhylla", "host": "10.0.0.7", "port": 5098, "addr": "10.0.0.7:5098", "version": "1.12.7", "server_id": null }));
        assert_eq!(change_json(&found(443))["addr"], "10.0.0.7");
        assert_eq!(change_json(&Change::Removed { host: "10.0.0.7".into(), port: 5098 }), json!({ "type": "lan_server_gone", "host": "10.0.0.7", "port": 5098 }));
    }

    #[test]
    fn scanning_starts_stops_and_asks_for_an_action() {
        let (scan, events) = (Mutex::default(), Events::default());
        let state = |action: &str| handle(&scan, &events, &json!({ "type": "lan_scan", "action": action })).unwrap();
        assert_eq!(state("start")["state"], "started");
        assert_eq!(state("start")["state"], "started");
        assert!(scan.lock().unwrap().is_some());
        assert_eq!(state("stop")["state"], "stopped");
        assert!(scan.lock().unwrap().is_none());
        assert_eq!(state("dance")["type"], "error");
    }
}
