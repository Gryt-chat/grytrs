//! `task.ts`: a report into a task on the board. The model drafts and does not file: nothing here
//! creates anything until `create_task` is called with a body somebody has seen.

use std::time::Duration;

use gryt_core::http;

use crate::http::{HttpError, State, obj};
use crate::json::{self, JsStr, Obj, Value};
use crate::models::Purpose;
use crate::notify::text;

const SYSTEM: &str = include_str!("task_system.txt");

fn schema() -> Value {
    json::parse(&json::u(include_str!("task_schema.json"))).unwrap_or(Value::Null)
}

fn or(r: &Obj, key: &str, fallback: &str) -> JsStr {
    text(r, key).unwrap_or_else(|| json::u(fallback))
}

fn describe(r: &Obj) -> JsStr {
    let sp = json::u(" ");
    let platform = [json::u("platform: "), or(r, "platform", "?"), sp.clone(), or(r, "os_version", "")].concat();
    let mut lines = vec![
        [json::u("report id: "), or(r, "id", "")].concat(),
        [json::u("type: "), or(r, "type", "")].concat(),
        [json::u("app: "), or(r, "app_id", ""), sp, or(r, "app_version", "?")].concat(),
        json::trim(&platform).to_vec(),
    ];
    if let Some(v) = text(r, "triage_verdict").filter(|v| !v.is_empty()) {
        lines.push([json::u("earlier pass: "), v, json::u(", priority "), or(r, "triage_priority", "?"), json::u(", area "), or(r, "triage_area", "?")].concat());
    }
    if let Some(s) = text(r, "triage_summary").filter(|s| !s.is_empty()) {
        lines.push([json::u("its summary: "), s].concat());
    }
    lines.extend([Vec::new(), json::u("---BEGIN REPORT---"), or(r, "message", ""), json::u("---END REPORT---")]);
    lines.join(&[10u16][..])
}

pub(crate) fn js_string(v: Option<&Value>) -> JsStr {
    match v {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Str(s)) => s.clone(),
        Some(Value::Num(n)) => json::u(&json::number(*n)),
        Some(Value::Bool(b)) => json::u(&b.to_string()),
        Some(Value::Obj(_)) => json::u("[object Object]"),
        Some(Value::Arr(a)) => a.iter().map(|e| if matches!(e, Value::Null) { Vec::new() } else { js_string(Some(e)) }).collect::<Vec<_>>().join(&[b',' as u16][..]),
    }
}

fn cut(mut s: JsStr, max: usize) -> JsStr {
    s.truncate(max);
    s
}

fn bad_draft(message: &str) -> HttpError {
    HttpError::new(502, "bad_draft", message)
}

/// Ask the model for a task. Nothing is created.
pub async fn draft(st: &State, report: &Obj) -> Result<Value, HttpError> {
    let said = match st.model.classify(SYSTEM, &describe(report), &schema(), Purpose::Draft).await {
        Ok(t) => t,
        Err(e) if e.timeout => {
            eprintln!("[task] Drafting failed {}", e.message);
            return Err(HttpError::new(504, "draft_timeout", "The model did not finish a draft in time. It may be loading or busy, so try again in a minute."));
        }
        Err(e) => {
            eprintln!("[task] Drafting failed {}", e.message);
            let detail: Vec<u16> = e.message.encode_utf16().take(200).collect();
            let message = json::utf8(json::trim(&json::u(&format!("The model could not draft a task. {}", String::from_utf16_lossy(&detail)))));
            return Err(HttpError::new(502, "draft_failed", &message));
        }
    };
    if json::trim(&said).is_empty() {
        return Err(HttpError::new(502, "no_draft", "The model said nothing"));
    }
    let Some(parsed) = json::parse(&said) else { return Err(bad_draft("The model's answer was not JSON")) };
    let field = |k: &str| -> Result<JsStr, HttpError> {
        match &parsed {
            Value::Null => Err(HttpError::internal()),
            Value::Obj(o) => Ok(json::trim(&js_string(o.get(k))).to_vec()),
            _ => Ok(Vec::new()),
        }
    };
    let (title, description) = (field("title")?, field("description")?);
    if title.is_empty() || description.is_empty() {
        return Err(bad_draft("The model left the task empty"));
    }
    Ok(obj(&[("title", Value::Str(cut(title, 250))), ("description", Value::Str(cut(description, 8000)))]))
}

/// File a task, and say where the report came from: a task nobody can trace back is one somebody rewrites.
pub async fn create(st: &State, report: &Obj, title: &JsStr, description: &JsStr) -> Result<(Value, String), HttpError> {
    let cfg = &st.cfg;
    let (Some(url), Some(token)) = (&cfg.vikunja.url, &cfg.vikunja.token) else {
        return Err(HttpError::new(503, "no_board", "No board is configured for this service"));
    };
    let origin = match text(report, "app_id").filter(|a| !a.is_empty()) {
        Some(a) => [json::u("the "), a, json::u(" app")].concat(),
        None => json::u("the app"),
    };
    let id = text(report, "id").unwrap_or_default();
    let mut body = [description.clone(), json::u("\n\nFrom report "), id.clone(), json::u(", sent from "), origin].concat();
    if let Some(public) = &cfg.public_url {
        body.extend([json::u(" — "), json::u(public), json::u("/admin/reports/"), id].concat());
    }
    body.extend(json::u("."));
    let payload = json::stringify(&obj(&[("title", Value::Str(title.clone())), ("description", Value::Str(body))]));
    let endpoint = format!("{url}/api/v1/projects/{}/tasks", cfg.vikunja.project_id);
    let body = http::Body::json(payload.as_bytes());
    let res = tokio::time::timeout(Duration::from_secs(300), http::send("PUT", &endpoint, 1 << 20, Some(token), Some(&body)))
        .await.map_err(|_| HttpError::internal())?.map_err(|_| HttpError::internal())?;
    if !(200..300).contains(&res.status) {
        let text = String::from_utf8_lossy(&res.body);
        let head: Vec<u16> = text.encode_utf16().take(300).collect();
        eprintln!("[task] Vikunja refused {}: {}", res.status, String::from_utf16_lossy(&head));
        return Err(HttpError::new(502, "board_refused", "The board would not take that task"));
    }
    let created = json::parse(&json::u(&String::from_utf8_lossy(&res.body))).ok_or_else(HttpError::internal)?;
    let id = match &created {
        Value::Null => return Err(HttpError::internal()),
        Value::Obj(o) => o.get("id"),
        _ => None,
    };
    let Some(&Value::Num(task_id)) = id else {
        return Err(HttpError::new(502, "board_refused", "The board did not say what it created"));
    };
    Ok((Value::Num(task_id), format!("{url}/tasks/{}", json::number(task_id))))
}
