//! `metrics.ts`: `GET /metrics` for Prometheus and `GET /stats?days=N`, on the port that's never published.

use bytes::Bytes;
use http_body_util::Full;
use hyper::{Request, Response, StatusCode};
use serde_json::{Value, json};

use crate::store::Store;

const DAY: f64 = 86_400_000.0;
const MAX_DAYS: f64 = 3660.0;

const FAMILIES: [(&str, &str, &str); 4] = [
    ("sent", "gryt_push_sent_total", "Notifications the platform accepted, by kind."),
    ("registered", "gryt_push_registrations_total", "Capabilities handed out."),
    ("gone", "gryt_push_gone_total", "Pushes the platform refused because the token is dead."),
    ("failed", "gryt_push_failed_total", "Pushes that failed for any other reason."),
];

fn devices(db: &rusqlite::Connection) -> rusqlite::Result<(i64, i64)> {
    let mut out = (0, 0);
    let mut stmt = db.prepare("SELECT platform, COUNT(*) AS n FROM devices GROUP BY platform")?;
    for row in stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))? {
        match row? {
            (p, n) if p == "ios" => out.0 = n,
            (p, n) if p == "android" => out.1 = n,
            _ => {}
        }
    }
    Ok(out)
}

/// The counters are sums of the daily table, so a restart doesn't reset them.
pub fn render(store: &Store) -> rusqlite::Result<String> {
    store.with(|db| {
        let mut stmt = db.prepare("SELECT event, platform, kind, SUM(n) AS n FROM daily_counts GROUP BY event, platform, kind ORDER BY event, platform, kind")?;
        let totals = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, i64>(3)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
        let mut lines = Vec::new();
        for (event, name, help) in FAMILIES {
            lines.push(format!("# HELP {name} {help}"));
            lines.push(format!("# TYPE {name} counter"));
            for (_, platform, kind, n) in totals.iter().filter(|t| t.0 == event) {
                let labels = if event == "sent" { format!("platform=\"{platform}\",kind=\"{kind}\"") } else { format!("platform=\"{platform}\"") };
                lines.push(format!("{name}{{{labels}}} {n}"));
            }
        }
        lines.push("# HELP gryt_push_devices Capabilities the relay holds right now.".into());
        lines.push("# TYPE gryt_push_devices gauge".into());
        let (ios, android) = devices(db)?;
        lines.push(format!("gryt_push_devices{{platform=\"ios\"}} {ios}"));
        lines.push(format!("gryt_push_devices{{platform=\"android\"}} {android}"));
        Ok(lines.join("\n") + "\n")
    })
}

fn stats(store: &Store, days: f64, now: i64) -> rusqlite::Result<Value> {
    let from = crate::store::day((now as f64 - (days - 1.0) * DAY).trunc() as i64);
    store.with(|db| {
        let mut stmt = db.prepare("SELECT day, event, platform, kind, n FROM daily_counts WHERE day >= ? ORDER BY day, event, platform, kind")?;
        let daily = stmt
            .query_map([&from], |r| Ok(json!({ "day": r.get::<_, String>(0)?, "event": r.get::<_, String>(1)?, "platform": r.get::<_, String>(2)?, "kind": r.get::<_, String>(3)?, "n": r.get::<_, i64>(4)? })))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let (ios, android) = devices(db)?;
        Ok(json!({ "from": from, "devices": { "ios": ios, "android": android }, "daily": daily }))
    })
}

fn reply(status: StatusCode, content_type: &'static str, body: String) -> Response<Full<Bytes>> {
    let mut res = Response::new(Full::new(Bytes::from(body)));
    *res.status_mut() = status;
    res.headers_mut().insert("content-type", content_type.parse().expect("static"));
    res
}

pub fn handle<B>(store: &Store, req: &Request<B>, now: i64) -> Response<Full<Bytes>> {
    // `new URL(req.url, "http://metrics")`. TS throws on a target it can't resolve and the process dies (GRYT-2334).
    let base = url::Url::parse("http://metrics").expect("static");
    let Ok(u) = url::Url::options().base_url(Some(&base)).parse(&req.uri().to_string()) else {
        return reply(StatusCode::BAD_REQUEST, "application/json", json!({ "error": "bad_url" }).to_string());
    };
    let get = req.method() == hyper::Method::GET;
    let result = match u.path() {
        "/metrics" if get => render(store).map(|t| reply(StatusCode::OK, "text/plain; version=0.0.4", t)),
        "/stats" if get => {
            let raw = u.query_pairs().find(|(k, _)| k == "days").map(|(_, v)| v.into_owned());
            let n = raw.map_or(0.0, |r| crate::js::number(&r));
            let days = if n.is_nan() || n == 0.0 { 30.0 } else { n.clamp(1.0, MAX_DAYS) };
            stats(store, days, now).map(|v| reply(StatusCode::OK, "application/json", v.to_string()))
        }
        _ => Ok(reply(StatusCode::NOT_FOUND, "application/json", json!({ "error": "not_found" }).to_string())),
    };
    result.unwrap_or_else(|e| {
        crate::log::warn(&format!("metrics failed {e}"));
        reply(StatusCode::INTERNAL_SERVER_ERROR, "application/json", json!({ "error": "internal" }).to_string())
    })
}
