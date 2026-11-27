//! `waitlist.ts` and `waitlistMail.ts`: the Gryt Cloud waitlist. A public POST that always
//! answers the same, joined or not, so the form can't be used to test who is on the list.

use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hyper::HeaderMap;
use hyper::body::Incoming;
use rand_core::{OsRng, RngCore};
use rusqlite::{Connection, params};
use sha2::{Digest, Sha256};

use crate::digest_mail::{FONT, MARK_CID, esc};
use crate::http::{HttpError, Reset, State, client_ip, header, is_allowed_origin, obj, read_body};
use crate::json::{self, Value, is_space};
use crate::mail::Mail;
use crate::time;

const PER_HOUR_PER_IP: usize = 5;

/// `cleanEmail`: `/^[^\s@<>"]+@[^\s@<>"]+\.[^\s@<>".]{2,}$/` on the trimmed, lower-cased address, at most 254 units.
pub fn clean_email(v: &Value) -> Option<String> {
    let Value::Str(s) = v else { return None };
    let e = json::lower(json::trim(s));
    let bad = |u: u16| is_space(u) || matches!(u, 0x40 | 0x3c | 0x3e | 0x22);
    if e.len() > 254 || e.iter().filter(|&&u| u == 0x40).count() != 1 {
        return None;
    }
    let at = e.iter().position(|&u| u == 0x40)?;
    let (local, rest) = (&e[..at], &e[at + 1..]);
    let dot = rest.iter().rposition(|&u| u == 0x2e)?;
    let ok = !local.is_empty() && !local.iter().any(|&u| bad(u)) && !rest.iter().any(|&u| bad(u)) && dot >= 1 && rest.len() - dot - 1 >= 2;
    ok.then(|| json::utf8(&e))
}

pub fn clean_plan(v: Option<&Value>) -> Option<String> {
    match v {
        Some(Value::Str(s)) if ["friends", "community", "large"].contains(&json::utf8(s).as_str()) => Some(json::utf8(s)),
        _ => None,
    }
}

