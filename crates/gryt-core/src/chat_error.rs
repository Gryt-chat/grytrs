//! The client's `chat:error` handling: `handleChatErrorEvent` in
//! `chatEventHandlers.ts`, and the `handleRateLimitError` toast it ends in.
//! The port sends nothing optimistically, so Gryt's retry queue has nothing in it.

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
const SOMETHING_WRONG: &str = "Something went wrong. Try again in a moment.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Toast {
    /// Gryt's toast id, which keeps a repeat from stacking. A rate limit has none.
    pub id: Option<String>,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Outcome {
    /// `onMuted`, with the mute's end as the server wrote it.
    pub muted: Option<Option<String>>,
    pub toast: Option<Toast>,
    /// `setIsRateLimited(true)`, and the countdown's first value in seconds.
    pub countdown: Option<f64>,
    /// `rateLimitedUntilMs` for the open channel.
    pub rate_limited_until: Option<f64>,
}

/// `recentRateLimitMessages`: a rate-limit toast isn't shown twice in two seconds.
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

/// A mute is refused for as long as it lasts, so sending again is noise.
pub fn is_muted_error(error: &Value) -> bool {
    code_is(error, "muted")
}

/// A recipient's contact setting said no.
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

/// `handleRateLimitError(error, context)`. `None` when the debounce swallows it.
pub fn rate_limit_toast(error: &Value, context: &str, recent: &mut RecentToasts, now: f64) -> Option<Toast> {
    let message = field(error, "message").filter(|m| truthy(m)).map(string);
    if code_is(error, "rate_limited") {
        if let Some(message) = &message {
            if !recent.admit(format!("{context}-{message}"), now) {
                return None;
            }
            let mut text = message.clone();
            if let Some(wait) = field(error, "retryAfterMs").filter(|v| truthy(v)).map(number).filter(|&w| w > 0.0) {
                if (wait / 1000.0).ceil() > 1.0 {
                    text += &format!(" Please wait {} seconds before trying again.", crate::js::number_to_string((wait / 1000.0).ceil()));
                } else {
                    text += " Please wait a moment before trying again.";
                }
            }
            return Some(Toast { id: None, text });
        }
    }
    if code_is(error, "contact_refused") {
        if let Some(message) = &message {
            return Some(Toast { id: Some(format!("contact-refused:{message}")), text: message.clone() });
        }
    }
    let text = message.unwrap_or_else(|| SOMETHING_WRONG.to_string());
    Some(Toast { id: Some(format!("error:{text}")), text })
}

/// `handleChatErrorEvent`, for a refusal of the open channel's sends or fetches.
pub fn handle_chat_error(error: &Value, has_active: bool, recent: &mut RecentToasts, now: f64) -> Outcome {
    // `error.error` on null throws there, before anything is done.
    if error.is_null() {
        return Outcome::default();
    }
    if is_muted_error(error) {
        let until = field(error, "expiresAt").and_then(Value::as_str).map(String::from);
        return Outcome { muted: Some(until), ..Outcome::default() };
    }
    if is_contact_refusal(error) {
        return Outcome { toast: rate_limit_toast(error, "Chat", recent, now), ..Outcome::default() };
    }
    if code_is(error, "rate_limited") {
        let retry = field(error, "retryAfterMs");
        let rate_limited_until = retry
            .and_then(Value::as_f64)
            .filter(|&ms| has_active && ms > 0.0)
            .map(|ms| now + ms);
        let wait = retry.filter(|v| truthy(v)).map(number).filter(|&w| w > 0.0);
        return Outcome {
            toast: rate_limit_toast(error, "Chat", recent, now),
            countdown: Some(wait.map_or(5.0, |w| (w / 1000.0).ceil())),
            rate_limited_until,
            ..Outcome::default()
        };
    }
    Outcome { toast: rate_limit_toast(error, "Chat", recent, now), ..Outcome::default() }
}
