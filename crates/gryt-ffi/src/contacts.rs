use gryt_core::session::Command;
use gryt_session::{dm_feeds, friends};
use serde_json::{json, Value};
use tokio::sync::mpsc::UnboundedSender;

use crate::now_ms;

pub fn friends_json(host: &str) -> Value {
    let (incoming, unconfirmed, confirmed) = friends::store().groups();
    let people = |list: Vec<friends::Entry>| -> Vec<Value> {
        list.into_iter().filter(|e| e.host == host).map(|e| json!({ "id": e.person.server_user_id, "nickname": e.person.nickname })).collect()
    };
    json!({
        "type": "friends",
        "friends": friends::store().ids_on(host),
        "confirmed": people(confirmed),
        "unconfirmed": people(unconfirmed),
        "incoming": people(incoming),
    })
}

pub fn handle(commands: &UnboundedSender<Command>, host: &str, command: &Value) -> Option<Value> {
    let text = |key: &str| command.get(key).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string);
    let refuse = |message: &str| Some(json!({ "type": "error", "message": message }));
    let send = |c: Command| {
        let _ = commands.send(c);
        None
    };
    match command["type"].as_str().unwrap_or_default() {
        "friends" => send(Command::ListFriends),
        "friend" => match (text("action").filter(|a| ["request", "accept", "decline", "cancel", "remove"].contains(&a.as_str())), text("server_user_id")) {
            (Some(action), Some(server_user_id)) => {
                friends::store().note_outbound(host, &format!("friend:{action}"), &server_user_id, now_ms());
                send(Command::Friend { action, server_user_id })
            }
            _ => refuse("friend needs an action (request, accept, decline, cancel or remove) and a server_user_id"),
        },
        "friend_confirm" => match text("server_user_id").and_then(|id| friends::store().person(host, &id)) {
            Some(person) => {
                friends::store().confirm(host, &person, now_ms());
                Some(friends_json(host))
            }
            None => refuse("friend_confirm needs a server_user_id the server lists as a friend"),
        },
        "reachable" => {
            let ids: Vec<String> = command.get("ids").and_then(Value::as_array).into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).collect();
            send(Command::ContactReachable(ids))
        }
        "group_create" => {
            let member_ids: Vec<String> = command.get("member_ids").and_then(Value::as_array).into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).collect();
            if member_ids.is_empty() { refuse("group_create needs member_ids") } else { send(Command::CreateGroup { member_ids }) }
        }
        "group_update" => match text("conversation_id") {
            Some(conversation_id) => {
                // dm:group:update sets both fields every time, so the one not given keeps its current value.
                let current = dm_feeds::store().for_host(host).into_iter().find(|c| c.conversation_id == conversation_id);
                let keep = |key: &str, now: Option<String>| match command.get(key) {
                    Some(Value::String(s)) => Some(s.trim().to_string()).filter(|s| !s.is_empty()),
                    Some(_) => None,
                    None => now,
                };
                let name = keep("name", current.as_ref().and_then(|c| c.name.clone()));
                let icon_file_id = keep("icon_file_id", current.and_then(|c| c.icon_file_id));
                send(Command::UpdateGroup { conversation_id, name, icon_file_id })
            }
            None => refuse("group_update needs a conversation_id"),
        },
        "group_add" => match (text("conversation_id"), text("server_user_id")) {
            (Some(conversation_id), Some(target_server_user_id)) => send(Command::AddToGroup { conversation_id, target_server_user_id }),
            _ => refuse("group_add needs a conversation_id and server_user_id"),
        },
        "group_leave" => match text("conversation_id") {
            Some(conversation_id) => send(Command::LeaveGroup { conversation_id }),
            None => refuse("group_leave needs a conversation_id"),
        },
        other => refuse(&format!("unknown command {other}")),
    }
}
