//! The plain HTML pages of `admin.ts`: the inbox, one report and the people list. Built from the
//! TS templates with the same whitespace, since the check is the bytes.

use crate::admin::{Actor, esc, truthy};
use crate::http::HttpError;
use crate::json::{self, Obj, Value};

pub const PAGE_SIZE: i64 = 50;
const STATUSES: [&str; 5] = ["new", "open", "resolved", "wont_do", "duplicate"];
const STYLE: &str = r####"
  :root { color-scheme: light dark; }
  body { font: 15px/1.5 ui-sans-serif, system-ui, sans-serif; margin: 0 auto; max-width: 60rem; padding: 2rem 1rem 6rem; }
  a { color: inherit; }
  h1 { font-size: 1.4rem; margin: 0 0 .25rem; }
  .muted { opacity: .6; }
  .who { font-size: .8rem; margin: 0 0 1rem; }
  .filters { display: flex; flex-wrap: wrap; gap: .5rem; margin: 1rem 0; }
  .filters a { border: 1px solid currentColor; border-radius: 999px; font-size: .8rem; opacity: .7; padding: .15rem .7rem; text-decoration: none; }
  ul.reports { list-style: none; margin: 0; padding: 0; }
  ul.reports li { border-top: 1px solid rgba(128,128,128,.3); padding: .8rem 0; }
  ul.reports a { display: block; text-decoration: none; }
  .row { display: flex; gap: .5rem; align-items: baseline; flex-wrap: wrap; }
  .tag { border-radius: .3rem; font-size: .72rem; padding: .1rem .45rem; background: rgba(128,128,128,.18); }
  .tag.bug { background: rgba(217,83,79,.22); }
  .tag.high { background: rgba(217,83,79,.3); }
  .tag.noise { opacity: .55; }
  .unread { font-weight: 600; }
  pre { background: rgba(128,128,128,.12); border-radius: .4rem; overflow-x: auto; padding: .8rem; white-space: pre-wrap; word-break: break-word; }
  table { border-collapse: collapse; width: 100%; }
  td, th { border-bottom: 1px solid rgba(128,128,128,.25); padding: .3rem .5rem; text-align: left; vertical-align: top; }
  form { display: inline; }
  button { font: inherit; padding: .3rem .8rem; }
  form.decide { display: flex; flex-wrap: wrap; gap: .4rem; margin: 1rem 0; }
  form.decide input { flex: 1 1 16rem; font: inherit; padding: .3rem .5rem; }
"####;

/// `String(value ?? "")`, as `esc` is handed it.
fn txt(v: Option<&Value>) -> String {
    match v {
        Some(Value::Str(s)) => json::utf8(s),
        Some(Value::Num(n)) => json::number(*n),
        Some(Value::Bool(b)) => b.to_string(),
        _ => String::new(),
    }
}

/// `${value}` in a template literal.
fn interp(v: Option<&Value>) -> String {
    match v {
        None => "undefined".into(),
        Some(Value::Null) => "null".into(),
        v => txt(v),
    }
}

fn get<'a>(o: &'a Obj, k: &str) -> Option<&'a Value> {
    o.get(k)
}

/// `a ?? b`: absent and null both fall through.
fn nn<'a>(o: &'a Obj, k: &str) -> Option<&'a Value> {
    o.get(k).filter(|v| **v != Value::Null)
}

fn on(o: &Obj, k: &str) -> bool {
    truthy(o.get(k))
}

fn status_label(s: &str) -> String {
    if s == "wont_do" { "won't do".into() } else { s.into() }
}

