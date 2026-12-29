use std::sync::Mutex;

use gryt_core::friend_list as fl;
use gryt_core::lang::tr;
use gryt_core::message_requests as mr;
use gryt_core::session::Command;
use gryt_session::storage::Storage;
use gryt_session::{dm_feeds, friends};
use serde_json::{json, Value};
use tokio::sync::mpsc::UnboundedSender;

use crate::now_ms;

fn books(store: &dyn Storage) -> Value {
    store.get(fl::BOOK_KEY).ok().flatten().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_else(|| json!({}))
}

pub fn restore(store: &dyn Storage, host: &str) {
    let (book, notified) = fl::from_stored(&books(store)[host]);
    friends::store().restore(host, book, notified);
}

// Without this a restart asks about every friend again. Every server's connection writes to the same map.
pub fn keep(store: Option<&dyn Storage>, host: &str) {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let Some(store) = store else { return };
    let mut all = books(store);
    let (book, notified) = friends::store().saved(host);
    let now = fl::to_stored(&book, &notified);
    if all[host] != now {
        all[host] = now;
        let _ = store.put(fl::BOOK_KEY, all.to_string().as_bytes());
    }
}

// Newest first. Without a member id there's nobody left on the server to let back in.
pub fn blocks_json(list: &[gryt_core::report_user::BlockedPerson]) -> Value {
    let mut list: Vec<_> = list.iter().filter(|b| b.server_user_id.is_some()).collect();
    list.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    json!({ "type": "blocks", "blocked": list.iter().map(|b| json!({ "id": b.server_user_id, "nickname": b.nickname })).collect::<Vec<_>>() })
}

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
        "outgoing": people(friends::store().asked(host)),
    })
}

// What the message box says and allows while the other side hasn't let you write freely.
pub fn standing_json(c: &gryt_core::dm::Conversation) -> Option<Value> {
    let (s, name) = (mr::standing(c)?, gryt_core::dm::conversation_title(c));
    Some(json!({ "hint": s.text_refusal(&name, ""), "files": s.file_refusal(&name), "max": mr::MAX_CHARS, "too_long": tr(mr::TOO_LONG) }))
}

pub fn waits(host: &str, conversation_id: &str) -> Option<Value> {
    let c = dm_feeds::store().for_host(host).into_iter().find(|c| c.conversation_id == conversation_id)?;
    let why = mr::standing(&c)?.text_refusal(&gryt_core::dm::conversation_title(&c), "")?;
    Some(json!({ "type": "refused", "message": why, "error": "request_waiting", "fatal": false, "voice": false }))
}

// The chats, the requests and the notifications page's row about them.
pub fn push_lists(events: &crate::Events, store: Option<&dyn Storage>, host: &str, url: crate::FileUrl) {
    crate::push(events, crate::dms_json(host, url));
    crate::push(events, requests_json(host, url));
    crate::inbox::told_requests(store, host).into_iter().for_each(|v| crate::push(events, v));
}

pub fn requests_json(host: &str, url: crate::FileUrl) -> Value {
    let feeds = dm_feeds::store();
    let waiting: Vec<Value> = feeds
        .requests()
        .iter()
        .filter(|e| e.host == host)
        .filter_map(|e| {
            let (c, p) = (&e.conversation, e.conversation.other.as_ref()?);
            let picture = crate::art::avatar_url(&p.nickname, p.avatar_worn.as_deref(), p.avatar_file_id.as_ref().map(|id| url(id, false)).filter(|u| !u.is_empty()));
            let text = feeds.preview(&gryt_core::dm_rows::preview_key(host, &c.conversation_id)).map(|t| if t.is_empty() { tr(mr::UNREADABLE).to_string() } else { t });
            Some(json!({ "id": c.conversation_id, "person": { "id": p.server_user_id, "nickname": gryt_core::dm::conversation_title(c), "picture": picture }, "group": c.is_group(), "text": text }))
        })
        .collect();
    json!({ "type": "message_requests", "requests": waiting })
}

pub fn handle(commands: &UnboundedSender<Command>, host: &str, command: &Value) -> Option<Value> {
    let text = |key: &str| command.get(key).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string);
    let refuse = |message: &str| Some(json!({ "type": "error", "message": message }));
    let send = |c: Command| {
        let _ = commands.send(c);
        None
    };
    match command["type"].as_str().unwrap_or_default() {
        "friends" => {
            send(Command::ListBlocks);
            send(Command::ListFriends)
        }
        "friend" => match (text("action").filter(|a| ["request", "accept", "decline", "cancel", "remove"].contains(&a.as_str())), text("server_user_id")) {
            (Some(action), Some(server_user_id)) => {
                friends::store().note_outbound(host, &format!("friend:{action}"), &server_user_id, now_ms());
                send(Command::Friend { action, server_user_id })
            }
            _ => refuse("friend needs an action (request, accept, decline, cancel or remove) and a server_user_id"),
        },
        "block" => match text("server_user_id") {
            Some(id) => {
                friends::store().note_outbound(host, "user:block", &id, now_ms());
                send(Command::Block(id))
            }
            None => refuse("block needs a server_user_id"),
        },
        "unblock" => match text("server_user_id") {
            Some(id) => send(Command::Unblock(id)),
            None => refuse("unblock needs a server_user_id"),
        },
        "message_request" => match (text("conversation_id"), command["accept"].as_bool()) {
            // The server only hears about the ones it's waiting for itself.
            (Some(conversation_id), Some(accept)) => match gryt_session::let_in::store().answer(host, &conversation_id, accept) {
                true => send(Command::AnswerMessageRequest { conversation_id, accept }),
                false => None,
            },
            _ => refuse("message_request needs a conversation_id and accept"),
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
            gryt_session::let_in::store().expect_group(host, now_ms());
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_store::Memory;

    #[test]
    fn a_friend_is_still_a_friend_after_a_restart() {
        let store = Memory::default();
        let person = fl::Person { server_user_id: "f".into(), nickname: Some("Finch".into()), at: String::new() };
        friends::store().confirm("kept-a", &person, 1);
        friends::store().confirm("kept-b", &person, 1);
        keep(Some(&store), "kept-a");
        keep(Some(&store), "kept-b");
        // A fresh process has an empty book, which a host this one never saw stands in for.
        let saved = books(&store);
        store.put(fl::BOOK_KEY, json!({ "kept-c": saved["kept-a"], "kept-b": saved["kept-b"] }).to_string().as_bytes()).unwrap();
        restore(&store, "kept-c");
        assert_eq!(friends::store().ids_on("kept-c"), ["f"]);
    }
}
