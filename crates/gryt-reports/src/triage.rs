//! `triage.ts`: a model sorts each new report, and the one place its answer takes an action is
//! the auto-ban of whoever keeps sending noise.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use rand_core::{OsRng, RngCore};
use rusqlite::types::Value as Sql;

use crate::http::State;
use crate::json::{self, JsStr, Obj, Value};
use crate::models::Purpose;
use crate::notify::text;
use crate::{db, time};

const SYSTEM: &str = include_str!("triage_system.txt");

pub fn schema() -> Value {
    json::parse(&json::u(include_str!("triage_schema.json"))).unwrap_or(Value::Null)
}

fn cat(parts: &[&[u16]]) -> JsStr {
    parts.concat()
}

fn lines(parts: Vec<JsStr>) -> JsStr {
    parts.into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(&[10u16][..])
}

fn or(r: &Obj, key: &str, fallback: &str) -> JsStr {
    text(r, key).unwrap_or_else(|| json::u(fallback))
}

fn describe(r: &Obj) -> JsStr {
    let payload = text(r, "payload").and_then(|p| json::parse(&p)).unwrap_or(Value::Obj(Obj::default()));
    let mut diag = json::u(&json::stringify_pretty(&payload, 2));
    diag.truncate(20_000);
    let mut app = cat(&[&json::u("app: "), &or(r, "app_id", ""), &json::u(" "), &or(r, "app_version", "?")]);
    if let Some(b) = text(r, "app_build").filter(|b| !b.is_empty()) {
        app = cat(&[&app, &json::u(" (build "), &b, &json::u(")")]);
    }
    if let Some(c) = text(r, "app_channel").filter(|c| !c.is_empty()) {
        app = cat(&[&app, &json::u(" on the "), &c, &json::u(" channel")]);
    }
    let device = cat(&[&json::u("device: "), &or(r, "platform", "?"), &json::u(" "), &or(r, "os_version", ""), &json::u(" "), &or(r, "device_model", "")]);
    let title = text(r, "title").filter(|t| !t.is_empty()).map(|t| cat(&[&json::u("Title: "), &t])).unwrap_or_default();
    lines(vec![
        cat(&[&json::u("id: "), &or(r, "id", "")]),
        cat(&[&json::u("type: "), &or(r, "type", "")]),
        app,
        json::trim(&device).to_vec(),
        json::u("---BEGIN REPORT---"),
        title,
        or(r, "message", ""),
        json::u("---END REPORT---"),
        json::u("Diagnostics the app sent:"),
        diag,
    ])
}

fn duplicate_context(rows: &[Obj], exclude: &[u16]) -> JsStr {
    let others: Vec<JsStr> = rows
        .iter()
        .filter(|r| text(r, "id").as_deref() != Some(exclude))
        .map(|r| cat(&[&json::u("- "), &or(r, "id", ""), &json::u(" ["), &or(r, "type", ""), &json::u("/"), &or(r, "triage_area", "?"), &json::u("] "), &or(r, "triage_summary", "null")]))
        .collect();
    if others.is_empty() {
        return Vec::new();
    }
    cat(&[&json::u("\n\nReports already in the inbox, most recent first:\n"), &others.join(&[10u16][..])])
}

/// What the model said, as JS values: `None` is `undefined`.
pub struct Triaged {
    verdict: Option<Value>,
    priority: Option<Value>,
    summary: Option<Value>,
    area: Option<Value>,
    duplicate_of: Value,
    reasoning: Option<Value>,
    model: String,
}

