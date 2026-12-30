use crate::trn;
use crate::lang::{Msg, msg, tr};
use std::collections::HashMap;

use serde_json::Value;

use crate::js::{number, string, truthy};

const NON_RETRYABLE_ERRORS: [&str; 5] = [
    "Invalid payload",
    "Identity verification failed",
    "Message is empty",
    "User not found",
    "You must be connected",
];

const RATE_LIMIT_DEBOUNCE_MS: f64 = 2_000.0;
const SOMETHING_WRONG: Msg = msg("Something went wrong. Try again in a moment.");

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Toast {
    pub id: Option<String>,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Outcome {
    pub muted: Option<Option<String>>,
    pub toast: Option<Toast>,
    pub countdown: Option<f64>,
    pub rate_limited_until: Option<f64>,
}

#[derive(Debug, Clone, Default)]
pub struct RecentToasts {
    shown: HashMap<String, f64>,
}

impl RecentToasts {
    fn admit(&mut self, key: String, now: f64) -> bool {
        self.shown.retain(|_, at| *at + RATE_LIMIT_DEBOUNCE_MS > now);
        if self.shown.contains_key(&key) {
            return false;
        }
        self.shown.insert(key, now);
        true
    }
}

fn field<'a>(error: &'a Value, key: &str) -> Option<&'a Value> {
    error.as_object()?.get(key)
}

fn code_is(error: &Value, code: &str) -> bool {
    field(error, "error").and_then(Value::as_str) == Some(code)
}

pub fn is_muted_error(error: &Value) -> bool {
    code_is(error, "muted")
}

pub fn is_contact_refusal(error: &Value) -> bool {
    code_is(error, "contact_refused") && field(error, "message").is_some_and(Value::is_string)
}

pub fn is_non_retryable_error(error: &Value) -> bool {
    if is_muted_error(error) || is_contact_refusal(error) {
        return true;
    }
    let text = match error {
        Value::String(s) => s.clone(),
        _ => [field(error, "message"), field(error, "error")]
            .into_iter()
            .flatten()
            .find(|v| truthy(v))
            .map(string)
            .unwrap_or_default(),
    };
    NON_RETRYABLE_ERRORS.iter().any(|e| text.contains(e))
}

pub fn rate_limit_toast(error: &Value, context: &str, recent: &mut RecentToasts, now: f64) -> Option<Toast> {
    let message = field(error, "message").filter(|m| truthy(m)).map(string);
    if code_is(error, "rate_limited") {
        if let Some(message) = &message {
            if !recent.admit(format!("{context}-{message}"), now) {
                return None;
            }
            let mut text = crate::lang::server(message);
            if let Some(wait) = field(error, "retryAfterMs").filter(|v| truthy(v)).map(number).filter(|&w| w > 0.0) {
                if (wait / 1000.0).ceil() > 1.0 {
                    text = format!("{text} {}", trn!((wait / 1000.0).ceil(), "Please wait {count} second before trying again.", "Please wait {count} seconds before trying again."));
                } else {
                    text = format!("{text} {}", tr("Please wait a moment before trying again."));
                }
            }
            return Some(Toast { id: None, text });
        }
    }
    if code_is(error, "contact_refused") {
        if let Some(message) = &message {
            return Some(Toast { id: Some(format!("contact-refused:{message}")), text: crate::lang::server(message) });
        }
    }
    let text = message.map_or_else(|| tr(SOMETHING_WRONG).to_string(), |m| crate::lang::server(&m));
    Some(Toast { id: Some(format!("error:{text}")), text })
}

pub fn handle_chat_error(error: &Value, has_active: bool, recent: &mut RecentToasts, now: f64) -> Outcome {
    if error.is_null() {
        return Outcome::default();
    }
    if is_muted_error(error) {
        let until = field(error, "expiresAt").and_then(Value::as_str).map(String::from);
        return Outcome { muted: Some(until), ..Outcome::default() };
    }
    if is_contact_refusal(error) {
        return Outcome { toast: rate_limit_toast(error, tr("Chat"), recent, now), ..Outcome::default() };
    }
    if code_is(error, "rate_limited") {
        let retry = field(error, "retryAfterMs");
        let rate_limited_until = retry
            .and_then(Value::as_f64)
            .filter(|&ms| has_active && ms > 0.0)
            .map(|ms| now + ms);
        let wait = retry.filter(|v| truthy(v)).map(number).filter(|&w| w > 0.0);
        return Outcome {
            toast: rate_limit_toast(error, tr("Chat"), recent, now),
            countdown: Some(wait.map_or(5.0, |w| (w / 1000.0).ceil())),
            rate_limited_until,
            ..Outcome::default()
        };
    }
    Outcome { toast: rate_limit_toast(error, tr("Chat"), recent, now), ..Outcome::default() }
}
