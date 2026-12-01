use gryt_core::contact_prefs::{Prefs, Rule};
use gryt_core::dm_archive::{self, Content, Read};
use gryt_core::mls_driver::Wire;
use gryt_core::session::{Command, Event, Session};
use gryt_core::transport::{Push, Request};
use gryt_core::push_client::PUSH_RELAY;
use gryt_session::mls_dm::{self, DmEvent, Input, PushRequest};
use gryt_session::storage::{load_push, Storage};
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
    let refuse = |message: &str| Some(json!({ "type": "error", "message": message }));
    let Some(conversation_id) = text("conversation_id") else { return refuse("dm_send needs a conversation_id") };
    let mut wire = match (command.get("content"), text("text")) {
        (Some(Value::Object(c)), _) => Value::Object(c.clone()),
        (None, Some(body)) => json!({ "type": "message", "text": body, "replyTo": command.get("reply_to") }),
        _ => return refuse("dm_send needs text or a content object"),
    };
    if wire.get("replyTo").is_some_and(Value::is_null) {
        wire.as_object_mut().expect("an object").remove("replyTo");
    }
    if wire.get("id").is_none() {
        let random: [u8; 16] = gryt_core::seed::generate_seed()[..16].try_into().expect("16 of 32");
        wire["id"] = json!(text("id").unwrap_or_else(|| gryt_core::bug_report::uuid_v4(random)));
    }
    wire["v"] = json!(dm_archive::VERSION);
    match dm_archive::read(wire.to_string().as_bytes()) {
        Read::Content(content @ (Content::Message { .. } | Content::Edit { .. } | Content::Delete { .. } | Content::Reaction { .. })) => {
            let _ = inputs.send(Input::Send { conversation_id, content });
            None
        }
        _ => refuse("dm_send takes a message, edit, delete or reaction"),
    }
}

pub fn group_send(inputs: &UnboundedSender<Input>, command: &Value) -> Option<Value> {
    let text = |key: &str| command.get(key).and_then(Value::as_str).map(str::to_string);
    let (Some(conversation_id), Some(body)) = (text("conversation_id"), text("text")) else {
        return Some(json!({ "type": "error", "message": "group_send needs a conversation_id and text" }));
    };
    let random: [u8; 16] = gryt_core::seed::generate_seed()[..16].try_into().expect("16 of 32");
    let id = text("id").unwrap_or_else(|| gryt_core::bug_report::uuid_v4(random));
    let plaintext_ok = command.get("plaintext_ok").and_then(Value::as_bool).unwrap_or(false);
    let _ = inputs.send(Input::GroupSend { conversation_id, id, text: body, reply_to: text("reply_to"), plaintext_ok });
    None
}

pub fn mode(inputs: &UnboundedSender<Input>, command: &Value) -> Option<Value> {
    let text = |key: &str| command.get(key).and_then(Value::as_str).map(str::to_string);
    let (Some(conversation_id), Some(peer)) = (text("conversation_id"), text("peer")) else {
        return Some(json!({ "type": "error", "message": "dm_mode needs a conversation_id and peer" }));
    };
    let _ = inputs.send(Input::Mode { conversation_id, peer });
    None
}

pub fn history(inputs: &UnboundedSender<Input>, command: &Value) -> Option<Value> {
    let Some(conversation_id) = command.get("conversation_id").and_then(Value::as_str) else {
        return Some(json!({ "type": "error", "message": "dm_history needs a conversation_id" }));
    };
    let _ = inputs.send(Input::History { conversation_id: conversation_id.into() });
    None
}

