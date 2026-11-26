//! Polls: `polls/poll.ts`. What a send asks for, checked; the stored shape; the fallback text.

use serde_json::{Map, Value, json};

const QUESTION_MAX: usize = 300;
const OPTION_MAX: usize = 100;
const OPTIONS_MIN: usize = 2;
const OPTIONS_MAX: usize = 10;
const DURATION_MAX_S: f64 = 7.0 * 24.0 * 60.0 * 60.0;

/// What each refusal tells the person who hit it.
pub fn refusal(code: &str) -> String {
    match code {
        "poll_question" => format!("A poll needs a question of up to {QUESTION_MAX} characters."),
        "poll_options" => format!("A poll needs {OPTIONS_MIN} to {OPTIONS_MAX} options of up to {OPTION_MAX} characters each."),
        "poll_options_repeat" => "Two of the options are the same.".into(),
        "poll_duration" => "A poll can run for one minute up to a week, or until it's closed.".into(),
        "poll_roles" => "None of the roles picked for this poll exist any more.".into(),
        "poll_closed" => "This poll has ended.".into(),
        "poll_not_allowed" => "Your roles can't answer this poll.".into(),
        "poll_choice" => "That isn't one of the options.".into(),
        "poll_missing" => "That poll is gone.".into(),
        _ => "That poll can't be sent.".into(),
    }
}

/// `Number(v)` for what a poll field can hold. shortcut: hex and binary strings read as NaN.
pub(crate) fn js_number(v: &Value) -> f64 {
    match v {
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        Value::Bool(b) => f64::from(u8::from(*b)),
        Value::String(s) => match crate::js::trim(s) {
            "" => 0.0,
            t => t.parse::<f64>().ok().filter(|_| !t.contains(['_', 'i', 'n', 'N', 'I'])).unwrap_or(f64::NAN),
        },
        Value::Array(a) if a.is_empty() => 0.0,
        _ => f64::NAN,
    }
}

/// `parsePoll`: the stored poll, or the refusal's code.
pub fn parse(input: &Value, now_ms: i64) -> Result<Value, &'static str> {
    let field = |k: &str| input.get(k).filter(|v| !v.is_null());
    let question = input.get("question").and_then(Value::as_str).map(crate::js::trim).unwrap_or("");
    if question.is_empty() || crate::js::len(question) > QUESTION_MAX {
        return Err("poll_question");
    }
    let Some(raw) = input.get("options").and_then(Value::as_array) else { return Err("poll_options") };
    let options: Vec<&str> = raw.iter().map(|o| o.as_str().map(crate::js::trim).unwrap_or("")).filter(|o| !o.is_empty()).collect();
    if options.len() != raw.len() || !(OPTIONS_MIN..=OPTIONS_MAX).contains(&options.len()) || options.iter().any(|o| crate::js::len(o) > OPTION_MAX) {
        return Err("poll_options");
    }
    let mut lower: Vec<String> = options.iter().map(|o| o.to_lowercase()).collect();
    lower.sort();
    lower.dedup();
    if lower.len() != options.len() {
        return Err("poll_options_repeat");
    }
    let mut ends_at = Value::Null;
    if let Some(v) = field("ends_in_seconds") {
        let s = js_number(v);
        if !s.is_finite() || !(60.0..=DURATION_MAX_S).contains(&s) {
            return Err("poll_duration");
        }
        ends_at = crate::time::iso(now_ms + s.round() as i64 * 1000).into();
    }
    let mut allowed = Value::Null;
    if let Some(v) = field("allowed_roles") {
        let Some(list) = v.as_array().filter(|l| l.iter().all(|r| r.as_str().is_some_and(|s| !s.is_empty()))) else { return Err("poll_roles") };
        let mut roles: Vec<&str> = Vec::new();
        for r in list.iter().filter_map(Value::as_str) {
            if !roles.contains(&r) {
                roles.push(r);
            }
        }
        if !roles.is_empty() {
            allowed = json!(roles);
        }
    }
    Ok(json!({
        "question": question, "options": options, "multi": input.get("multi") == Some(&Value::Bool(true)),
        "anonymous": input.get("anonymous") == Some(&Value::Bool(true)), "ends_at": ends_at, "allowed_roles": allowed, "votes": Map::new(),
    }))
}

/// `pollFallbackText`: what an app without polls shows instead.
pub fn fallback_text(poll: &Value) -> String {
    format!("📊 Poll: {}\nThis version of Gryt can't show polls. Update Gryt to see it and vote.", poll["question"].as_str().unwrap_or(""))
}
