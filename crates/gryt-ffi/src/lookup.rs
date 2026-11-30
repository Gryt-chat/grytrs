use std::sync::Arc;

use gryt_core::add_server::{account_chip, members_line, parse_server_input, PRIVATE_INFO};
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
                out["message"] = PRIVATE_INFO.into();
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
