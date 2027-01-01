use std::convert::Infallible;
use std::sync::Mutex;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, StatusCode};
use hyper_util::rt::TokioIo;

const BUCKETS: [(f64, &str); 10] = [(0.005, "0.005"), (0.01, "0.01"), (0.025, "0.025"), (0.05, "0.05"), (0.1, "0.1"), (0.25, "0.25"), (0.5, "0.5"), (1.0, "1"), (2.5, "2.5"), (5.0, "5")];

const ROUTES: &[(&str, &str)] = &[
    ("GET", "/health"), ("GET", "/info"), ("GET", "/icon"), ("GET", "/icon/video"), ("GET", "/banner"), ("GET", "/invite-background"), ("GET", "/api/invites/:code"),
    ("POST", "/api/server/icon"), ("DELETE", "/api/server/icon"), ("POST", "/api/server/banner"), ("DELETE", "/api/server/banner"), ("PUT", "/api/server/banner-colour"), ("PUT", "/api/server/invite-colour"), ("PUT", "/api/server/invite-scene"),
    ("POST", "/api/server/invite-background"), ("DELETE", "/api/server/invite-background"),
    ("GET", "/api/messages/:conversationId"),
    ("POST", "/api/uploads/"), ("POST", "/api/uploads/avatar"), ("POST", "/api/uploads/banner"), ("DELETE", "/api/uploads/banner"),
    ("POST", "/api/uploads/group-icon"), ("POST", "/api/uploads/webhook-avatar"), ("DELETE", "/api/uploads/avatar"), ("GET", "/api/uploads/files/:fileId"),
    ("GET", "/api/members/"),
    ("GET", "/api/emojis/queue"), ("POST", "/api/emojis/stage"),
    ("GET", "/api/emojis/bttv/file/:emoteId"), ("GET", "/api/emojis/bttv/emote/:emoteId"), ("GET", "/api/emojis/bttv/user/:userId"), ("GET", "/api/emojis/bttv/twitch/:login"), ("POST", "/api/emojis/bttv/import"),
    ("GET", "/api/emojis/emojigg/user/:username"), ("GET", "/api/emojis/emojigg/pack/:slug"), ("GET", "/api/emojis/emojigg/emoji/:slug"), ("GET", "/api/emojis/emojigg/file"),
    ("GET", "/api/emojis/"), ("POST", "/api/emojis/"), ("GET", "/api/emojis/img/:name"), ("PATCH", "/api/emojis/:name"), ("DELETE", "/api/emojis/all"), ("DELETE", "/api/emojis/:name"),
    ("GET", "/api/gifs/"), ("GET", "/api/gifs/favorites"), ("PUT", "/api/gifs/favorites"), ("DELETE", "/api/gifs/favorites"), ("GET", "/api/link-preview/"), ("GET", "/api/link-preview/image/:id"),
    ("GET", "/api/oembed/"), ("GET", "/api/media/metadata/"),
    ("POST", "/api/webhooks/:webhookId/:token"), ("GET", "/api/webhooks/"), ("POST", "/api/webhooks/"), ("GET", "/api/webhooks/:webhookId"), ("PATCH", "/api/webhooks/:webhookId"), ("DELETE", "/api/webhooks/:webhookId"),
    ("GET", "/api/imports/discord/folders"), ("GET", "/api/imports/discord/"), ("GET", "/api/imports/discord/:importId"), ("POST", "/api/imports/discord/"),
    ("GET", "/api/discord/bridge/"), ("PUT", "/api/discord/bridge/"), ("GET", "/api/discord/bridge/preview"), ("GET", "/api/discord/bridge/people"),
    ("PUT", "/api/discord/bridge/people/:discordUserId"), ("DELETE", "/api/discord/bridge/people/:discordUserId"), ("GET", "/api/discord/bridge/channels"),
    ("PUT", "/api/discord/bridge/channels"), ("PUT", "/api/discord/bridge/settings"), ("PUT", "/api/discord/bridge/sync"), ("DELETE", "/api/discord/bridge/"),
    ("POST", "/api/discord/link/"), ("GET", "/api/discord/people/"),
    ("PUT", "/api/link-history/:transfer/:n"), ("GET", "/api/link-history/:transfer/:n"), ("DELETE", "/api/link-history/:transfer/:n"), ("DELETE", "/api/link-history/:transfer"),
];

