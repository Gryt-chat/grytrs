//! `lib/callMembers.ts`: the conversation id written back onto the clients the
//! server wouldn't name. `voice:call:members` only goes to the call's room, so
//! hearing it is proof of who's in that call.

use serde_json::Value;

use crate::held_presence::Roster;

/// Who is in each conversation call, as last heard, by conversation id in arrival order.
pub type CallMemberships = Vec<(String, Vec<String>)>;

/// `applyCallMemberships`: each known call's id on the clients in it. Only on
/// somebody the server still has in a channel, or a client who left stays in the call view.
pub fn apply_call_memberships(clients: &Roster, memberships: &CallMemberships) -> Roster {
    // A member named by two calls is in the later one, as a `Map` set twice is.
    let conversation_of = |user: &str| memberships.iter().rev().find(|(_, ids)| ids.iter().any(|id| id == user)).map(|(c, _)| c.as_str());
    clients
        .iter()
        .map(|(id, client)| {
            let conversation = client
                .get("serverUserId")
                .and_then(Value::as_str)
                .filter(|u| !u.is_empty())
                .and_then(conversation_of);
            let differs = |c: &str| client.get("voiceChannelId").and_then(Value::as_str) != Some(c);
            match conversation {
                Some(c) if client.get("hasJoinedChannel").is_some_and(crate::js::truthy) && differs(c) => {
                    let mut next = client.clone();
                    if let Some(map) = next.as_object_mut() {
                        map.insert("voiceChannelId".into(), Value::String(c.to_string()));
                    }
                    (id.clone(), next)
                }
                _ => (id.clone(), client.clone()),
            }
        })
        .collect()
}

/// `rememberCallMembers`: the memberships after one `voice:call:members`. An
/// empty list drops the conversation, so its id isn't written onto whoever connects next.
pub fn remember_call_members(memberships: &CallMemberships, conversation_id: &str, server_user_ids: &[String]) -> CallMemberships {
    let mut next = memberships.clone();
    if server_user_ids.is_empty() {
        next.retain(|(c, _)| c != conversation_id);
    } else if let Some(slot) = next.iter_mut().find(|(c, _)| c == conversation_id) {
        slot.1 = server_user_ids.to_vec();
    } else {
        next.push((conversation_id.to_string(), server_user_ids.to_vec()));
    }
    next
}
