use std::convert::Infallible;
use std::sync::Arc;

use bytes::Bytes;
use http_body_util::Full;
use hyper::body::Incoming;
use hyper::header::{HeaderValue, CONTENT_TYPE};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;

use crate::config::Config;
use crate::signal::Sfu;

pub(crate) fn upgrade<F, Fut>(mut req: Request<Incoming>, config: Option<WebSocketConfig>, then: F) -> Option<Res>
where
    F: FnOnce(crate::conn::Stream) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = ()> + Send,
{
    let h = |k: &str| req.headers().get(k).and_then(|v| v.to_str().ok()).unwrap_or("");
    if h("upgrade") != "websocket" || h("connection").is_empty() {
        return None;
    }
    let key = h("sec-websocket-key").to_string();
    if key.is_empty() || h("sec-websocket-version") != "13" || !h("connection").to_lowercase().contains("upgrade") {
        return Some(text(StatusCode::BAD_REQUEST, "text/plain; charset=utf-8", "Bad Request\n".into()));
    }
    let accept = tokio_tungstenite::tungstenite::handshake::derive_accept_key(key.as_bytes());
    let on = hyper::upgrade::on(&mut req);
    tokio::spawn(async move {
        if let Ok(up) = on.await {
            then(tokio_tungstenite::WebSocketStream::from_raw_socket(TokioIo::new(up), tokio_tungstenite::tungstenite::protocol::Role::Server, config).await).await;
        }
    });
    let mut res = Response::new(Full::new(Bytes::new()));
    *res.status_mut() = StatusCode::SWITCHING_PROTOCOLS;
    let hs = res.headers_mut();
    hs.insert("upgrade", HeaderValue::from_static("websocket"));
    hs.insert("connection", HeaderValue::from_static("Upgrade"));
    hs.insert("sec-websocket-accept", HeaderValue::from_str(&accept).expect("base64"));
    Some(res)
}

const SIGNAL_LIMIT: usize = 64 * 1024;
const CONTROL_LIMIT: usize = 1024 * 1024;
const SIGNAL_PER_ADDRESS: usize = 64;

#[derive(Clone, Copy)]
struct PeerAddr(std::net::IpAddr);

static PER_ADDRESS: std::sync::Mutex<Option<std::collections::HashMap<std::net::IpAddr, usize>>> = std::sync::Mutex::new(None);

struct AddressSlot(std::net::IpAddr);

impl Drop for AddressSlot {
    fn drop(&mut self) {
        let mut lock = PER_ADDRESS.lock().unwrap();
        let all = lock.get_or_insert_default();
        if let Some(n) = all.get_mut(&self.0) {
            *n -= 1;
            if *n == 0 {
                all.remove(&self.0);
            }
        }
    }
}

// Only public addresses count: a reverse proxy or a LAN shows up as one private address for everyone.
fn counted(ip: std::net::IpAddr) -> bool {
    match ip.to_canonical() {
        std::net::IpAddr::V4(v4) => !(v4.is_private() || v4.is_loopback() || v4.is_link_local() || v4.is_unspecified() || (v4.octets()[0] == 100 && v4.octets()[1] & 0xc0 == 64)),
        std::net::IpAddr::V6(v6) => !(v6.is_loopback() || v6.is_unique_local() || v6.is_unicast_link_local() || v6.is_unspecified()),
    }
}

// The address `hops` proxies in from the right of X-Forwarded-For, or the socket's when the chain is short.
fn client_addr(socket: std::net::IpAddr, forwarded: &str, hops: usize) -> std::net::IpAddr {
    let chain: Vec<&str> = forwarded.split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
    match chain.len().checked_sub(hops) {
        Some(i) if hops > 0 => chain[i].parse().unwrap_or(socket),
        _ => socket,
    }
}

fn claim(ip: std::net::IpAddr, max: usize) -> Result<Option<AddressSlot>, ()> {
    if !counted(ip) {
        return Ok(None);
    }
    let ip = ip.to_canonical();
    let mut lock = PER_ADDRESS.lock().unwrap();
    let n = lock.get_or_insert_default().entry(ip).or_default();
    if *n >= max {
        return Err(());
    }
    *n += 1;
    Ok(Some(AddressSlot(ip)))
}