#[derive(Clone)]
pub(crate) enum Counted {
    Not,
    Within(&'static str),
}

pub(crate) fn mark(mut res: crate::http::Res, how: Counted) -> crate::http::Res {
    res.extensions_mut().insert(how);
    res
}

fn matches(pattern: &str, path: &str) -> bool {
    let pattern = pattern.strip_suffix('/').filter(|p| !p.is_empty()).unwrap_or(pattern);
    let path = path.strip_suffix('/').filter(|p| !p.is_empty()).unwrap_or(path);
    let (mut p, mut s) = (pattern.split('/'), path.split('/'));
    loop {
        match (p.next(), s.next()) {
            (None, None) => return true,
            (Some(a), Some(b)) if a.starts_with(':') => {
                if b.is_empty() {
                    return false;
                }
            }
            (Some(a), Some(b)) if a.eq_ignore_ascii_case(b) => {}
            _ => return false,
        }
    }
}

pub(crate) fn label(method: &Method, path: &str, how: Option<&Counted>) -> String {
    if let Some(Counted::Within(mount)) = how {
        return (*mount).to_string();
    }
    let m = if *method == Method::HEAD { "GET" } else { method.as_str() };
    // Never the raw path: it can hold a webhook token.
    ROUTES.iter().find(|(rm, p)| *rm == m && matches(p, path)).map_or("unmatched", |(_, p)| p).to_string()
}

struct Series {
    requests: Vec<((String, String, u16), u64)>,
    durations: Vec<((String, String), [u64; 10], u64, f64)>,
}

static SERIES: Mutex<Series> = Mutex::new(Series { requests: Vec::new(), durations: Vec::new() });
static SOCKETS: AtomicI64 = AtomicI64::new(0);

pub(crate) fn socket_opened() {
    SOCKETS.fetch_add(1, Ordering::Relaxed);
}

pub(crate) fn socket_closed() {
    SOCKETS.fetch_sub(1, Ordering::Relaxed);
}

const MAX_SERIES: usize = 500;

pub(crate) fn observe(method: &Method, route: String, status: StatusCode, took: Duration) {
    record(&mut SERIES.lock().unwrap(), method, route, status, took.as_secs_f64());
}

fn record(s: &mut Series, method: &Method, route: String, status: StatusCode, secs: f64) {
    let standard = [Method::GET, Method::HEAD, Method::POST, Method::PUT, Method::PATCH, Method::DELETE, Method::OPTIONS, Method::CONNECT, Method::TRACE];
    let method = if standard.contains(method) { method.as_str() } else { "OTHER" };
    // Unmatched paths are labelled as sent, so past the cap new ones share one series.
    let route = if s.durations.len() >= MAX_SERIES && !s.durations.iter().any(|((m, r), ..)| m == method && *r == route) { "other".into() } else { route };
    let key = (method.to_string(), route, status.as_u16());
    match s.requests.iter_mut().find(|(k, _)| *k == key) {
        Some((_, n)) => *n += 1,
        None => s.requests.push((key.clone(), 1)),
    }
    let key = (key.0, key.1);
    let i = match s.durations.iter().position(|(k, ..)| *k == key) {
        Some(i) => i,
        None => {
            s.durations.push((key, [0; 10], 0, 0.0));
            s.durations.len() - 1
        }
    };
    let d = &mut s.durations[i];
    for (b, (le, _)) in d.1.iter_mut().zip(BUCKETS) {
        if secs <= le {
            *b += 1;
        }
    }
    d.2 += 1;
    d.3 += secs;
}

fn quoted(v: &str) -> String {
    v.replace('\\', "\\\\").replace('\n', "\\n").replace('"', "\\\"")
}

pub(crate) fn render() -> String {
    let s = SERIES.lock().unwrap();
    let mut out = String::from("# HELP gryt_http_requests_total Total HTTP requests\n# TYPE gryt_http_requests_total counter\n");
    for ((m, r, st), n) in &s.requests {
        out += &format!("gryt_http_requests_total{{method=\"{m}\",route=\"{}\",status=\"{st}\"}} {n}\n", quoted(r));
    }
    out += "\n# HELP gryt_http_request_duration_seconds HTTP request duration in seconds\n# TYPE gryt_http_request_duration_seconds histogram\n";
    for ((m, r), buckets, count, sum) in &s.durations {
        let labels = format!("method=\"{m}\",route=\"{}\"", quoted(r));
        for (n, (_, le)) in buckets.iter().zip(BUCKETS) {
            out += &format!("gryt_http_request_duration_seconds_bucket{{le=\"{le}\",{labels}}} {n}\n");
        }
        out += &format!("gryt_http_request_duration_seconds_bucket{{le=\"+Inf\",{labels}}} {count}\n");
        out += &format!("gryt_http_request_duration_seconds_sum{{{labels}}} {}\n", crate::moderation::js_number(*sum));
        out += &format!("gryt_http_request_duration_seconds_count{{{labels}}} {count}\n");
    }
    out += &format!("\n# HELP gryt_socketio_connections_active Number of active Socket.IO connections\n# TYPE gryt_socketio_connections_active gauge\ngryt_socketio_connections_active {}\n", SOCKETS.load(Ordering::Relaxed));
    out
}

pub(crate) fn start(host: String, port: u16) {
    if port == 0 {
        return eprintln!("METRICS_PORT=0, so metrics are recorded but not served anywhere");
    }
    tokio::spawn(async move {
        let listener = match tokio::net::TcpListener::bind((host.as_str(), port)).await {
            Ok(l) => l,
            Err(e) => {
                let because = if e.kind() == std::io::ErrorKind::AddrInUse { format!("port {port} is already in use, most likely by another Gryt server on this host") } else { e.to_string() };
                return eprintln!("Metrics are not being served: {because}. Set METRICS_PORT to a free port, METRICS_HOST to an address this machine has, or METRICS_PORT=0 to stop trying.");
            }
        };
        eprintln!("Metrics on {host}:{port} (container-only; do not publish this port)");
        while let Ok((stream, _)) = listener.accept().await {
            tokio::spawn(async move {
                let svc = service_fn(|req: hyper::Request<hyper::body::Incoming>| async move {
                    let path = req.uri().path();
                    let at = path.strip_suffix('/').filter(|p| !p.is_empty()).unwrap_or(path);
                    if matches!(*req.method(), Method::GET | Method::HEAD) && at.eq_ignore_ascii_case("/metrics") {
                        let mut res = hyper::Response::new(crate::http::full(render()));
                        res.headers_mut().insert("content-type", hyper::header::HeaderValue::from_static("text/plain; version=0.0.4; charset=utf-8"));
                        return Ok::<_, Infallible>(res);
                    }
                    Ok(crate::http::cannot(req.method(), path))
                });
                let _ = http1::Builder::new().serve_connection(TokioIo::new(stream), svc).await;
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use hyper::Method;

    #[test]
    fn made_up_paths_and_methods_stop_adding_series() {
        let mut s = super::Series { requests: Vec::new(), durations: Vec::new() };
        let odd = Method::from_bytes(b"MADEUP").unwrap();
        for i in 0..2000 {
            let m = if i % 2 == 0 { Method::GET } else { Method::from_bytes(format!("M{i}").as_bytes()).unwrap() };
            super::record(&mut s, &m, format!("/nope/{i}"), hyper::StatusCode::NOT_FOUND, 0.001);
        }
        super::record(&mut s, &odd, "/nope/x".into(), hyper::StatusCode::NOT_FOUND, 0.001);
        assert!(s.durations.len() <= super::MAX_SERIES + 10 && s.requests.len() <= super::MAX_SERIES + 10, "{}", s.durations.len());
        assert!(s.durations.iter().any(|((m, r), ..)| m == "OTHER" && r == "other"));
        super::record(&mut s, &Method::GET, "/nope/0".into(), hyper::StatusCode::NOT_FOUND, 0.001);
        assert!(s.durations.iter().any(|((m, r), _, n, _)| m == "GET" && r == "/nope/0" && *n == 2));
    }

    #[test]
    fn labels_are_expresss_routes() {
        let l = |m: Method, p: &str| super::label(&m, p, None);
        assert_eq!(l(Method::GET, "/api/emojis/img/nope"), "/api/emojis/img/:name");
        assert_eq!(l(Method::DELETE, "/API/emojis/all/"), "/api/emojis/all");
        assert_eq!(l(Method::HEAD, "/api/uploads/files/abc"), "/api/uploads/files/:fileId");
        assert_eq!(l(Method::GET, "/api/messages/a/b"), "unmatched");
        assert_eq!(l(Method::GET, "/nope/x"), "unmatched");
        assert_eq!(l(Method::POST, "/api/webhooks/hook/secret"), "/api/webhooks/:webhookId/:token");
        assert_eq!(l(Method::GET, "/api/webhooks/hook/secret"), "unmatched");
        assert_eq!(l(Method::POST, "/api/webhooks/hook/secret/extra"), "unmatched");
        assert_eq!((l(Method::GET, "/api/emojis"), l(Method::POST, "/api/uploads/")), ("/api/emojis/".into(), "/api/uploads/".into()));
        assert_eq!(super::label(&Method::GET, "/api/imports/discord/folders", Some(&super::Counted::Within("/api/imports/discord"))), "/api/imports/discord");
        assert_eq!(super::label(&Method::GET, "/api/members", Some(&super::Counted::Within("/api/members"))), "/api/members");
    }
}
