use std::sync::Arc;

use gryt_core::lang::tr;
use gryt_core::add_server::{account_chip, members_line, parse_server_input, PRIVATE_INFO};
use gryt_core::invites::normalize_host;
use gryt_core::invite_dialog::{fetch_info, Lookup};
use gryt_core::server_scheme;
use gryt_session::storage::Storage;
use serde_json::{json, Value};

use crate::{push, Events, HostStorage};

pub async fn pick_secure(host: &str, storage: Option<&dyn Storage>) -> bool {
    let read = || storage.and_then(|s| s.get(server_scheme::KEY).ok().flatten()).and_then(|b| String::from_utf8(b).ok());
    let save = |value: String| {
        if let Some(s) = storage {
            let _ = s.put(server_scheme::KEY, value.as_bytes());
        }
    };
    server_scheme::pick(host, read, save).await
}

// links is every loaded message as [id, the id it replies to or null]; at is where the chain's messages are in it.
pub fn reply_chain(command: &Value) -> Value {
    let links: Vec<(&str, Option<&str>)> = command["links"].as_array().into_iter().flatten().filter_map(|l| Some((l[0].as_str()?, l[1].as_str()))).collect();
    json!({ "type": "reply_chain", "at": gryt_core::reply_chain::of(&links, command["id"].as_str().unwrap_or_default()) })
}

// What somebody typed or pasted to add a server: an address, or an invite link.
pub fn typed(input: &str) -> Value {
    let found = parse_server_input(input);
    let scheme = input.trim().split_once("://").map(|(s, _)| s.to_ascii_lowercase()).filter(|_| found.code.is_empty() && !found.host.is_empty());
    let secure = match scheme.as_deref() {
        Some("http" | "ws") => Some(false),
        Some("https" | "wss") if normalize_host(input) == found.host => Some(true),
        _ => None,
    };
    json!({ "type": "server_input", "host": found.host, "code": found.code, "secure": secure })
}

pub fn spawn(command: &Value, storage: Option<Arc<HostStorage>>, events: Events) -> Option<Value> {
    let input = command.get("input").and_then(Value::as_str).unwrap_or_default().to_string();
    let found = parse_server_input(&input);
    if found.host.is_empty() {
        return Some(json!({ "type": "error", "message": "lookup needs an address or an invite link" }));
    }
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("tokio runtime");
        let lookup = rt.block_on(fetch_info(&found.host));
        let secure = match lookup {
            Lookup::Error(_) => None,
            _ => Some(rt.block_on(pick_secure(&found.host, storage.as_deref().map(|s| s as &dyn Storage)))),
        };
        let mut out = json!({ "type": "lookup", "input": input, "host": found.host, "code": found.code, "secure": secure });
        match &lookup {
            Lookup::Info(i) => {
                out["status"] = "info".into();
                out["info"] = json!({
                    "name": i.name, "description": i.description, "members": i.members, "members_line": i.members.as_deref().map(members_line),
                    "lan_open": i.lan_open, "identity_tiers": i.identity_tiers, "join_policy": i.join_policy,
                    "account": account_chip(Some(&lookup)).map(|(text, ok)| json!({ "text": text, "ok": ok })),
                });
            }
            Lookup::Private => {
                out["status"] = "private".into();
                out["message"] = tr(PRIVATE_INFO).into();
            }
            Lookup::Error(message) => {
                out["status"] = "error".into();
                out["message"] = message.as_str().into();
            }
            Lookup::Loading => {}
        }
        push(&events, out);
    });
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pasted_invite_gives_its_server_and_code_and_an_address_keeps_its_scheme() {
        let read = |s| { let v = typed(s); (v["host"].as_str().unwrap().to_string(), v["code"].as_str().unwrap().to_string(), v["secure"].as_bool()) };
        assert_eq!(read(" https://gryt.chat/invite?host=a.example&code=AbC "), ("a.example".into(), "abc".into(), None));
        assert_eq!(read("https://gryt.chat/invite?host=a.example"), ("a.example".into(), String::new(), None));
        assert_eq!(read("http://10.0.0.2:5000/"), ("10.0.0.2:5000".into(), String::new(), Some(false)));
        assert_eq!(read("https://a.example"), ("a.example".into(), String::new(), Some(true)));
        assert_eq!(read("a.example"), ("a.example".into(), String::new(), None));
        assert_eq!(read("  ").0, "");
    }
}