pub fn hash_token(token: &str) -> String {
    Sha256::digest(token.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

/// False when the address is already on the list, so nobody gets the email twice.
fn join_list(db: &Connection, email: &str, news: bool, plan: Option<&str>, token_hash: &str, at: &str) -> rusqlite::Result<bool> {
    Ok(db.execute("INSERT OR IGNORE INTO waitlist (email, news, plan, token_hash, joined_at) VALUES (?, ?, ?, ?, ?)", params![email, i64::from(news), plan, token_hash, at])? == 1)
}

fn leave_list(db: &Connection, token_hash: &str) -> rusqlite::Result<bool> {
    Ok(db.execute("DELETE FROM waitlist WHERE token_hash = ?", [token_hash])? == 1)
}

pub async fn join(st: &Arc<State>, h: &HeaderMap, body: Incoming, peer: &str) -> Result<Result<(u16, Value), HttpError>, Reset> {
    let cfg = &st.cfg;
    let (Some(_), Some(public_url)) = (&st.mailer, &cfg.public_url) else { return Ok(Err(HttpError::new(503, "waitlist_off", "The waitlist isn't open"))) };
    if !header(h, "origin").is_some_and(|o| is_allowed_origin(&o, &cfg.cors_origins)) {
        return Ok(Err(HttpError::new(403, "origin_not_allowed", "Sign up from gryt.chat")));
    }
    let ip = client_ip(st, h, peer, false);
    if !st.unknown_recent.lock().unwrap_or_else(|e| e.into_inner()).within_limit(&format!("waitlist:{ip}"), time::now_ms(), PER_HOUR_PER_IP) {
        let mut e = HttpError::new(429, "rate_limited", "Too many");
        e.retry_after = Some(3600);
        return Ok(Err(e));
    }
    let raw = read_body(body, 2048).await?;
    let text: Vec<u16> = String::from_utf8_lossy(&raw).encode_utf16().collect();
    let Some(parsed) = json::parse(&text) else { return Ok(Err(HttpError::new(400, "invalid_json", "Body is not valid JSON"))) };
    let field = |k: &str| match &parsed {
        Value::Obj(o) => o.get(k),
        _ => None,
    };
    let Some(email) = field("email").and_then(clean_email) else { return Ok(Err(HttpError::new(400, "invalid_email", "That doesn't look like an email address"))) };

    let mut random = [0u8; 24];
    OsRng.fill_bytes(&mut random);
    let token = URL_SAFE_NO_PAD.encode(random);
    let added = {
        let db = st.db.lock().unwrap_or_else(|e| e.into_inner());
        join_list(&db, &email, field("news") == Some(&Value::Bool(true)), clean_plan(field("plan")).as_deref(), &hash_token(&token), &time::iso_now())
    };
    let Ok(added) = added else { return Ok(Err(HttpError::internal())) };
    if added {
        let leave_url = format!("{public_url}/v1/waitlist/leave?t={token}");
        let st = st.clone();
        tokio::spawn(async move {
            let (text, html) = (welcome_text(&leave_url), welcome_html(&leave_url));
            let sent = match &st.mailer {
                Some(m) => m.send(&Mail { to: &email, subject: "You're on the Gryt Cloud list", text: &text, html: &html }).await,
                None => Ok(()),
            };
            if let Err(e) = sent {
                eprintln!("[waitlist] welcome mail failed {e}");
            }
        });
    }
    Ok(Ok((202, obj(&[("ok", Value::Bool(true))]))))
}

fn welcome_text(leave_url: &str) -> String {
    [
        "You're on the list!",
        "",
        "You'll be the first to know when Gryt Cloud opens: your own Gryt server, always online, and we run it for you.",
        "",
        "50% off your first three months on Friends or Community. The code comes in the email when it opens.",
        "",
        "That's the only email you'll get from us until then.",
        "",
        "While you wait:",
        "Download Gryt: https://gryt.chat/download",
        "Join our server: https://gryt.chat/community",
        "",
        &format!("You got this because this address was entered at gryt.chat/cloud. Didn't sign up, or changed your mind? Leave the list: {leave_url}"),
    ]
    .join("\n")
}

fn page(body: &str) -> String {
    format!(
        "<!doctype html><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>Gryt Cloud</title><body style=\"margin:0;min-height:100vh;display:flex;align-items:center;justify-content:center;background:#111318;color:#e0e0e6;font:16px/1.6 'Atkinson Hyperlegible',system-ui,sans-serif\"><main style=\"width:min(440px,calc(100% - 32px));padding:30px;border:1px solid #2b303d;border-radius:20px;background:#1a1d24\">{body}</main></body>"
    )
}

/// GET only shows a button: mail scanners open every link, and a GET that deleted would take people off the list.
pub fn leave(st: &State, post: bool, token: &str) -> Result<String, HttpError> {
    let ok = (20..=64).contains(&token.len()) && token.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-');
    if !ok {
        return Err(HttpError::new(404, "not_found", "No such link"));
    }
    if post {
        let _ = leave_list(&st.db.lock().unwrap_or_else(|e| e.into_inner()), &hash_token(token));
        return Ok(page("<h1 style=\"margin:0;font-size:24px\">You're off the list</h1><p style=\"margin:10px 0 0;color:#888\">You won't hear from us about Gryt Cloud. If that was a mistake, sign up again at <a href=\"https://gryt.chat/cloud\" style=\"color:#b4afff\">gryt.chat/cloud</a>.</p>"));
    }
    Ok(page("<h1 style=\"margin:0;font-size:24px\">Leave the Gryt Cloud list?</h1><p style=\"margin:10px 0 20px;color:#888\">You won't get the email when it opens, or the discount.</p><form method=\"post\"><button style=\"font:inherit;min-height:44px;padding:0 22px;border-radius:999px;border:0;background:#968ff8;color:#14161d;font-weight:700;cursor:pointer\">Leave the list</button></form>"))
}

const PAPER: &str = "#f1f2f7";
const SURFACE: &str = "#ffffff";
const BORDER: &str = "#dadde6";
const TEXT: &str = "#1f2129";
const MUTED: &str = "#5b5d65";
const ACCENT: &str = "#968ff8";
const ON_ACCENT: &str = "#0c0a20";
const OFFER: &str = "#eeedff";
const OFFER_INK: &str = "#5246a7";
const DOWNLOAD: &str = "https://gryt.chat/download";
const COMMUNITY: &str = "https://gryt.chat/community";

const HEAD_STYLE: &str = r#"<style>
  @media (prefers-color-scheme: dark) {
    .paper { background:#111318 !important; }
    .surface { background:#1a1d24 !important; }
    .edge { border-color:#2b303d !important; }
    .ink { color:#e0e0e6 !important; }
    .ink-soft { color:#888888 !important; }
    .offer { background:rgba(150,138,255,0.14) !important; }
    .offer-ink { color:#c3c1ff !important; }
  }
</style>"#;

fn welcome_html(leave_url: &str) -> String {
    let leave = esc(leave_url);
    format!(
        r#"<!doctype html>
<html lang="en"><head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<meta name="color-scheme" content="light dark">
<meta name="supported-color-schemes" content="light dark">
<title>You're on the Gryt Cloud list</title>
<link href="https://fonts.googleapis.com/css2?family=Atkinson+Hyperlegible:wght@400;700&display=swap" rel="stylesheet">
{HEAD_STYLE}
</head>
<body class="paper" style="margin:0;padding:0;background:{PAPER};">
<span style="display:none;font-size:1px;line-height:1px;max-height:0;max-width:0;opacity:0;overflow:hidden;">You'll be the first to know when Gryt Cloud opens, with 50% off your first three months on Friends or Community.</span>
<table role="presentation" width="100%" cellpadding="0" cellspacing="0" border="0" class="paper" style="background:{PAPER};">
<tr><td align="center" style="padding:36px 16px;">
<table role="presentation" width="100%" cellpadding="0" cellspacing="0" border="0" style="width:100%;max-width:520px;">
  <tr><td style="padding:0 4px 16px;">
    <table role="presentation" cellpadding="0" cellspacing="0" border="0"><tr>
      <td valign="middle" width="32" style="width:32px;"><img src="cid:{MARK_CID}" width="32" height="32" alt="Gryt" style="display:block;width:32px;height:32px;border:0;border-radius:999px;"></td>
      <td valign="middle" class="ink" style="padding-left:10px;font:700 17px/1.2 {FONT};color:{TEXT};">Gryt</td>
    </tr></table>
  </td></tr>
  <tr><td class="surface edge" style="background:{SURFACE};border:1px solid {BORDER};border-radius:20px;padding:30px 30px 26px;">
    <div class="ink" style="font:700 24px/1.3 {FONT};color:{TEXT};letter-spacing:-0.01em;">You're on the list!</div>
    <div class="ink" style="margin-top:12px;font:400 15.5px/1.6 {FONT};color:{TEXT};">You'll be the first to know when Gryt Cloud opens: your own Gryt server, always online, and we run it for you.</div>
    <table role="presentation" width="100%" cellpadding="0" cellspacing="0" border="0" style="margin-top:20px;"><tr>
      <td class="offer" style="background:{OFFER};border-radius:14px;padding:14px 16px;">
        <div class="offer-ink" style="font:700 15px/1.4 {FONT};color:{OFFER_INK};">50% off your first three months</div>
        <div class="ink-soft" style="margin-top:2px;font:400 14px/1.5 {FONT};color:{MUTED};">On Friends or Community. The code comes in the email when it opens.</div>
      </td></tr></table>
    <div class="ink-soft" style="margin-top:20px;font:400 15px/1.6 {FONT};color:{MUTED};">That's the only email you'll get from us until then.</div>
    <table role="presentation" width="100%" cellpadding="0" cellspacing="0" border="0" style="margin-top:24px;"><tr>
      <td class="edge" style="border-top:1px solid {BORDER};padding-top:18px;">
        <div class="ink" style="font:700 14.5px/1.4 {FONT};color:{TEXT};">While you wait</div>
        <table role="presentation" cellpadding="0" cellspacing="0" border="0" style="margin-top:10px;"><tr>
          <td style="padding-right:10px;"><a href="{DOWNLOAD}" style="display:inline-block;padding:10px 18px;border-radius:999px;background:{ACCENT};color:{ON_ACCENT};font:700 14.5px/1.2 {FONT};text-decoration:none;">Download Gryt</a></td>
          <td><a href="{COMMUNITY}" class="ink edge" style="display:inline-block;padding:9px 17px;border-radius:999px;border:1px solid {BORDER};color:{TEXT};font:700 14.5px/1.2 {FONT};text-decoration:none;">Join our server</a></td>
        </tr></table>
      </td></tr></table>
  </td></tr>
  <tr><td class="ink-soft" style="padding:16px 6px 0;font:400 12.5px/1.5 {FONT};color:{MUTED};">You got this because this address was entered at gryt.chat/cloud. Didn't sign up, or changed your mind? <a href="{leave}" class="ink-soft" style="color:{MUTED};text-decoration:underline;">Leave the list</a>.</td></tr>
</table>
</td></tr>
</table>
</body></html>"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn email(s: &str) -> Option<String> {
        clean_email(&json::s(s))
    }

    #[test]
    fn emails_are_read_like_the_ts_regex() {
        assert_eq!(email("  A@B.Co ").as_deref(), Some("a@b.co"));
        for bad in ["", "a@b", "a@b.c", "a@@b.co", "a b@c.de", "a@b.c.", "@b.co", "a@.co", "a@b.c d", "a@b.\"co", "a<@b.co"] {
            assert_eq!(email(bad), None, "{bad:?}");
        }
        assert_eq!(email("a@b..co").as_deref(), Some("a@b..co"));
        assert_eq!(clean_email(&Value::Num(1.0)), None);
    }
}
