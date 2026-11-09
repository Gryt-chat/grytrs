//! The client's `hooks/mergeMessages.ts`: history and live messages as one
//! list, however they arrived. Live messages can land before the first page,
//! and appending the page after them would draw the history below them.

use crate::protocol::{iso_to_ms, Message};
use serde_json::Value;
use std::cmp::Ordering;
use std::collections::HashSet;

/// `millis`: `new Date(value).getTime()`, 0 for nothing or a date that doesn't read.
/// Strings are the server's `toISOString()` form, which is all it sends.
fn millis(v: Option<&Value>) -> f64 {
    match v {
        Some(Value::String(s)) if !s.is_empty() => iso_to_ms(s).map_or(0.0, |ms| ms as f64),
        Some(Value::Number(n)) => n.as_f64().filter(|ms| ms.abs() <= 8.64e15).unwrap_or(0.0),
        _ => 0.0,
    }
}

/// `mergeMessages`: one entry per id, a later edit winning over an earlier
/// copy, nothing in `deleted`, sorted with anything still sending last, then
/// by time, then by id.
pub fn merge_messages(held: &[Message], incoming: &[Message], deleted: &HashSet<String>, pending: &dyn Fn(&Message) -> bool) -> Vec<Message> {
    let mut out: Vec<Message> = Vec::with_capacity(held.len() + incoming.len());
    let mut at = std::collections::HashMap::<String, usize>::new();
    for m in held.iter().filter(|m| !deleted.contains(&m.message_id)) {
        match at.get(&m.message_id) {
            Some(&i) => out[i] = m.clone(),
            None => {
                at.insert(m.message_id.clone(), out.len());
                out.push(m.clone());
            }
        }
    }
    for m in incoming.iter().filter(|m| !deleted.contains(&m.message_id)) {
        match at.get(&m.message_id) {
            Some(&i) => {
                if millis(m.edited_at.as_ref()) > millis(out[i].edited_at.as_ref()) {
                    out[i] = m.clone();
                }
            }
            None => {
                at.insert(m.message_id.clone(), out.len());
                out.push(m.clone());
            }
        }
    }
    out.sort_by(|a, b| {
        pending(a)
            .cmp(&pending(b))
            .then_with(|| millis(a.created_at.as_ref()).partial_cmp(&millis(b.created_at.as_ref())).unwrap_or(Ordering::Equal))
            .then_with(|| a.message_id.cmp(&b.message_id))
    });
    out
}