fn whoami(actor: &Actor) -> String {
    match actor {
        Actor::Token => r#"<p class="muted who">signed in with the admin token</p>"#.into(),
        Actor::Person(name) => format!(r#"<p class="muted who">{} · <a href="/admin/people">people</a> · <a href="/admin/logout">sign out</a></p>"#, esc(name)),
    }
}

fn page(title: &str, body: &str) -> String {
    format!(r####"<!doctype html>
<html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="robots" content="noindex, nofollow">
<title>{}</title><style>{}</style></head>
<body>{}</body></html>"####, esc(title), STYLE, body)
}

/// `[platform, os_version, device_model].filter(Boolean).join(" ")`.
fn device(o: &Obj) -> String {
    ["platform", "os_version", "device_model"].iter().filter(|k| on(o, k)).map(|k| txt(o.get(k))).collect::<Vec<_>>().join(" ")
}

/// `new Date(received_at).toISOString().replace("T", " ").slice(0, 16)`; anything but a stored ISO time throws.
fn when(at: &str) -> Result<String, HttpError> {
    let b = at.as_bytes();
    let shape = b.len() == 24 && b[10] == b'T' && b[23] == b'Z' && b[..10].iter().chain(&b[11..23]).all(|c| c.is_ascii_digit() || matches!(c, b'-' | b':' | b'.'));
    if !shape {
        return Err(HttpError::internal());
    }
    Ok(format!("{} {}", &at[..10], &at[11..16]))
}

/// `pageLink`: the request's path with its query re-serialised and `page` set.
fn page_link(path: &str, q: &[(String, String)], page: f64) -> String {
    let mut pairs = q.to_vec();
    crate::oidc::set_pair(&mut pairs, "page", &json::number(page));
    format!("{path}?{}", url::form_urlencoded::Serializer::new(String::new()).extend_pairs(pairs).finish())
}

/// `listPage`.
pub fn list(rows: &[Obj], total: i64, path: &str, q: &[(String, String)], offset: f64, actor: &Actor, base: &str, stats: &[(&'static str, Value)]) -> Result<String, HttpError> {
    let n = |k: &str| stats.iter().find(|(n, _)| *n == k).map(|(_, v)| interp(Some(v))).unwrap_or_default();
    let links: String = [
        ("Open", ""), ("Unread", "unread=1"), ("Bugs", "type=bug"), ("Feedback", "type=feedback"), ("Actionable", "verdict=actionable"), ("Needs info", "verdict=needs_info"),
        ("Noise", "verdict=noise"), ("Untriaged", "triage=pending"), ("Resolved", "status=resolved"), ("Won't do", "status=wont_do"), ("Closed", "shelf=closed"), ("Everything", "shelf=all"),
    ]
    .iter()
    .map(|(label, query)| format!(r#"<a href="{base}{}">{}</a>"#, if query.is_empty() { String::new() } else { format!("?{query}") }, esc(label)))
    .collect();

    let items = if rows.is_empty() {
        r#"<li class="muted">Nothing here.</li>"#.to_string()
    } else {
        let mut out = Vec::new();
        for r in rows {
            let when = when(&txt(get(r, "received_at")))?;
            let status = txt(get(r, "status"));
            let tags = [
                format!(r#"<span class="tag {}">{}</span>"#, txt(get(r, "type")), esc(&txt(get(r, "type")))),
                if status == "new" { String::new() } else { format!(r#"<span class="tag">{}</span>"#, esc(&status_label(&status))) },
                if on(r, "triage_priority") { format!(r#"<span class="tag {}">{}</span>"#, esc(&txt(get(r, "triage_priority"))), esc(&txt(get(r, "triage_priority")))) } else { String::new() },
                if on(r, "triage_verdict") { format!(r#"<span class="tag {}">{}</span>"#, esc(&txt(get(r, "triage_verdict"))), esc(&txt(get(r, "triage_verdict")))) } else { r#"<span class="tag muted">untriaged</span>"#.to_string() },
                if on(r, "triage_area") { format!(r#"<span class="tag">{}</span>"#, esc(&txt(get(r, "triage_area")))) } else { String::new() },
            ]
            .join(" ");
            let headline = match (nn(r, "triage_summary"), nn(r, "title")) {
                (Some(v), _) | (None, Some(v)) => txt(Some(v)),
                _ => match get(r, "message") {
                    Some(Value::Str(m)) => json::utf8(&m[..m.len().min(120)]),
                    _ => return Err(HttpError::internal()),
                },
            };
            let dev = device(r);
            out.push(format!(r####"<li><a href="{}/reports/{}">
            <div class="row">{}<span class="muted">{}</span></div>
            <div class="{}">{}</div>
            <div class="muted">{} {} · {}</div>
          </a></li>"####,
                base, esc(&txt(get(r, "id"))), tags, esc(&when), if on(r, "read_at") { "" } else { "unread" }, esc(&headline),
                esc(&txt(get(r, "app_id"))), esc(&if nn(r, "app_version").is_some() { txt(get(r, "app_version")) } else { "?".into() }), esc(if dev.is_empty() { "unknown device" } else { &dev })));
        }
        out.join("")
    };

    let page_no = (offset / PAGE_SIZE as f64).floor() + 1.0;
    let mut pages = Vec::new();
    if offset > 0.0 {
        pages.push(format!(r#"<a href="{}">← newer</a>"#, esc(&page_link(path, q, page_no - 1.0))));
    }
    if offset + (PAGE_SIZE as f64) < total as f64 {
        pages.push(format!(r#"<a href="{}">older →</a>"#, esc(&page_link(path, q, page_no + 1.0))));
    }
    Ok(page("Gryt reports", &format!(r####"{}
     <h1>Gryt reports</h1>
     <p class="muted">{} open · {} unread · {} waiting on triage · {} in total · {} bugs · {} feedback</p>
     <div class="filters">{}</div>
     <ul class="reports">{}</ul>
     <p>{}</p>"####,
        whoami(actor), n("open"), n("unread"), n("pending"), n("total"), n("bugs"), n("feedback"), links, items, pages.join(" · "))))
}

/// `peoplePage`.
pub fn people(people: &[Obj], actor: &Actor, oidc: bool) -> String {
    let rows = if people.is_empty() {
        r#"<tr><td colspan="4" class="muted">Nobody yet.</td></tr>"#.to_string()
    } else {
        people
            .iter()
            .map(|p| {
                let name = if nn(p, "name").is_some() { txt(get(p, "name")) } else { txt(get(p, "identifier")) };
                let extra = if on(p, "name") && get(p, "name") != get(p, "identifier") { format!(r#"<br /><span class="muted">{}</span>"#, esc(&txt(get(p, "identifier")))) } else { String::new() };
                let seen = match get(p, "last_seen_at") {
                    Some(Value::Str(s)) if !s.is_empty() => json::utf8(&s[..s.len().min(10)]),
                    _ => "never signed in".into(),
                };
                format!(r####"<tr>
            <td>{}{}</td>
            <td class="muted">{}</td>
            <td class="muted">{}</td>
            <td><form method="post" action="/admin/people/{}/remove">
              <button type="submit">Remove</button>
            </form></td>
          </tr>"####, esc(&name), extra, esc(&txt(get(p, "note"))), esc(&seen), esc(&txt(get(p, "id"))))
            })
            .collect()
    };
    let intro = if oidc {
        "Everyone here signs in with their Gryt account. Anyone else gets turned away, whether or not they have one."
    } else {
        "Sign-in is not configured, so this list does nothing and the admin token is what guards the inbox."
    };
    page("Who can read this", &format!(r####"{}
     <p><a href="/admin">← inbox</a></p>
     <h1>Who can read this</h1>
     <p class="muted">{}</p>
     <table>
       <tr><th>Who</th><th>Note</th><th>Last seen</th><th></th></tr>
       {}
     </table>
     <h2>Add somebody</h2>
     <form method="post" action="/admin/people" class="decide">
       <input type="text" name="identifier" maxlength="200" required
              placeholder="Keycloak user id, username or email" />
       <input type="text" name="note" maxlength="200" placeholder="who they are" />
       <button type="submit">Add</button>
     </form>
     <p class="muted">A username or email works before they have ever signed in.
     The first time they do, this pins to their user id, which is the one thing
     about an account nobody can change.</p>"####, whoami(actor), intro, rows))
}

/// `detailPage`.
pub fn detail(r: &Obj, actor: &Actor, base: &str) -> Result<String, HttpError> {
    let payload = match get(r, "payload") {
        Some(Value::Str(s)) => json::parse(s).ok_or_else(HttpError::internal)?,
        _ => return Err(HttpError::internal()),
    };
    let id = txt(get(r, "id"));
    let status = txt(get(r, "status"));
    let note = if on(r, "status_note") { format!(" — {}", txt(get(r, "status_note"))) } else { String::new() };
    let app_version = if nn(r, "app_version").is_some() { txt(get(r, "app_version")) } else { "?".into() };
    let triage = if get(r, "triage_status") == Some(&json::s("done")) { (format!("{} · {} · {}", interp(get(r, "triage_verdict")), interp(get(r, "triage_priority")), interp(get(r, "triage_area"))), true) } else { (txt(get(r, "triage_status")), on(r, "triage_status")) };
    let plain = |k: &str| (txt(get(r, k)), on(r, k));
    let dev = device(r);
    let facts: Vec<(&str, (String, bool))> = vec![
        ("Status", (format!("{}{note}", status_label(&status)), true)),
        ("Decided", plain("status_at")),
        ("Received", plain("received_at")),
        ("Type", plain("type")),
        ("App", (format!("{} {app_version}", txt(get(r, "app_id"))), true)),
        ("Build", plain("app_build")),
        ("Channel", plain("app_channel")),
        ("Commit", plain("app_commit")),
        ("Platform", (dev.clone(), !dev.is_empty())),
        ("Install", plain("install_id")),
        ("Identity", plain("identity_subject")),
        ("IP", plain("ip")),
        ("Contact", plain("contact")),
        ("Triage", triage),
        ("Duplicate of", plain("triage_duplicate_of")),
        ("Why", plain("triage_reasoning")),
        ("Model", plain("triage_model")),
        ("Triage error", plain("triage_error")),
    ];
    let table: String = facts.iter().filter(|(_, (_, on))| *on).map(|(label, (v, _))| format!("<tr><th>{}</th><td>{}</td></tr>", esc(label), esc(v))).collect();

    let bans: Vec<String> = [("ip", "ip"), ("install", "install_id"), ("subject", "identity_subject")].iter().filter(|(_, col)| on(r, col)).map(|(kind, col)| format!("<code>{}:{}</code>", esc(kind), esc(&txt(get(r, col))))).collect();
    let bans = if bans.is_empty() { String::new() } else { format!(r#"<p class="muted">Bannable: {} — POST /admin/api/bans</p>"#, bans.join(" ")) };
    let buttons: String = STATUSES.iter().filter(|s| **s != status).map(|s| format!(r#"<button type="submit" name="status" value="{s}">{}</button>"#, esc(&status_label(s)))).collect();
    let task = if on(r, "task_url") { format!(r#", and it will not remove <a href="{}">the task it was filed as</a>, which quotes what it said"#, esc(&txt(get(r, "task_url")))) } else { String::new() };
    let title = if nn(r, "triage_summary").is_some() { txt(get(r, "triage_summary")) } else { id.clone() };
    let h1 = match (nn(r, "triage_summary"), nn(r, "title")) {
        (Some(v), _) | (None, Some(v)) => txt(Some(v)),
        _ => format!("{} report", interp(get(r, "type"))),
    };
    Ok(page(&title, &format!(r####"{}
     <p><a href="/admin">← inbox</a></p>
     <h1>{}</h1>
     <p class="muted">{}</p>
     <pre>{}</pre>
     <table>{}</table>
     <form method="post" action="{}/reports/{}/status" class="decide">
       <input type="text" name="note" maxlength="500" placeholder="why, or the task it became"
              value="{}" />
       {}
     </form>
     <p>
       <form method="post" action="{}/reports/{}/retriage">
         <button type="submit">Triage again</button>
       </form>
     </p>
     {}
     <h2>Delete this report</h2>
     <p class="muted">
       For somebody who asked us to. It does not come back{}.
     </p>
     <form method="post" action="{}/reports/{}/delete"
           onsubmit="return confirm('Delete this report? It does not come back.')">
       <input type="hidden" name="confirm" value="{}">
       <input type="text" name="reason" placeholder="Why, for the record" maxlength="500">
       <button type="submit">Delete</button>
     </form>
     <h2>Everything the app sent</h2>
     <pre>{}</pre>"####,
        whoami(actor), esc(&h1), esc(&id), esc(&txt(get(r, "message"))), table, base, esc(&id), esc(&txt(get(r, "status_note"))), buttons,
        base, esc(&id), bans, task, base, esc(&id), esc(&id), esc(&json::stringify_pretty(&payload, 2)))))
}