fn forwarded_for(req: &Request<Incoming>) -> String {
    req.headers().get_all("x-forwarded-for").iter().filter_map(|v| v.to_str().ok()).collect::<Vec<_>>().join(",")
}

fn signalling(sfu: Arc<Sfu>, req: Request<Incoming>, server: bool) -> Option<Res> {
    let slot = match req.extensions().get::<PeerAddr>().filter(|_| !server) {
        Some(PeerAddr(ip)) => match claim(client_addr(*ip, &forwarded_for(&req), sfu.cfg.trusted_proxy_hops), SIGNAL_PER_ADDRESS) {
            Ok(slot) => slot,
            Err(()) => return Some(http_error(StatusCode::TOO_MANY_REQUESTS, "Too many connections from this address\n")),
        },
        None => None,
    };
    let limit = if server { CONTROL_LIMIT } else { SIGNAL_LIMIT };
    let config = WebSocketConfig::default().max_message_size(Some(limit)).max_frame_size(Some(limit));
    upgrade(req, Some(config), move |ws| async move {
        let _slot = slot;
        crate::signal::connection(sfu, ws, server).await
    })
}

fn http_error(status: StatusCode, body: &str) -> Res {
    let mut res = text(status, "text/plain; charset=utf-8", body.into());
    res.headers_mut().insert("x-content-type-options", HeaderValue::from_static("nosniff"));
    res
}

fn media_ws(sfu: &Sfu, req: Request<Incoming>, video: bool) -> Res {
    let Some(wt) = &sfu.wt else { return http_error(StatusCode::BAD_REQUEST, "Bad Request\n") };
    let (tickets, hub, limit, queue) = match (video, &sfu.video) {
        (false, _) => (&wt.tickets, sfu.audio.clone(), crate::wt::WS_READ_LIMIT, crate::wt::WS_QUEUE),
        (true, Some(v)) => (&wt.video_tickets, v.clone(), crate::wt::VIDEO_WS_READ_LIMIT, crate::wt::VIDEO_WS_QUEUE),
        (true, None) => return http_error(StatusCode::NOT_FOUND, "404 page not found\n"),
    };
    let Some((peer_id, room_id)) = tickets.redeem(crate::wt::ticket_of(req.uri().query())).filter(|(p, r)| hub.admitted(r, p)) else {
        return http_error(StatusCode::UNAUTHORIZED, "no such ticket\n");
    };
    let config = WebSocketConfig::default().max_message_size(Some(limit)).max_frame_size(Some(limit));
    upgrade(req, Some(config), move |ws| crate::wt::websocket(hub, peer_id, room_id, ws, queue)).unwrap_or_else(|| http_error(StatusCode::BAD_REQUEST, "Bad Request\n"))
}

pub type Res = Response<Full<Bytes>>;

pub(crate) fn text(status: StatusCode, content_type: &'static str, body: String) -> Res {
    let mut res = Response::new(Full::new(Bytes::from(body)));
    *res.status_mut() = status;
    res.headers_mut().insert(CONTENT_TYPE, HeaderValue::from_static(content_type));
    res
}

fn rfc3339_now() -> String {
    rfc3339(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64))
}

pub(crate) fn rfc3339(secs: i64) -> String {
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", rem / 3600, rem / 60 % 60, rem % 60)
}

