use crate::lang::{Msg, msg};
use crate::trf;
use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyBookEntry {
    pub day: String,
    pub thumb: String,
    pub how: String,
}

pub const TITLE: Msg = msg("Your account has a new key");
pub const CHANGE_PASSWORD: Msg = msg("Change password");
pub const I_RESET_IT: Msg = msg("I reset it");

pub fn body(date: &str) -> String {
    trf!("On {date} your account got a key none of your devices made. If you didn\u{2019}t reset your account, change your password.", date)
}

pub fn key_book_id(e: &KeyBookEntry) -> String {
    format!("{}:{}:{}", e.day, e.thumb, e.how)
}

pub fn foreign_key_day(book: &[KeyBookEntry], mine: &str, seen: Option<&HashSet<String>>) -> Option<String> {
    let seen = seen?;
    book.iter()
        .find(|e| !seen.contains(&key_book_id(e)) && e.thumb != mine && matches!(e.how.as_str(), "first" | "added" | "reset"))
        .map(|e| e.day.clone())
}

pub fn book_url(identity_service: &str, sub: &str) -> String {
    format!("{}/api/v1/account-key/book/{}", identity_service.trim_end_matches('/'), crate::invites::encode_uri_component(sub))
}

pub fn read_book(body: &[u8]) -> Option<Vec<KeyBookEntry>> {
    let body: Value = serde_json::from_slice(body).ok()?;
    serde_json::from_value(body.get("book").filter(|b| b.is_array())?.clone()).ok()
}

pub fn seen_key(sub: &str) -> String {
    format!("gryt:key-book-seen:{sub}")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Look {
    pub store: String,
    pub day: Option<String>,
}

pub fn look(book: &[KeyBookEntry], mine: &str, stored: Option<&str>) -> Option<Look> {
    let seen: Option<HashSet<String>> = match stored.filter(|s| !s.is_empty()) {
        None => None,
        Some(raw) => Some(match serde_json::from_str::<Value>(raw).ok()? {
            Value::Null => HashSet::new(),
            Value::Array(ids) => ids.into_iter().filter_map(|v| v.as_str().map(String::from)).collect(),
            Value::String(s) => s.chars().map(String::from).collect(),
            _ => return None,
        }),
    };
    let ids: Vec<String> = book.iter().map(key_book_id).collect();
    Some(Look { store: serde_json::to_string(&ids).expect("ids serialise"), day: foreign_key_day(book, mine, seen.as_ref()) })
}

// GRYT-2513: UTC midnight, so west of UTC the dialog shows the day before, as in the web client.
pub fn day_ms(day: &str) -> Option<i64> {
    let valid = day.len() == 10 && day.bytes().enumerate().all(|(i, b)| if i == 4 || i == 7 { b == b'-' } else { b.is_ascii_digit() });
    valid.then(|| crate::protocol::iso_to_ms(&format!("{day}T00:00:00.000Z"))).flatten()
}
