use gryt_core::contact_prefs::{Prefs, Rule};
use gryt_core::mls_driver::Wire;
use gryt_core::session::{Command, Event, Session};
use gryt_core::transport::{Push, Request};
use gryt_session::mls_dm::{self, DmEvent, Input};
use gryt_session::storage::Storage;
use std::sync::Arc;
use serde_json::{json, Value};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};

use crate::{push, Events};

pub struct Mls {
    pub inputs: UnboundedSender<Input>,
    pub requests: UnboundedReceiver<Request>,
    pub pushes: UnboundedSender<Push>,
}

pub fn spawn(rt: &tokio::runtime::Runtime, seed: [u8; 32], nickname: String, store: Arc<dyn Storage>, commands: UnboundedSender<Command>, events: Events) -> Mls {
    let (requests_tx, requests) = unbounded_channel();
    let (inputs, inputs_rx) = unbounded_channel();
    let (pushes, pushes_rx) = unbounded_channel();
    rt.spawn(mls_dm::run(seed, nickname, Wire::new(requests_tx), store, commands, inputs_rx, pushes_rx, move |e| push(&events, event_json(e))));
    Mls { inputs, requests, pushes }
}

pub fn forward(inputs: &UnboundedSender<Input>, s: &Session, event: &Event) {
    let input = match event {
        Event::Ready => Input::Ready { scope: s.identity_scope(), me: s.server_user_id().unwrap_or_default() },
        Event::Members(_) | Event::DirectMessages { .. } | Event::DirectOpened(_) => Input::Session(event.clone()),
        _ => return,
    };
    let _ = inputs.send(input);
}

pub fn send(inputs: &UnboundedSender<Input>, command: &Value) -> Option<Value> {
    let text = |key: &str| command.get(key).and_then(Value::as_str).map(str::to_string);
    let (Some(conversation_id), Some(body)) = (text("conversation_id"), text("text")) else {
        return Some(json!({ "type": "error", "message": "dm_send needs a conversation_id and text" }));
    };
    let random: [u8; 16] = gryt_core::seed::generate_seed()[..16].try_into().expect("16 of 32");
    let id = text("id").unwrap_or_else(|| gryt_core::bug_report::uuid_v4(random));
    let _ = inputs.send(Input::Send { conversation_id, id, text: body });
    None
}

pub fn history(inputs: &UnboundedSender<Input>, command: &Value) -> Option<Value> {
    let Some(conversation_id) = command.get("conversation_id").and_then(Value::as_str) else {
        return Some(json!({ "type": "error", "message": "dm_history needs a conversation_id" }));
    };
    let _ = inputs.send(Input::History { conversation_id: conversation_id.into() });
    None
}

pub fn contact_prefs(commands: &UnboundedSender<Command>, command: &Value) -> Option<Value> {
    let rule = |key: &str| command.get(key).and_then(Value::as_str).and_then(Rule::parse);
    let (Some(messages), Some(calls)) = (rule("messages"), rule("calls")) else {
        return Some(json!({ "type": "error", "message": "contact_prefs needs messages and calls: everyone, friends or nobody" }));
    };
    let _ = commands.send(Command::SetContactPrefs(Prefs { messages, calls }));
    None
}

fn event_json(e: DmEvent) -> Value {
    match e {
        DmEvent::Ready { device_id } => json!({ "type": "mls_ready", "device_id": device_id }),
        DmEvent::Removed => json!({ "type": "mls_removed" }),
        DmEvent::History { conversation_id, messages } => {
            let messages: Vec<Value> = messages.iter().map(|m| json!({ "id": m.message_id, "sender_id": m.sender_id, "text": m.text, "sent_at": m.sent_at })).collect();
            json!({ "type": "dm_history", "conversation_id": conversation_id, "messages": messages })
        }
        DmEvent::Message { conversation_id, seq, sender, id, text } => {
            json!({ "type": "dm_message", "conversation_id": conversation_id, "seq": seq, "sender_id": sender, "id": id, "text": text })
        }
        DmEvent::Sent { conversation_id, id, seq } => json!({ "type": "dm_sent", "conversation_id": conversation_id, "id": id, "seq": seq }),
        DmEvent::Failed { conversation_id, id, error } => json!({ "type": "dm_failed", "conversation_id": conversation_id, "id": id, "error": error }),
        DmEvent::Error(message) => json!({ "type": "mls_error", "message": message }),
    }
}