fn health() -> Res {
    let ts = rfc3339_now();
    let (status, body) = if crate::readiness::is_ready() {
        (StatusCode::OK, format!(r#"{{"status":"healthy","service":"sfu","version":"{}","timestamp":"{ts}"}}"#, crate::VERSION))
    } else {
        (StatusCode::SERVICE_UNAVAILABLE, format!(r#"{{"status":"starting","detail":"verifying UDP connectivity","service":"sfu","version":"{}","timestamp":"{ts}"}}"#, crate::VERSION))
    };
    let mut res = text(status, "application/json", body);
    res.headers_mut().insert("access-control-allow-origin", HeaderValue::from_static("*"));
    res
}

async fn public(sfu: Arc<Sfu>, req: Request<Incoming>) -> Res {
    let cfg = &sfu.cfg;
    let from = req.extensions().get::<PeerAddr>().map_or("unknown".to_string(), |PeerAddr(ip)| ip.to_string());
    match req.uri().path() {
        "/health" => health(),
        "/server" => {
            log!("🚫 Refused server registration on the public port from {from} — pointed it at {}", cfg.control_port);
            let mut res = text(StatusCode::FORBIDDEN, "text/plain", format!("Server registration is not served on this port. Point SFU_WS_HOST at port {}.\n", cfg.control_port));
            res.headers_mut().insert("x-gryt-control-port", HeaderValue::from(cfg.control_port));
            res
        }
        "/audio-ws" if sfu.wt.is_some() => media_ws(&sfu, req, false),
        "/video-ws" if sfu.wt.is_some() => media_ws(&sfu, req, true),
        _ => {
            let (method, path) = (req.method().clone(), req.uri().path().to_string());
            let agent = req.headers().get("user-agent").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
            signalling(sfu.clone(), req, false).unwrap_or_else(|| {
                log!("📋 Non-WebSocket request from {from}: {method} {path} (User-Agent: {agent})");
                text(StatusCode::BAD_REQUEST, "text/plain", "This endpoint only accepts WebSocket connections. Use /health for health checks.".into())
            })
        }
    }
}

async fn control(sfu: Arc<Sfu>, req: Request<Incoming>) -> Res {
    match req.uri().path() {
        "/server" => signalling(sfu, req, true).unwrap_or_else(|| text(StatusCode::BAD_REQUEST, "text/plain", "This endpoint only accepts WebSocket connections.".into())),
        _ => {
            let mut res = text(StatusCode::NOT_FOUND, "text/plain; charset=utf-8", "404 page not found\n".into());
            res.headers_mut().insert("x-content-type-options", HeaderValue::from_static("nosniff"));
            res
        }
    }
}

fn mux_path(raw: &str) -> (String, String) {
    let b = raw.as_bytes();
    let mut dec = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| raw.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
        dec.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    let p = String::from_utf8_lossy(&dec).into_owned();
    let mut parts: Vec<&str> = Vec::new();
    for seg in p.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    let clean = format!("/{}", parts.join("/"));
    let clean = if p.ends_with('/') && clean != "/" { clean + "/" } else { clean };
    (p, clean)
}

fn accepts_gzip<'a>(values: impl Iterator<Item = &'a str>) -> bool {
    let (mut best, mut best_q) = ("identity", -1.0);
    let specs: Vec<(&str, f64)> = values.flat_map(accept_specs).collect();
    for offer in ["identity", "gzip"] {
        for &(value, q) in &specs {
            if q > best_q && (value == "*" || value == offer) {
                (best, best_q) = (offer, q);
            }
        }
    }
    best == "gzip" && best_q != 0.0
}

fn accept_specs(line: &str) -> Vec<(&str, f64)> {
    let is_token = |b: u8| b.is_ascii() && !b.is_ascii_control() && !b" \t\"(),/:;<=>?@[]\\{}".contains(&b);
    fn skip(s: &str) -> &str {
        s.trim_start_matches([' ', '\t', '\r', '\n'])
    }
    let mut out = Vec::new();
    let mut s = line;
    loop {
        let end = s.bytes().position(|b| !(is_token(b) || b == b'/')).unwrap_or(s.len());
        let (value, rest) = s.split_at(end);
        if value.is_empty() {
            return out;
        }
        let mut q = 1.0;
        let mut rest = skip(rest);
        if let Some(r) = rest.strip_prefix(';') {
            let Some(r) = skip(r).strip_prefix("q=") else { return out };
            let (parsed, r) = quality(r);
            if parsed < 0.0 {
                return out;
            }
            (q, rest) = (parsed, r);
        }
        out.push((value, q));
        let Some(r) = skip(rest).strip_prefix(',') else { return out };
        s = skip(r);
    }
}

fn quality(s: &str) -> (f64, &str) {
    let q = match s.as_bytes().first() {
        Some(b'0') => 0.0,
        Some(b'1') => 1.0,
        _ => return (-1.0, ""),
    };
    let Some(frac) = s[1..].strip_prefix('.') else { return (q, &s[1..]) };
    let digits = frac.bytes().take_while(u8::is_ascii_digit).count();
    let n = frac[..digits].bytes().fold(0.0, |n, b| n * 10.0 + f64::from(b - b'0'));
    (q + n / 10f64.powi(digits as i32), &frac[digits..])
}

fn gzip(body: &[u8]) -> Vec<u8> {
    use std::io::Write;
    let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    enc.write_all(body).and_then(|()| enc.finish()).unwrap_or_default()
}

async fn metrics(req: Request<Incoming>) -> Res {
    let (decoded, path) = mux_path(req.uri().path());
    if path != decoded {
        let to = match req.uri().query() {
            Some(q) => format!("{path}?{q}"),
            None => path,
        };
        let body = if matches!(*req.method(), hyper::Method::GET | hyper::Method::HEAD) { format!("<a href=\"{to}\">Temporary Redirect</a>.\n\n") } else { String::new() };
        let mut res = text(StatusCode::TEMPORARY_REDIRECT, "text/html; charset=utf-8", body);
        res.headers_mut().insert("location", HeaderValue::from_str(&to).unwrap_or_else(|_| HeaderValue::from_static("/")));
        return res;
    }
    if path != "/metrics" {
        let mut res = text(StatusCode::NOT_FOUND, "text/plain; charset=utf-8", "404 page not found\n".into());
        res.headers_mut().insert("x-content-type-options", HeaderValue::from_static("nosniff"));
        return res;
    }
    use std::sync::atomic::Ordering::Relaxed;
    crate::metrics::IN_FLIGHT.fetch_add(1, Relaxed);
    let mut res = text(StatusCode::OK, "text/plain; version=0.0.4; charset=utf-8; escaping=underscores", crate::metrics::render());
    if accepts_gzip(req.headers().get_all("accept-encoding").iter().filter_map(|v| v.to_str().ok())) {
        let packed = gzip(&http_body_util::BodyExt::collect(std::mem::take(res.body_mut())).await.map(|b| b.to_bytes()).unwrap_or_default());
        *res.body_mut() = Full::new(Bytes::from(packed));
        res.headers_mut().insert("content-encoding", HeaderValue::from_static("gzip"));
    }
    crate::metrics::IN_FLIGHT.fetch_sub(1, Relaxed);
    crate::metrics::SCRAPES.fetch_add(1, Relaxed);
    res
}

// What Go's http.Serve retries, with its backoff, rather than returning.
fn temporary(e: &std::io::Error) -> bool {
    use std::io::ErrorKind::*;
    let fds_full = match e.raw_os_error() {
        Some(code) if cfg!(windows) => code == 10024,
        Some(code) => code == 23 || code == 24,
        None => false,
    };
    fds_full || matches!(e.kind(), ConnectionAborted | ConnectionReset | Interrupted | WouldBlock | TimedOut)
}

async fn serve<F, Fut>(listener: tokio::net::TcpListener, handler: F) -> std::io::Error
where
    F: Fn(Request<Incoming>) -> Fut + Clone + Send + 'static,
    Fut: std::future::Future<Output = Res> + Send,
{
    let mut delay = std::time::Duration::ZERO;
    loop {
        let (stream, addr) = match listener.accept().await {
            Ok(accepted) => accepted,
            Err(e) if temporary(&e) => {
                delay = (delay * 2).clamp(std::time::Duration::from_millis(5), std::time::Duration::from_secs(1));
                log!("http: Accept error: {e}; retrying in {delay:?}");
                tokio::time::sleep(delay).await;
                continue;
            }
            Err(e) => return e,
        };
        delay = std::time::Duration::ZERO;
        let handler = handler.clone();
        tokio::spawn(async move {
            let svc = service_fn(move |mut req: Request<Incoming>| {
                req.extensions_mut().insert(PeerAddr(addr.ip()));
                let handler = handler.clone();
                async move { Ok::<_, Infallible>(handler(req).await) }
            });
            let _ = http1::Builder::new().serve_connection(TokioIo::new(stream), svc).with_upgrades().await;
        });
    }
}

fn gate(sfu: &Arc<Sfu>) {
    let w = Arc::downgrade(sfu);
    let _ = sfu.audio.may_send.set(Box::new(move |room, peer, b| w.upgrade().is_some_and(|s| s.rooms.may_speak(room, peer, b.get(1).is_some_and(|f| f & crate::hub::PROBE_FLAG != 0)))));
    if let Some(video) = &sfu.video {
        let w = Arc::downgrade(sfu);
        let cap = |b: &[u8]| if b[2] == 0 { crate::token::CAP_SHARE_VIDEO } else { crate::token::CAP_SHARE_SCREEN };
        let _ = video.may_send.set(Box::new(move |room, peer, b| w.upgrade().is_some_and(|s| s.rooms.may_share(room, peer, cap(b)))));
        let w = Arc::downgrade(sfu);
        let _ = video.ceiling_bps.set(Box::new(move |room, peer| w.upgrade().map_or(0, |s| s.rooms.video_max_bps(room, peer))));
    }
    for hub in [Some(&sfu.audio), sfu.video.as_ref()].into_iter().flatten() {
        let w = Arc::downgrade(sfu);
        let _ = hub.admits.set(Box::new(move |room, peer| w.upgrade().is_some_and(|s| s.rooms.has_peer(room, peer))));
    }
    let hubs: Vec<_> = [Some(&sfu.audio), sfu.video.as_ref()].into_iter().flatten().map(Arc::downgrade).collect();
    let _ = sfu.rooms.on_withheld.set(Box::new(move |room, w| hubs.iter().filter_map(std::sync::Weak::upgrade).for_each(|h| h.set_withheld(room, w.clone()))));
}

pub async fn run(cfg: Config) -> std::io::Result<()> {
    let on = match (cfg.audio_transport_port, cfg.ice_advertise_ips.is_empty()) {
        (0, _) => {
            log!("🎙️ Audio transport off (AUDIO_TRANSPORT_PORT=0)");
            false
        }
        (_, true) => {
            log!("🎙️ Audio transport off: it needs ICE_ADVERTISE_IP to tell clients where to connect");
            false
        }
        _ => true,
    };
    let audio = Arc::new(crate::hub::Hub::new(crate::hub::AUDIO));
    let video = (on && cfg.video_transport).then(|| {
        log!("🎥 Video on the own transport (VIDEO_TRANSPORT)");
        Arc::new(crate::hub::Hub::new(crate::hub::VIDEO))
    });
    let wt = on.then(|| crate::wt::Wt::new(cfg.public_host.clone(), cfg.audio_transport_port, cfg.ice_advertise_ips.clone(), audio.clone(), video.clone()));
    if let Some(w) = &wt {
        tokio::spawn(w.clone().serve());
        log!("🎙️ Audio transport on UDP {} for {:?}", cfg.audio_transport_port, cfg.ice_advertise_ips);
    }
    let udp = match cfg.audio_udp_port {
        0 => None,
        _ if wt.is_none() => None,
        port => match crate::udp::Udp::listen(&cfg.public_host, port, cfg.ice_advertise_ips.clone()) {
            Ok(u) => {
                log!("🎙️ Native audio on UDP {port}");
                Some(u)
            }
            Err(e) => {
                log!("❌ Native audio UDP stopped: {e}");
                None
            }
        },
    };
    let sfu = Arc::new(Sfu { rooms: crate::rooms::Manager::new(cfg.require_client_token, cfg.servers_file.clone()), cfg, audio, video, udp, wt, virtual_users: Default::default() });
    if let Some(u) = &sfu.udp {
        let w = Arc::downgrade(&sfu);
        let _ = u.spent.set(Box::new(move |peer| {
            if let Some(c) = w.upgrade().and_then(|s| s.rooms.conn_of(peer)) {
                c.close_with(1012, "voice session spent");
            }
        }));
        tokio::spawn(u.clone().serve());
    }
    if sfu.wt.is_some() {
        let hubs = [Some((sfu.audio.clone(), "audio_senders")), sfu.video.clone().map(|v| (v, "video_senders"))];
        for (hub, event) in hubs.into_iter().flatten() {
            let (w, h) = (Arc::downgrade(&sfu), Arc::downgrade(&hub));
            let ws = w.clone();
            let _ = hub.server_of.set(Box::new(move |room| ws.upgrade().and_then(|s| s.rooms.server_of_room(room))));
            let _ = hub.changed.set(Box::new(move |room| {
                if let (Some(s), Some(h)) = (w.upgrade(), h.upgrade()) {
                    crate::signal::send_senders(&s, event, room, &h.senders(room));
                }
            }));
        }
        gate(&sfu);
    }
    let cfg = &sfu.cfg;
    if cfg.metrics_port > 0 {
        let host = if cfg.metrics_host.contains(':') { format!("[{}]", cfg.metrics_host) } else { cfg.metrics_host.clone() };
        let shown = format!("{host}:{}", cfg.metrics_port);
        let (addr, port, any) = (shown.clone(), cfg.metrics_port, cfg.metrics_host == "::");
        tokio::spawn(async move {
            log!("📊 Metrics on {shown} (container-only; do not publish this port)");
            let l = if any { listen_any(port).await } else { tokio::net::TcpListener::bind(&addr).await };
            match l {
                Ok(l) => log!("❌ Metrics listener stopped: {}", serve(l, metrics).await),
                Err(e) => log!("❌ Metrics listener stopped: listen tcp {shown}: bind: {e}"),
            }
        });
    } else {
        log!("📊 SFU_METRICS_PORT=0, so metrics are recorded but not served anywhere");
    }
    let any = cfg.control_host == "::";
    let control_addr = if cfg.control_host.contains(':') { format!("[{}]:{}", cfg.control_host, cfg.control_port) } else { format!("{}:{}", cfg.control_host, cfg.control_port) };
    let control_listener = if any { listen_any(cfg.control_port).await } else { tokio::net::TcpListener::bind(&control_addr).await };
    let control_listener = control_listener.map_err(|e| {
        let hint = if any { "Set SFU_CONTROL_PORT to a free port".to_string() } else { "Set SFU_CONTROL_PORT to a free port, or SFU_CONTROL_HOST to an address this machine has".into() };
        std::io::Error::new(e.kind(), format!("❌ Cannot take server registration on {control_addr}: {e}. {hint}"))
    })?;
    crate::readiness::verify(&cfg.stun_servers, cfg.disable_stun);
    log!("🔐 Server registration on {control_addr} (container-only; do not publish this port)");
    if cfg.servers_file.is_none() {
        log!("⚠️  SFU_SERVERS_FILE is unset, so anything that reaches {control_addr} can register a server id this SFU hasn't seen since it started. List your servers there to stop that");
    }
    if cfg.require_client_token {
        log!("🔒 Client tokens required; the legacy shared-password join path is off");
    } else {
        log!("⚠️  SFU_REQUIRE_CLIENT_TOKEN=false: clients may still join by presenting the server password. Only for a staged upgrade");
    }
    crate::signal::start_sweeps(&sfu);
    let c = sfu.clone();
    tokio::spawn(async move {
        log!("❌ Control listener stopped: {}", serve(control_listener, move |req| control(c.clone(), req)).await);
        std::process::exit(1);
    });
    let public_listener = match cfg.public_host.as_str() {
        "" => listen_any(cfg.port.parse().map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidInput, format!("PORT {} is not a port", cfg.port)))?).await?,
        h if h.contains(':') => tokio::net::TcpListener::bind(format!("[{h}]:{}", cfg.port)).await?,
        h => tokio::net::TcpListener::bind(format!("{h}:{}", cfg.port)).await?,
    };
    log!("🚀 SFU listening on port {}", cfg.port);
    let p = sfu.clone();
    let e = serve(public_listener, move |req| public(p.clone(), req)).await;
    Err(std::io::Error::new(e.kind(), format!("❌ HTTP server failed: {e}")))
}

// Both families on one socket, like Go's ":port"; IPv4 alone where the host has no IPv6.
async fn listen_any(port: u16) -> std::io::Result<tokio::net::TcpListener> {
    let v6 = || -> std::io::Result<tokio::net::TcpListener> {
        let s = socket2::Socket::new(socket2::Domain::IPV6, socket2::Type::STREAM, None)?;
        s.set_only_v6(false)?;
        #[cfg(unix)]
        s.set_reuse_address(true)?;
        s.bind(&std::net::SocketAddr::from((std::net::Ipv6Addr::UNSPECIFIED, port)).into())?;
        s.listen(1024)?;
        s.set_nonblocking(true)?;
        tokio::net::TcpListener::from_std(s.into())
    };
    match v6() {
        Ok(l) => Ok(l),
        Err(_) => tokio::net::TcpListener::bind((std::net::Ipv4Addr::UNSPECIFIED, port)).await,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_public_addresses_are_capped() {
        use super::{claim, counted};
        let ip = |s: &str| s.parse::<std::net::IpAddr>().unwrap();
        for private in ["127.0.0.1", "10.1.2.3", "192.168.77.5", "172.20.0.4", "100.101.102.103", "::1", "fd00::1", "fe80::1", "::ffff:192.168.77.5"] {
            assert!(!counted(ip(private)), "{private}");
            assert!(matches!(claim(ip(private), 0), Ok(None)), "{private}");
        }
        assert!(counted(ip("198.51.100.9")) && counted(ip("2001:db8::1")) && counted(ip("::ffff:198.51.100.9")));
        let a = claim(ip("198.51.100.9"), 2).unwrap();
        let b = claim(ip("::ffff:198.51.100.9"), 2).unwrap();
        assert!(claim(ip("198.51.100.9"), 2).is_err());
        drop(a);
        assert!(claim(ip("198.51.100.9"), 2).unwrap().is_some());
        drop(b);
    }

    #[test]
    fn a_trusted_proxy_hands_on_the_client_address() {
        use super::client_addr;
        let ip = |s: &str| s.parse::<std::net::IpAddr>().unwrap();
        let edge = ip("172.20.0.2");
        assert_eq!(client_addr(edge, "198.51.100.9", 1), ip("198.51.100.9"));
        assert_eq!(client_addr(edge, "203.0.113.1, 198.51.100.9", 1), ip("198.51.100.9"));
        assert_eq!(client_addr(edge, "198.51.100.9", 0), edge);
        assert_eq!(client_addr(edge, "", 1), edge);
        assert_eq!(client_addr(edge, "not-an-address", 1), edge);
    }

    use std::sync::{Arc, Mutex};

    use crate::hub::{AUDIO, Hub, Out, VIDEO};

    struct Rec(Arc<Mutex<Vec<Vec<u8>>>>);
    impl Out for Rec {
        fn send(&self, b: &[u8]) {
            self.0.lock().unwrap().push(b.to_vec());
        }
    }

    #[test]
    fn gates_map_capabilities_and_withheld_reaches_both_hubs() {
        let cfg = crate::config::Config::from(&[("SFU_REQUIRE_CLIENT_TOKEN".to_string(), "false".to_string())].into()).unwrap();
        let (audio, video) = (Arc::new(Hub::new(AUDIO)), Arc::new(Hub::new(VIDEO)));
        let sfu = Arc::new(crate::signal::Sfu { rooms: crate::rooms::Manager::new(false, None), cfg, audio: audio.clone(), video: Some(video.clone()), udp: None, wt: None, virtual_users: Default::default() });
        super::gate(&sfu);
        sfu.rooms.register_server("s", "secret", "s_r").unwrap();
        let caps = |c: &[&str]| crate::token::Claims { capabilities: c.iter().map(|s| s.to_string()).collect() };
        sfu.rooms.add_peer("s_r", "ca", "ua", crate::conn::Conn::detached("ca"), caps(&["speak", "video_checked", "share_screen"])).unwrap();
        sfu.rooms.add_peer("s_r", "cb", "ub", crate::conn::Conn::detached("cb"), caps(&[])).unwrap();
        let (gate_a, gate_v) = (audio.may_send.get().unwrap(), video.may_send.get().unwrap());
        assert!(gate_a("s_r", "ca", &[1, 0, 0]) && !gate_a("s_r", "cb", &[1, 0, 0]));
        sfu.rooms.set_deafened("s_r", "ua", true);
        assert!(!gate_a("s_r", "ca", &[1, 0, 0]) && gate_a("s_r", "ca", &[1, 2, 0]), "a deafened mic still went out, or its probes stopped");
        sfu.rooms.set_deafened("s_r", "ua", false);
        assert!(gate_a("s_r", "ca", &[1, 0, 0]));
        assert!(!gate_v("s_r", "ca", &[2, 0, 0]) && gate_v("s_r", "ca", &[2, 0, 1]) && gate_v("s_r", "ca", &[2, 0, 0x81]), "camera needs share_video, the rest share_screen");

        sfu.rooms.set_deafened("s_r", "ub", true);
        let (got_a, got_v) = (Arc::new(Mutex::new(vec![])), Arc::new(Mutex::new(vec![])));
        let ma = audio.join("s_r", "ca", Box::new(Rec(Arc::default())), None);
        audio.join("s_r", "cb", Box::new(Rec(got_a.clone())), None);
        let va = video.join("s_r", "ca", Box::new(Rec(Arc::default())), None);
        video.join("s_r", "cb", Box::new(Rec(got_v.clone())), None);
        let now = std::time::Instant::now();
        audio.forward(&ma, &[1, 0, 0, 0, 0, 0, 0, 0, 9], now);
        video.forward(&va, &[2, 0, 0x81, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0xaa], now);
        video.forward(&va, &[2, 0, 1, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0xaa], now);
        assert_eq!((got_a.lock().unwrap().len(), got_v.lock().unwrap().iter().map(|p| p[6]).collect::<Vec<_>>()), (0, vec![1]), "deafen didn't reach both hubs");
        let ceiling = || va.ceiling_bps.load(std::sync::atomic::Ordering::Relaxed);
        assert_eq!(ceiling(), 0);
        sfu.rooms.set_capabilities("s_r", "ua", vec!["share_screen".into(), "video_max_kbps:9223372036854775807".into()]);
        video.refresh_ceilings("s_r");
        assert_eq!(ceiling(), i64::MAX, "a new ceiling never reached the member, or a huge one overflowed");
    }

    #[test]
    fn media_joins_only_while_the_peer_is_in_the_room() {
        let cfg = crate::config::Config::from(&[("SFU_REQUIRE_CLIENT_TOKEN".to_string(), "false".to_string())].into()).unwrap();
        let (audio, video) = (Arc::new(Hub::new(AUDIO)), Arc::new(Hub::new(VIDEO)));
        let sfu = Arc::new(crate::signal::Sfu { rooms: crate::rooms::Manager::new(false, None), cfg, audio: audio.clone(), video: Some(video.clone()), udp: None, wt: None, virtual_users: Default::default() });
        super::gate(&sfu);
        sfu.rooms.register_server("s", "secret", "s_r").unwrap();
        sfu.rooms.add_peer("s_r", "ca", "ua", crate::conn::Conn::detached("ca"), Default::default()).unwrap();
        let out = || Box::new(Rec(Arc::default()));
        assert!(audio.join_checked("s_r", "ca", out(), None).is_some() && video.join_checked("s_r", "ca", out(), None).is_some());
        assert!(audio.join_checked("s_r", "stranger", out(), None).is_none() && !audio.admitted("s_r", "stranger"));
        assert!(audio.join_checked("other", "ca", out(), None).is_none(), "a ticket's room has to match the peer's");
        sfu.rooms.remove_peer("s_r", "ca");
        assert!(!audio.admitted("s_r", "ca") && !video.admitted("s_r", "ca"));
        let before = video.senders("s_r");
        assert!(video.join_checked("s_r", "ca", out(), None).is_none());
        assert_eq!(video.senders("s_r"), before, "a refused join left a member behind or replaced one");
        assert!(audio.senders("stranger").is_empty() && audio.senders("other").is_empty());
    }

    #[test]
    fn gzip_negotiation_follows_promhttp() {
        let gz = |h: &[&str]| super::accepts_gzip(h.iter().copied());
        assert_eq!(
            [gz(&[]), gz(&["gzip"]), gz(&["gzip, deflate"]), gz(&["gzip;q=0"]), gz(&["gzip, identity"]), gz(&["identity;q=0.5, gzip"]), gz(&["*"]), gz(&["br;q=1.0", "gzip;q=0.8"]), gz(&["GZIP"]), gz(&["gzip;level=1"])],
            [false, true, true, false, false, true, false, true, false, false]
        );
    }

    #[test]
    fn a_full_fd_table_or_a_dropped_connection_is_retried_like_go() {
        use std::io::{Error, ErrorKind};
        let full = Error::from_raw_os_error(if cfg!(windows) { 10024 } else { 24 });
        assert!(super::temporary(&full) && super::temporary(&ErrorKind::ConnectionAborted.into()));
        assert!(!super::temporary(&ErrorKind::InvalidInput.into()) && !super::temporary(&ErrorKind::Other.into()));
    }

    #[test]
    fn timestamps_are_rfc3339() {
        let t = super::rfc3339_now();
        assert_eq!((t.len(), &t[4..5], &t[10..11], &t[19..]), (20, "-", "T", "Z"));
    }
}
