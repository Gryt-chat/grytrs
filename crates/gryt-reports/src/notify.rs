//! `notify.ts`: a new report to Discord and to Gryt, so the inbox gets opened.

use std::sync::Arc;
use std::time::Duration;

use gryt_core::http;

use crate::http::{State, obj};
use crate::json::{self, JsStr, Obj, Value};
use crate::{db, time};

/// A column as JS prints it in a template literal: `null` is the caller's to handle.
pub fn text(r: &Obj, key: &str) -> Option<JsStr> {
    match r.get(key)? {
        Value::Str(s) => Some(s.clone()),
        Value::Num(n) => Some(json::u(&json::number(*n))),
        _ => None,
    }
}

fn truthy(r: &Obj, key: &str) -> Option<JsStr> {
    text(r, key).filter(|s| !s.is_empty())
}

fn cat(parts: &[&[u16]]) -> JsStr {
    parts.concat()
}

fn slice(mut s: JsStr, max: usize) -> JsStr {
    s.truncate(max);
    s
}

fn field(name: &str, value: JsStr, inline: bool) -> Value {
    obj(&[("name", json::s(name)), ("value", Value::Str(value)), ("inline", Value::Bool(inline))])
}

fn card(public_url: Option<&str>, r: &Obj) -> Obj {
    let id = text(r, "id").unwrap_or_default();
    let link = public_url.map(|u| Value::Str(cat(&[&json::u(u), &json::u("/admin/reports/"), &id])));
    let priority = text(r, "triage_priority").unwrap_or_else(|| json::u("unsorted"));
    let verdict = text(r, "triage_verdict").unwrap_or_else(|| json::u("not triaged yet"));
    let sp = json::u(" ");

    let device = [truthy(r, "platform"), truthy(r, "os_version"), truthy(r, "device_model")].into_iter().flatten().collect::<Vec<_>>().join(&sp[..]);
    let mut fields = vec![
        field("App", cat(&[&text(r, "app_id").unwrap_or_default(), &sp, &text(r, "app_version").unwrap_or_else(|| json::u("?"))]), true),
        field("Device", if device.is_empty() { json::u("unknown") } else { device }, true),
        field("Triage", cat(&[&verdict, &json::u(" · "), &priority]), true),
    ];
    if let Some(area) = truthy(r, "triage_area") {
        fields.push(field("Area", area, true));
    }
    if let Some(dup) = truthy(r, "triage_duplicate_of") {
        fields.push(field("Looks like", dup, true));
    }

    let bug = r.get("type") == Some(&json::s("bug"));
    let subject = text(r, "triage_summary").or_else(|| text(r, "title")).unwrap_or_else(|| id.clone());
    let title = slice(cat(&[&json::u(if bug { "Bug: " } else { "Feedback: " }), &subject]), 250);
    let mut c = Obj::default();
    for (k, v) in [
        ("title", Value::Str(title)),
        ("description", Value::Str(slice(text(r, "message").unwrap_or_default(), 1500))),
        ("url", link.unwrap_or(Value::Null)),
        ("color", Value::Num(if bug { 0xd9534f } else { 0x4f8ad9 } as f64)),
        ("fields", Value::Arr(fields)),
        ("footer", obj(&[("text", Value::Str(id))])),
        ("timestamp", Value::Str(text(r, "received_at").unwrap_or_default())),
    ] {
        c.set(json::u(k), v);
    }
    c
}

fn blank(v: Option<&Value>) -> bool {
    match v {
        Some(Value::Str(s)) => json::trim(s).is_empty(),
        _ => true,
    }
}

/// Gryt refuses a null or blank value where Discord lets it through, so those are left out.
fn gryt_message(c: &Obj) -> Value {
    let mut out = Obj::default();
    out.set(json::u("title"), c.get("title").cloned().unwrap_or(Value::Null));
    for k in ["description", "url"] {
        if !blank(c.get(k)) {
            out.set(json::u(k), c.get(k).cloned().unwrap_or(Value::Null));
        }
    }
    out.set(json::u("color"), c.get("color").cloned().unwrap_or(Value::Null));
    let fields = match c.get("fields") {
        Some(Value::Arr(a)) => a.iter().filter(|f| matches!(f, Value::Obj(o) if !blank(o.get("name")) && !blank(o.get("value")))).cloned().collect(),
        _ => Vec::new(),
    };
    out.set(json::u("fields"), Value::Arr(fields));
    out.set(json::u("footer"), c.get("footer").cloned().unwrap_or(Value::Null));
    out.set(json::u("timestamp"), c.get("timestamp").cloned().unwrap_or(Value::Null));
    obj(&[("display_name", json::s("Gryt reports")), ("cards", Value::Arr(vec![Value::Obj(out)]))])
}

async fn send(name: &str, url: &str, body: &Value, id: &str) -> bool {
    let bytes = json::stringify(body);
    let sent = tokio::time::timeout(Duration::from_secs(15), http::send("POST", url, 1 << 20, None, Some(&http::Body::json(bytes.as_bytes())))).await;
    match sent {
        Ok(Ok(res)) if (200..300).contains(&res.status) => true,
        Ok(Ok(res)) => {
            eprintln!("[notify] {name} replied {} for {id}", res.status);
            false
        }
        _ => {
            eprintln!("[notify] Could not reach {name} for {id}");
            false
        }
    }
}

/// Post a new report to Discord and to Gryt. Both are optional.
pub async fn notify(st: &Arc<State>, report: &Obj) {
    let cfg = &st.cfg;
    if cfg.discord_webhook_url.is_none() && cfg.gryt_webhook_url.is_none() || cfg.notify_on == "never" || truthy(report, "notified_at").is_some() {
        return;
    }
    let c = card(cfg.public_url.as_deref(), report);
    let id = json::utf8(&text(report, "id").unwrap_or_default());
    let discord = async {
        match &cfg.discord_webhook_url {
            Some(url) => send("Discord", url, &obj(&[("username", json::s("Gryt reports")), ("embeds", Value::Arr(vec![Value::Obj(c.clone())]))]), &id).await,
            None => false,
        }
    };
    let gryt = async {
        match &cfg.gryt_webhook_url {
            Some(url) => send("Gryt", url, &gryt_message(&c), &id).await,
            None => false,
        }
    };
    let (d, g) = tokio::join!(discord, gryt);
    if d || g {
        let db = st.db.lock().unwrap_or_else(|e| e.into_inner());
        let _ = db::set_notified(&db, &id, &time::iso_now());
    }
}
