use std::path::PathBuf;

use gryt_core::dm_archive::{Archive, Outboxed};
use gryt_core::old_archive::unhex;
use gryt_core::seed::identity_scope_for;
use gryt_core::server_pins::Pins;
use gryt_session::mls_dm::key;
use serde_json::{Map, Value, json};

// read_archives <the app's folder> [<conversation> <text to leave there for the app to send>], with the seed as hex in GRYT_SEED.
fn main() {
    let folder = PathBuf::from(std::env::args().nth(1).expect("the app's folder"));
    let seed = unhex(&std::env::var("GRYT_SEED").expect("GRYT_SEED")).expect("hex");
    let pins: Pins = std::fs::read(folder.join("server-pins")).ok().map(|b| serde_json::from_slice(&b).expect("server-pins")).unwrap_or_default();
    let queue: Vec<String> = std::env::args().skip(2).collect();
    let mut out = Map::new();
    for host in pins.host_index.keys() {
        let scope = identity_scope_for(host, pins.origin_key_id(host).as_deref());
        let conversations = match std::fs::read(folder.join(key(&scope, "archive"))) {
            Ok(sealed) => match Archive::open(&seed, &scope, &sealed) {
                Ok(mut archive) => {
                    if let [conversation_id, text] = queue.as_slice()
                        && let Some(at) = archive.messages(conversation_id).last().map(|m| m.sent_at + 1)
                    {
                        archive.outbox.push(Outboxed { conversation_id: conversation_id.clone(), id: format!("queued-{at}"), text: text.clone(), reply_to: None, at });
                        std::fs::write(folder.join(key(&scope, "archive")), archive.seal(&seed, &scope)).expect("saved");
                    }
                    json!(archive.conversations)
                }
                Err(e) => json!({ "error": e }),
            },
            Err(_) => Value::Null,
        };
        out.insert(host.clone(), json!({ "scope": scope, "conversations": conversations }));
    }
    println!("{}", Value::Object(out));
}
