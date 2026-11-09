//! The client's `utils/mergeSender.ts`, and the body of `useChat`'s
//! `chat:purge_user` handler: one account's messages and reactions handed to
//! another, or taken away.

use crate::protocol::Message;

/// `mergeSender`: `from`'s message becomes `to`'s, and so do its reactions,
/// counted again. `None` when the message has nothing of `from`'s.
pub fn merge_sender(message: &Message, from: &str, to: &str) -> Option<Message> {
    let sent = message.sender_id.as_deref() == Some(from);
    let reacted = message.reactions.as_ref().is_some_and(|rs| rs.iter().any(|r| r.users.iter().any(|u| u == from)));
    if !sent && !reacted {
        return None;
    }
    let mut out = message.clone();
    if sent {
        out.sender_id = Some(to.to_string());
    }
    if reacted {
        if let Some(rs) = out.reactions.as_mut() {
            for r in rs.iter_mut().filter(|r| r.users.iter().any(|u| u == from)) {
                let mut users: Vec<String> = Vec::new();
                for u in &r.users {
                    let u = if u == from { to } else { u.as_str() };
                    if !users.iter().any(|seen| seen == u) {
                        users.push(u.to_string());
                    }
                }
                r.amount = users.len() as i64;
                r.users = users;
            }
        }
    }
    Some(out)
}

/// `mergeSenders`, in place. True when anything changed.
pub fn merge_senders(messages: &mut [Message], from: &str, to: &str) -> bool {
    let mut changed = false;
    for m in messages.iter_mut() {
        if let Some(merged) = merge_sender(m, from, to) {
            *m = merged;
            changed = true;
        }
    }
    changed
}

/// `chat:purge_user`: `gone`'s messages dropped, and their reactions taken off
/// everyone else's. The server says nothing per reaction, so this is the only place it happens.
pub fn purge_user(messages: &mut Vec<Message>, gone: &str) {
    messages.retain(|m| m.sender_id.as_deref() != Some(gone));
    for m in messages.iter_mut() {
        let Some(rs) = m.reactions.as_mut() else { continue };
        if !rs.iter().any(|r| r.users.iter().any(|u| u == gone)) {
            continue;
        }
        for r in rs.iter_mut().filter(|r| r.users.iter().any(|u| u == gone)) {
            r.users.retain(|u| u != gone);
            r.amount = r.users.len() as i64;
        }
        rs.retain(|r| !r.users.is_empty());
        if rs.is_empty() {
            m.reactions = None;
        }
    }
}