/// One report through the model, with no database.
async fn classify(st: &State, report: &Obj, recent: &[Obj]) -> Result<Triaged, String> {
    let id = text(report, "id").unwrap_or_default();
    let prompt = cat(&[&describe(report), &duplicate_context(recent, &id)]);
    let said = st.model.classify(SYSTEM, &prompt, &schema(), Purpose::Triage).await.map_err(|e| e.message)?;
    if json::trim(&said).is_empty() {
        return Err("The model said nothing".into());
    }
    let parsed = json::parse(&said).ok_or("Unexpected token in JSON")?;
    let get = |k: &str| -> Result<Option<Value>, String> {
        match &parsed {
            Value::Null => Err(format!("Cannot read properties of null (reading '{k}')")),
            Value::Obj(o) => Ok(o.get(k).cloned()),
            _ => Ok(None),
        }
    };
    let (verdict, priority, summary, area) = (get("verdict")?, get("priority")?, get("summary")?, get("area")?);
    // A nullable type in a JSON schema is not something every local runtime converts to a grammar, and the ones that struggle answer with an empty string.
    let duplicate_of = match get("duplicate_of")?.as_ref() {
        None | Some(Value::Null) => Value::Null,
        Some(Value::Str(s)) if json::trim(s).is_empty() => Value::Null,
        Some(Value::Str(s)) => Value::Str(s.clone()),
        Some(_) => return Err("parsed.duplicate_of?.trim is not a function".into()),
    };
    Ok(Triaged { verdict, priority, summary, area, duplicate_of, reasoning: get("reasoning")?, model: st.model.name.clone() })
}

/// What node:sqlite does with a JS value as a bound parameter.
fn bind(v: &Option<Value>, n: usize) -> Result<Sql, String> {
    match v {
        Some(Value::Str(s)) => Ok(Sql::Text(json::utf8(s))),
        Some(Value::Num(x)) => Ok(Sql::Real(*x)),
        Some(Value::Bool(b)) => Ok(Sql::Integer(i64::from(*b))),
        Some(Value::Null) => Ok(Sql::Null),
        _ => Err(format!("Provided value cannot be bound to SQLite parameter {n}.")),
    }
}

fn utf16_slice(s: &str, max: usize) -> String {
    json::utf8(&json::u(s)[..json::u(s).len().min(max)])
}

async fn triage_one(st: &Arc<State>, report: Obj) {
    let id = json::utf8(&text(&report, "id").unwrap_or_default());
    let cfg = &st.cfg;
    let recent = {
        let db = st.db.lock().unwrap_or_else(|e| e.into_inner());
        db::recent_summaries(&db, cfg.triage.duplicate_window).unwrap_or_default()
    };
    let result = match classify(st, &report, &recent).await {
        Ok(r) => r.save(st, &id),
        Err(e) => Err(e),
    };
    match result {
        Ok(updated) => {
            let mut merged = report;
            for (k, v) in updated {
                merged.set(json::u(k), v);
            }
            auto_ban(st, &merged);
            if cfg.notify_on == "triage" {
                let st = st.clone();
                tokio::spawn(async move { crate::notify::notify(&st, &merged).await });
            }
        }
        Err(message) => {
            let message = utf16_slice(&message, 500);
            eprintln!("[triage] {id} failed: {message}");
            let db = st.db.lock().unwrap_or_else(|e| e.into_inner());
            let _ = db::fail_triage(&db, &id, &message, cfg.triage.max_attempts);
        }
    }
}

impl Triaged {
    /// `saveTriage`, and the row fields the notification is built from.
    fn save(self, st: &State, id: &str) -> Result<Vec<(&'static str, Value)>, String> {
        let args = [
            bind(&self.verdict, 1)?,
            bind(&self.priority, 2)?,
            bind(&self.summary, 3)?,
            bind(&self.area, 4)?,
            bind(&Some(self.duplicate_of.clone()), 5)?,
            bind(&self.reasoning, 6)?,
            Sql::Text(self.model.clone()),
            Sql::Text(time::iso_now()),
            Sql::Text(id.to_string()),
        ];
        let db = st.db.lock().unwrap_or_else(|e| e.into_inner());
        db::save_triage(&db, &args).map_err(|e| e.to_string())?;
        let or_null = |v: Option<Value>| v.unwrap_or(Value::Null);
        eprintln!("[triage] {id} → {}/{} ({})", log(&self.verdict), log(&self.priority), log(&self.area));
        Ok(vec![
            ("triage_status", json::s("done")),
            ("triage_verdict", or_null(self.verdict)),
            ("triage_priority", or_null(self.priority)),
            ("triage_summary", or_null(self.summary)),
            ("triage_area", or_null(self.area)),
            ("triage_duplicate_of", self.duplicate_of),
            ("triage_reasoning", or_null(self.reasoning)),
            ("triage_model", json::s(&self.model)),
        ])
    }
}