pub fn push_register(inputs: &UnboundedSender<Input>, host: &str, command: &Value) -> Option<Value> {
    let Some(token) = command.get("token").and_then(Value::as_str).filter(|t| !t.is_empty()) else {
        return Some(json!({ "type": "error", "message": "push_register needs the device's push token" }));
    };
    let flag = |key: &str, default: bool| command.get(key).and_then(Value::as_bool).unwrap_or(default);
    let list = |key: &str| command.get(key).and_then(Value::as_array).map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default();
    let _ = inputs.send(Input::PushRegister(PushRequest {
        host: host.into(),
        relay_url: command.get("relay").and_then(Value::as_str).unwrap_or(PUSH_RELAY).into(),
        token: token.into(),
        android: flag("android", cfg!(target_os = "android")),
        sandbox: flag("sandbox", false),
        muted: list("muted"),
        loud: list("all"),
        everyone: flag("everyone", true),
        dm_text: flag("dm_text", true),
    }));
    None
}

pub fn push_open(store: &dyn Storage, command: &Value) -> Value {
    let text = |key: &str| command.get(key).and_then(Value::as_str).unwrap_or_default();
    let preview = load_push(store).open_push_preview(text("tag"), text("blob"));
    let preview = preview.map(|p| json!({ "t": p.t, "s": p.s, "b": p.b, "o": p.o, "m": p.m, "dm": p.dm }));
    json!({ "type": "push_preview", "tag": text("tag"), "preview": preview })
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
        DmEvent::OtherIdentity { registered } => json!({ "type": "mls_other_identity", "registered": registered }),
        DmEvent::Removed => json!({ "type": "mls_removed" }),
        DmEvent::PushRegistered { dm_preview } => json!({ "type": "push_registered", "dm_preview": dm_preview }),
        DmEvent::History { conversation_id, messages, pending } => {
            let messages: Vec<Value> = messages.iter().map(|m| json!({ "id": m.message_id, "sender_id": m.sender_id, "text": m.text, "sent_at": m.sent_at })).collect();
            let pending: Vec<Value> = pending.iter().map(|o| json!({ "id": o.id, "text": o.text, "at": o.at })).collect();
            json!({ "type": "dm_history", "conversation_id": conversation_id, "messages": messages, "pending": pending })
        }
        DmEvent::Message { conversation_id, seq, sender, device, at, content, live } => {
            let wire: Value = serde_json::from_slice(&dm_archive::encode(&content)).unwrap_or_default();
            let kind = if matches!(content, Content::Message { .. }) { "dm_message" } else { "dm_change" };
            let mut e = json!({ "type": kind, "conversation_id": conversation_id, "seq": seq, "sender_id": sender, "device_id": device, "at": at, "id": content.id(), "content": wire, "live": live });
            if let Content::Message { text, reply_to, .. } = &content {
                e["text"] = json!(text);
                e["reply_to"] = json!(reply_to);
            }
            e
        }
        DmEvent::Mode { conversation_id, peer, mode, reason } => json!({ "type": "dm_mode", "conversation_id": conversation_id, "peer": peer, "mode": mode, "reason": reason }),
        DmEvent::Sent { conversation_id, id, seq, at, content } => {
            let wire: Value = serde_json::from_slice(&dm_archive::encode(&content)).unwrap_or_default();
            json!({ "type": "dm_sent", "conversation_id": conversation_id, "id": id, "seq": seq, "at": at, "content": wire })
        }
        DmEvent::Waiting { conversation_id, id } => json!({ "type": "dm_waiting", "conversation_id": conversation_id, "id": id }),
        DmEvent::Failed { conversation_id, id, error } => json!({ "type": "dm_failed", "conversation_id": conversation_id, "id": id, "error": error }),
        DmEvent::GroupSent { conversation_id, id, sealed } => json!({ "type": "group_sent", "conversation_id": conversation_id, "id": id, "sealed": sealed }),
        DmEvent::GroupPlaintext { conversation_id, id, blocked } => {
            let blocked: Vec<Value> = blocked.iter().map(|(member, reason)| json!({ "member_id": member, "reason": reason })).collect();
            json!({ "type": "group_plaintext", "conversation_id": conversation_id, "id": id, "blocked": blocked })
        }
        DmEvent::Error(message) => json!({ "type": "mls_error", "message": message }),
    }
}