fn log(v: &Option<Value>) -> String {
    match v {
        Some(Value::Str(s)) => json::utf8(s),
        Some(Value::Num(n)) => json::number(*n),
        _ => "undefined".into(),
    }
}

fn base36(mut n: u64) -> String {
    let mut out = Vec::new();
    while n > 0 {
        out.push(b"0123456789abcdefghijklmnopqrstuvwxyz"[(n % 36) as usize]);
        n /= 36;
    }
    if out.is_empty() {
        out.push(b'0');
    }
    out.reverse();
    String::from_utf8_lossy(&out).into_owned()
}

/// Whether this report's sender has earned a ban. Only `noise` counts, and the ban expires.
fn auto_ban(st: &State, report: &Obj) {
    let c = &st.cfg.auto_ban;
    if c.threshold <= 0 || report.get("triage_verdict") != Some(&json::s("noise")) {
        return;
    }
    let field = |k: &str| text(report, k).filter(|s| !s.is_empty()).map(|s| json::utf8(&s));
    let Some((kind, value)) = field("identity_subject").map(|v| ("subject", v)).or_else(|| field("ip").map(|v| ("ip", v))) else { return };
    let now = time::now_ms();
    let now_iso = time::iso(now);
    let db = st.db.lock().unwrap_or_else(|e| e.into_inner());
    // Already banned, so leave the existing one alone rather than stacking a fresh expiry on it.
    if matches!(db::find_ban(&db, kind, &value, &now_iso), Ok(Some(_))) {
        return;
    }
    let since = time::iso(now - c.window_hours * 3_600_000);
    let Ok(count) = db::count_noise_from(&db, kind, &value, &since) else { return };
    if count < c.threshold {
        return;
    }
    let ids = db::noise_report_ids(&db, kind, &value, &since, c.threshold).unwrap_or_default();
    let mut rnd = [0u8; 3];
    OsRng.fill_bytes(&mut rnd);
    let id = format!("ban_{}{}", base36(now as u64), rnd.iter().map(|b| format!("{b:02x}")).collect::<String>());
    let reason = format!("auto: {count} noise reports in {}h ({})", c.window_hours, ids.join(", "));
    let args = [Sql::Text(id), Sql::Text(kind.into()), Sql::Text(value), Sql::Text(reason.clone()), Sql::Text(now_iso), Sql::Text(time::iso(now + c.days * 86_400_000))];
    if db::add_ban(&db, &args).is_ok() {
        eprintln!("[triage] Auto-banned {kind} — {reason}");
    }
}

/// Run one pass over whatever is pending. Safe to call while one is running.
pub async fn tick(st: Arc<State>) {
    if !st.cfg.triage.enabled || st.triaging.swap(true, Ordering::SeqCst) {
        return;
    }
    let batch = {
        let db = st.db.lock().unwrap_or_else(|e| e.into_inner());
        db::pending_triage(&db, st.cfg.triage.batch, st.cfg.triage.max_attempts)
    };
    match batch {
        Ok(batch) => {
            for report in batch {
                triage_one(&st, report).await;
            }
        }
        Err(e) => eprintln!("[triage] Pass failed {e}"),
    }
    st.triaging.store(false, Ordering::SeqCst);
}

pub fn start(st: &Arc<State>) {
    if !st.cfg.triage.enabled {
        eprintln!("[triage] Disabled. Reports will sit unsorted in the inbox.");
        return;
    }
    eprintln!("[triage] On, using {}", st.model.name);
    let st = st.clone();
    tokio::spawn(async move {
        let mut every = tokio::time::interval(Duration::from_millis(st.cfg.triage.poll_ms as u64));
        loop {
            every.tick().await;
            tick(st.clone()).await;
        }
    });
}
