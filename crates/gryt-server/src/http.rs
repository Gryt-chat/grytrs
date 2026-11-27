use std::collections::HashMap;
use std::convert::Infallible;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use bytes::Bytes;
use http_body_util::Full;
use hyper::body::Incoming;
use hyper::header::{HeaderValue, CONTENT_TYPE};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::{TokioIo, TokioTimer};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::handshake::derive_accept_key;
use tokio_tungstenite::tungstenite::protocol::{Role, WebSocketConfig};

use crate::auth::identity::Challenges;
use crate::auth::server_key::ServerKey;
use crate::db::{self, WriteProbe};
use crate::{Config, cors, socket, time};

/// A body that can be one buffer or a file streamed from disk.
pub(crate) type Body = http_body_util::combinators::BoxBody<Bytes, std::io::Error>;
pub(crate) type Res = Response<Body>;

pub(crate) fn full(b: impl Into<Bytes>) -> Body {
    use http_body_util::BodyExt;
    Full::new(b.into()).map_err(|never| match never {}).boxed()
}

/// /health is public and polled, so the write probe runs at most this often.
const WRITE_PROBE_INTERVAL: Duration = Duration::from_secs(30);

pub(crate) struct State {
    pub cfg: Config,
    /// None when it failed to open: the TS server still listens then, and says so on /health.
    pub db: Option<Mutex<rusqlite::Connection>>,
    probed: Mutex<(Option<Instant>, bool)>,
    pub challenges: Challenges,
    /// `clientsInfo`: who each socket has proved it is, by socket id.
    pub clients: Mutex<HashMap<String, Client>>,
    /// Every open socket, for broadcasts. Lock order: db, then clients, then sockets.
    pub sockets: Mutex<HashMap<String, socket::Conn>>,
    /// What each broadcast last sent, so an unchanged list isn't sent again.
    pub last_clients: Mutex<String>,
    pub last_members: Mutex<String>,
    pub limiter: Mutex<crate::rate::Limiter>,
    pub invite_cooldowns: Mutex<crate::cooldown::Cooldowns>,
    /// When each phone last heard about each conversation, for the push quiet window.
    pub push_sent: Mutex<HashMap<String, i64>>,
    /// Loaded on first use and kept; a failure isn't kept, so the next call tries again.
    server_key: Mutex<Option<Arc<ServerKey>>>,
    pub spam: Mutex<crate::spam::Filter>,
    /// The stop each typing indicator sends after 8 s, by user, conversation and thread.
    pub typing: Mutex<HashMap<String, tokio::task::AbortHandle>>,
    /// Device approvals still waiting, by account, then asking socket and its ticket.
    /// Calls ringing now, by conversation. In memory: a restart shouldn't ring about a call that ended.
    pub rings: Mutex<HashMap<String, crate::calls::Ring>>,
    /// The control connection to the SFU, when one is configured.
    pub sfu: OnceLock<Arc<crate::sfu::Sfu>>,
    /// socket.io's rooms, by socket: the voice channel each one hears peer events for.
    pub rooms: Mutex<HashMap<String, std::collections::HashSet<String>>>,
    /// Who was last said to be in each DM call, so only a change is sent.
    pub last_call_members: Mutex<HashMap<String, String>>,
    /// Voice held for a member whose socket went while the call carried on. The SFU decides when it dies.
    pub stash: Mutex<HashMap<String, crate::voice::Stash>>,
    /// Until when the sync waits for a member's media to come back, by member.
    pub grace: Mutex<HashMap<String, i64>>,
    /// The capabilities the SFU was last told, by room and member.
    pub caps_sent: Mutex<HashMap<String, String>>,
    /// MLS add requests waiting for a Welcome, by conversation: device, member, when.
    pub add_asks: Mutex<HashMap<String, Vec<(String, String, i64)>>>,
    pub approve_asks: Mutex<HashMap<String, Vec<(String, String)>>>,
    /// For work that outlives a handler, like lifting a timed mute.
    pub this: std::sync::OnceLock<std::sync::Weak<State>>,
}

impl State {
    pub fn server_key(&self) -> Result<Arc<ServerKey>, String> {
        let mut k = self.server_key.lock().unwrap();
        if k.is_none() {
            *k = Some(Arc::new(ServerKey::load(&self.cfg.data_dir)?));
        }
        Ok(k.clone().unwrap())
    }
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Client {
    pub seq: u64,
    pub gryt_user_id: Option<String>,
    pub server_user_id: Option<String>,
    pub nickname: Option<String>,
    pub access_token: Option<String>,
    /// Mute and deafen belong to the user, so join and restore copy them from the row.
    pub is_server_muted: bool,
    pub is_server_deafened: bool,
    /// `refreshClientPermissions`: who may receive what. Delivery only; nothing authorises on it.
    pub permissions: Option<Vec<crate::permissions::Permission>>,
    /// A random palette name per connection, as TS gives one.
    pub color: &'static str,
    pub voice: Voice,
    /// `latencyStats`, from `voice:latency:report`.
    pub latency: Option<Value>,
    /// `appInBackground`, from `push:presence`: a phone in a pocket gets pushed.
    pub app_in_background: bool,
    /// Held on the connection, not stored: it stops being true when the app closes.
    pub activity: Option<String>,
    pub rich_activity: Option<Value>,
}

/// The connection's voice state, as `voice.rs` keeps it.
#[derive(Debug, Clone, Default)]
pub(crate) struct Voice {
    pub is_muted: bool,
    pub is_deafened: bool,
    pub is_afk: bool,
    pub stream_id: String,
    pub has_joined_channel: bool,
    pub voice_channel_id: String,
    pub is_connected_to_voice: bool,
    pub camera_enabled: bool,
    pub camera_stream_id: String,
    pub screen_share_enabled: bool,
    pub screen_share_video_stream_id: String,
    pub screen_share_audio_stream_id: String,
    pub screen_shares: Vec<Value>,
}

/// Accepts until the listener fails for good. Bind it yourself, so an embedding
/// app can pick port 0 and read back what it got.
pub async fn serve(listener: TcpListener, cfg: Config, db: Option<rusqlite::Connection>) -> std::io::Result<()> {
    let cfg = Arc::new(State { cfg, db: db.map(Mutex::new), probed: Mutex::new((None, true)), challenges: Challenges::default(), clients: Mutex::default(), sockets: Mutex::default(), last_clients: Mutex::default(), last_members: Mutex::default(), limiter: Mutex::default(), invite_cooldowns: Mutex::default(), push_sent: Mutex::default(), server_key: Mutex::default(), spam: Mutex::default(), typing: Mutex::default(), approve_asks: Mutex::default(), rings: Mutex::default(), sfu: OnceLock::new(), rooms: Mutex::default(), last_call_members: Mutex::default(), stash: Mutex::default(), grace: Mutex::default(), caps_sent: Mutex::default(), add_asks: Mutex::default(), this: Default::default() });
    let _ = cfg.this.set(Arc::downgrade(&cfg));
    crate::diagnostics::mark_start();
    if cfg.cfg.rate_limits_off {
        eprintln!("{}", if cfg.cfg.production { "Rate limits can't be turned off with NODE_ENV=production." } else { "Rate limits are off. Only for a dev server." });
    }
    if let Some(db) = &cfg.db {
        let c = &cfg.cfg;
        let seeded = crate::db::members::seed_server_config(&db.lock().unwrap(), crate::time::now_ms(), c.display_name.as_deref(), c.description.as_deref(), c.discoverable);
        if let Err(e) = seeded {
            eprintln!("Failed to create the server config: {e}");
        }
        crate::mdns::start(c, &db.lock().unwrap());
    }
    crate::plugins::start(Arc::downgrade(&cfg));
    crate::sfu::start(&cfg);
    crate::media::start(&cfg);
    crate::upload_post::start();
    crate::link_preview::start();
    crate::emoji_queue::start(&cfg);
    crate::mls_retention::start(&cfg);
    crate::management::start(&cfg);
    crate::metrics::start();
    crate::discord::bridge::start(&cfg);
    crate::discord_import::resume(&cfg);
    crate::link_history::clear_on_start(&cfg);
    loop {
        let (stream, peer) = match listener.accept().await {
            Ok(pair) => pair,
            // Out of file descriptors and the like: wait rather than spin or exit.
            Err(_) => {
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            }
        };
        let cfg = cfg.clone();
        tokio::spawn(async move {
            let svc = service_fn(move |req| {
                let cfg = cfg.clone();
                async move { Ok::<_, Infallible>(route(req, &cfg, peer).await) }
            });
            let _ = http1::Builder::new()
                .timer(TokioTimer::new())
                .header_read_timeout(Duration::from_secs(30))
                .serve_connection(TokioIo::new(stream), svc)
                .with_upgrades()
                .await;
        });
    }
}

fn header<'a>(req: &'a Request<Incoming>, name: &str) -> Option<&'a str> {
    req.headers().get(name).and_then(|v| v.to_str().ok())
}

pub(crate) fn json(status: StatusCode, body: &Value) -> Res {
    let text = body.to_string();
    let tag = etag(text.as_bytes());
    let mut res = Response::new(full(text));
    *res.status_mut() = status;
    res.headers_mut().insert(CONTENT_TYPE, HeaderValue::from_static("application/json; charset=utf-8"));
    res.headers_mut().insert("etag", HeaderValue::from_str(&tag).expect("base64 and hex"));
    res
}

/// Express's weak ETag on every `res.send`: the length in hex and a cut SHA-1.
pub(crate) fn etag(body: &[u8]) -> String {
    use base64::Engine;
    use sha1::Digest;
    let hash = base64::engine::general_purpose::STANDARD.encode(sha1::Sha1::digest(body));
    format!("W/\"{:x}-{}\"", body.len(), &hash[..27])
}

/// `req.fresh` for a GET or HEAD whose 2xx JSON matches the request's validators: a 304.
fn conditional(method: &Method, none_match: Option<&str>, modified_since: bool, cache_control: Option<&str>, mut res: Res) -> Res {
    let tag = res.headers().get("etag").and_then(|v| v.to_str().ok()).filter(|t| t.starts_with("W/")).map(String::from);
    let (Some(tag), true) = (tag, matches!(*method, Method::GET | Method::HEAD) && res.status().is_success()) else { return res };
    if none_match.is_none() && !modified_since {
        return res;
    }
    // `/(?:^|,)\s*?no-cache\s*?(?:,|$)/`
    if cache_control.is_some_and(|c| c.split(',').any(|part| crate::js::trim(part) == "no-cache")) {
        return res;
    }
    if let Some(m) = none_match.filter(|m| *m != "*") {
        let hit = m.split(',').map(|t| t.trim_start_matches(' ').trim_end_matches(' ')).any(|t| t == tag || format!("W/{t}") == tag || format!("W/{tag}") == t);
        if !hit {
            return res;
        }
    }
    // JSON carries no Last-Modified, so a date to compare with is always stale.
    if modified_since {
        return res;
    }
    *res.status_mut() = StatusCode::NOT_MODIFIED;
    *res.body_mut() = full(Bytes::new());
    for h in ["content-type", "content-length", "transfer-encoding"] {
        res.headers_mut().remove(h);
    }
    res
}

async fn route(req: Request<Incoming>, state: &Arc<State>, peer: std::net::SocketAddr) -> Res {
    let (method, path, began) = (req.method().clone(), req.uri().path().to_string(), std::time::Instant::now());
    let res = with_validators(req, |req| route_inner(req, state, peer)).await;
    let how = res.extensions().get::<crate::metrics::Counted>();
    if method != Method::OPTIONS && !matches!(how, Some(crate::metrics::Counted::Not)) {
        crate::metrics::observe(&method, crate::metrics::label(&method, &path, how), res.status(), began.elapsed());
    }
    res
}

/// Express's freshness check around a handler: its 2xx JSON becomes a 304 when the tags match.
pub(crate) async fn with_validators<F: std::future::Future<Output = Res>>(req: Request<Incoming>, handler: impl FnOnce(Request<Incoming>) -> F) -> Res {
    let method = req.method().clone();
    let none_match = header(&req, "if-none-match").map(String::from);
    let modified_since = header(&req, "if-modified-since").is_some_and(|v| !v.is_empty());
    let cache_control = header(&req, "cache-control").map(String::from);
    let res = handler(req).await;
    conditional(&method, none_match.as_deref().filter(|v| !v.is_empty()), modified_since, cache_control.as_deref(), res)
}

/// The routes that wait on something go here; the rest answer at once.
async fn route_inner(req: Request<Incoming>, state: &Arc<State>, peer: std::net::SocketAddr) -> Res {
    if req.method() != Method::OPTIONS
        && let Some(mut res) = limit(&req, state, peer)
    {
        cors::apply(res.headers_mut(), header(&req, "origin"), &state.cfg.cors_origins, header(&req, "host"));
        return res;
    }
    let raw = req.uri().path().trim_end_matches('/').to_string();
    // Express matches the route without case; the id keeps its own.
    let id = raw.get(..19).filter(|p| p.eq_ignore_ascii_case("/api/uploads/files/")).map(|_| &raw[19..]).filter(|id| !id.is_empty() && !id.contains('/'));
    if let Some(id) = id
        && matches!(req.method(), &Method::GET | &Method::HEAD)
    {
        let origin = header(&req, "origin").map(String::from);
        let host = header(&req, "host").map(String::from);
        let range = header(&req, "range").map(String::from);
        let head = req.method() == Method::HEAD;
        let mut res = crate::uploads::read(state.clone(), percent_decode(id), req.uri().query().map(String::from), host.clone().unwrap_or("unknown".into()), range, head).await;
        cors::apply(res.headers_mut(), origin.as_deref(), &state.cfg.cors_origins, host.as_deref());
        return res;
    }
    if req.method() != Method::OPTIONS
        && let Some(rest) = mounted(req.uri().path(), "/api/emojis").map(String::from)
    {
        let origin = header(&req, "origin").map(String::from);
        let host = header(&req, "host").map(String::from);
        let mut res = crate::emojis::route(state, req, &rest).await;
        cors::apply(res.headers_mut(), origin.as_deref(), &state.cfg.cors_origins, host.as_deref());
        return res;
    }
    if req.method() != Method::OPTIONS
        && let Some(rest) = mounted(req.uri().path(), "/api/discord/bridge").map(String::from)
    {
        let origin = header(&req, "origin").map(String::from);
        let host = header(&req, "host").map(String::from);
        let mut res = crate::discord::route::route(state, req, &rest).await;
        cors::apply(res.headers_mut(), origin.as_deref(), &state.cfg.cors_origins, host.as_deref());
        return res;
    }
    if matches!(req.method(), &Method::GET | &Method::HEAD)
        && let Some(rest) = mounted(req.uri().path(), "/api/discord/avatar").map(String::from)
    {
        let origin = header(&req, "origin").map(String::from);
        let host = header(&req, "host").map(String::from);
        let mut res = crate::discord::avatar::route(state, &rest, req.method() == Method::HEAD).await;
        cors::apply(res.headers_mut(), origin.as_deref(), &state.cfg.cors_origins, host.as_deref());
        return res;
    }
    if req.method() != Method::OPTIONS
        && let Some(rest) = mounted(req.uri().path(), "/api/discord/people").map(String::from)
    {
        let origin = header(&req, "origin").map(String::from);
        let host = header(&req, "host").map(String::from);
        let mut res = crate::discord::route::people_route(state, req, &rest).await;
        cors::apply(res.headers_mut(), origin.as_deref(), &state.cfg.cors_origins, host.as_deref());
        return res;
    }
    if req.method() != Method::OPTIONS
        && let Some(rest) = mounted(req.uri().path(), "/api/discord/link").map(String::from)
    {
        let origin = header(&req, "origin").map(String::from);
        let host = header(&req, "host").map(String::from);
        let mut res = crate::discord::route::link(state, req, &rest).await;
        cors::apply(res.headers_mut(), origin.as_deref(), &state.cfg.cors_origins, host.as_deref());
        return res;
    }
    if req.method() != Method::OPTIONS
        && let Some(rest) = mounted(req.uri().path(), "/api/imports/discord").map(String::from)
    {
        let origin = header(&req, "origin").map(String::from);
        let host = header(&req, "host").map(String::from);
        let mut res = crate::discord_import::route(state, req, &rest).await;
        cors::apply(res.headers_mut(), origin.as_deref(), &state.cfg.cors_origins, host.as_deref());
        return res;
    }
    if req.method() != Method::OPTIONS
        && let Some(rest) = mounted(req.uri().path(), "/api/link-history").map(String::from)
    {
        let origin = header(&req, "origin").map(String::from);
        let host = header(&req, "host").map(String::from);
        let mut res = crate::link_history::route(state, req, &rest).await;
        cors::apply(res.headers_mut(), origin.as_deref(), &state.cfg.cors_origins, host.as_deref());
        return res;
    }
    if req.method() != Method::OPTIONS
        && let Some(rest) = mounted(req.uri().path(), "/api/webhooks").map(String::from)
    {
        let origin = header(&req, "origin").map(String::from);
        let host = header(&req, "host").map(String::from);
        let mut res = crate::webhooks::route(state, req, &rest).await;
        cors::apply(res.headers_mut(), origin.as_deref(), &state.cfg.cors_origins, host.as_deref());
        return res;
    }
    if matches!(*req.method(), Method::GET | Method::HEAD)
        && let Some(rest) = mounted(req.uri().path(), "/api/link-preview").map(|r| r.trim_end_matches('/').to_string())
    {
        let origin = header(&req, "origin").map(String::from);
        let host = header(&req, "host").map(String::from);
        let at = host.clone().unwrap_or("unknown".into());
        let image = rest.get(..7).filter(|p| p.eq_ignore_ascii_case("/image/")).map(|_| &rest[7..]).filter(|id| !id.is_empty() && !id.contains('/'));
        let mut res = if rest.is_empty() {
            crate::link_preview::get(state, header(&req, "authorization"), &at, req.uri().query(), &request_ip(&req, state, peer)).await
        } else if let Some(id) = image {
            crate::link_preview::image(state, &percent_decode(id), &at, req.uri().query()).await
        } else {
            cannot(req.method(), req.uri().path())
        };
        cors::apply(res.headers_mut(), origin.as_deref(), &state.cfg.cors_origins, host.as_deref());
        return res;
    }
    if matches!(*req.method(), Method::GET | Method::HEAD)
        && mounted(req.uri().path(), "/api/oembed").is_some_and(|rest| rest.is_empty() || rest == "/")
    {
        let origin = header(&req, "origin").map(String::from);
        let host = header(&req, "host").map(String::from);
        let mut res = crate::oembed::get(state, header(&req, "authorization"), host.as_deref().unwrap_or("unknown"), req.uri().query()).await;
        cors::apply(res.headers_mut(), origin.as_deref(), &state.cfg.cors_origins, host.as_deref());
        return res;
    }
    if matches!(*req.method(), Method::GET | Method::HEAD)
        && mounted(req.uri().path(), "/api/media/metadata").is_some_and(|rest| rest.is_empty() || rest == "/")
    {
        let origin = header(&req, "origin").map(String::from);
        let host = header(&req, "host").map(String::from);
        let mut res = crate::media_metadata::get(state, header(&req, "authorization"), host.as_deref().unwrap_or("unknown"), req.uri().query()).await;
        cors::apply(res.headers_mut(), origin.as_deref(), &state.cfg.cors_origins, host.as_deref());
        return res;
    }
    if req.method() == Method::POST && mounted(req.uri().path(), "/api/server").is_some_and(|rest| rest.trim_end_matches('/').eq_ignore_ascii_case("/icon")) {
        let origin = header(&req, "origin").map(String::from);
        let host = header(&req, "host").map(String::from);
        let mut res = crate::server_icon::post(state.clone(), req, host.clone().unwrap_or("unknown".into())).await;
        cors::apply(res.headers_mut(), origin.as_deref(), &state.cfg.cors_origins, host.as_deref());
        return res;
    }
    let upload = (req.method() == Method::POST).then(|| mounted(req.uri().path(), "/api/uploads")).flatten().map(|rest| rest.trim_end_matches('/').to_ascii_lowercase());
    if let Some(rest) = upload {
        use crate::upload_media::Purpose;
        let purpose = match rest.as_str() {
            "" => None,
            "/avatar" => Some(Purpose::Avatar),
            "/banner" => Some(Purpose::Banner),
            "/group-icon" => Some(Purpose::Group),
            "/webhook-avatar" => Some(Purpose::Webhook),
            _ => return handle(req, state, peer),
        };
        let origin = header(&req, "origin").map(String::from);
        let host = header(&req, "host").map(String::from);
        let at = host.clone().unwrap_or("unknown".into());
        let mut res = match purpose {
            None => crate::upload_post::post(state.clone(), req, at).await,
            Some(p) => crate::upload_media::post(state.clone(), req, at, p).await,
        };
        cors::apply(res.headers_mut(), origin.as_deref(), &state.cfg.cors_origins, host.as_deref());
        return res;
    }
    handle(req, state, peer)
}

/// `requestIp`: through `GRYT_TRUSTED_PROXY_HOPS`, as the socket's address is.
fn request_ip(req: &Request<Incoming>, state: &State, peer: std::net::SocketAddr) -> String {
    let forwarded = req.headers().get_all("x-forwarded-for").iter().filter_map(|v| v.to_str().ok()).collect::<Vec<_>>().join(",");
    crate::address::client_ip(&peer.ip().to_string(), &forwarded, state.cfg.trusted_proxy_hops)
}

/// Whether `path` is under Express's mount `at`: the prefix, without case, then `/` or the end.
pub(crate) fn mounted<'a>(path: &'a str, at: &str) -> Option<&'a str> {
    path.get(..at.len()).filter(|p| p.eq_ignore_ascii_case(at)).map(|_| &path[at.len()..]).filter(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// The limits Express puts in front of the routers, in its order.
fn limit(req: &Request<Incoming>, state: &State, peer: std::net::SocketAddr) -> Option<Res> {
    let path = req.uri().path();
    let mount = ["/api/uploads/files", "/api/uploads", "/api/messages", "/api/members", "/api/imports/discord", "/api/discord/bridge", "/api/discord/link", "/api/discord/people", "/api/discord/avatar", "/api/media/metadata", "/api/oembed", "/api/emojis", "/api/link-history", "/api/server"]
        .into_iter()
        .find(|m| mounted(path, m).is_some());
    let res = limit_by_mount(req, state, peer)?;
    Some(match mount {
        Some(m) => crate::metrics::mark(res, crate::metrics::Counted::Within(m)),
        None => res,
    })
}

fn limit_by_mount(req: &Request<Incoming>, state: &State, peer: std::net::SocketAddr) -> Option<Res> {
    let path = req.uri().path();
    let ip = || request_ip(req, state, peer);
    if mounted(path, "/api/uploads/files").is_some()
        && let Some(res) = crate::api::limited(state, &ip(), "http:file", &crate::api::FILE)
    {
        return Some(res);
    }
    // Reads and writes share a mount; Express skips the write budget on what starts `/files`.
    if mounted(path, "/api/uploads").is_some_and(|rest| !rest.starts_with("/files")) {
        return crate::api::limited(state, &ip(), "http:upload", &crate::api::CHAT_UPLOAD);
    }
    if mounted(path, "/api/messages").is_some() || mounted(path, "/api/members").is_some() || mounted(path, "/api/imports/discord").is_some() || mounted(path, "/api/discord/bridge").is_some() || mounted(path, "/api/discord/link").is_some() || mounted(path, "/api/discord/people").is_some() {
        return crate::api::limited(state, &ip(), "http:api", &crate::api::API);
    }
    let get = matches!(req.method(), &Method::GET | &Method::HEAD);
    if mounted(path, "/api/discord/avatar").is_some() {
        return crate::api::limited(state, &ip(), "http:public", &crate::api::PUBLIC);
    }
    if mounted(path, "/api/media/metadata").is_some() || mounted(path, "/api/oembed").is_some() {
        return crate::api::limited(state, &ip(), "http:outbound", &crate::api::OUTBOUND);
    }
    if mounted(path, "/api/emojis").is_some() {
        return if req.method() == Method::GET {
            crate::api::limited(state, &ip(), "http:emoji:read", &crate::api::API)
        } else {
            crate::api::limited(state, &ip(), "http:emoji:write", &crate::api::EMOJI_WRITE)
        };
    }
    if mounted(path, "/api/link-history").is_some() {
        return crate::api::limited(state, &ip(), "http:link-history", &crate::api::LINK_HISTORY);
    }
    if mounted(path, "/api/server").is_some() {
        return crate::api::limited(state, &ip(), "http:server", &crate::api::UPLOAD);
    }
    let trimmed = path.trim_end_matches('/');
    if get && (trimmed.eq_ignore_ascii_case("/info") || trimmed.eq_ignore_ascii_case("/icon")) {
        return crate::api::limited(state, &ip(), "http:public", &crate::api::PUBLIC);
    }
    None
}

/// `%XX` decoding, as Express decodes a route parameter.
pub(crate) fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| s.get(i + 1..i + 3)).flatten().and_then(|h| u8::from_str_radix(h, 16).ok());
        match hex {
            Some(v) => {
                out.push(v);
                i += 3;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn handle(mut req: Request<Incoming>, state: &Arc<State>, peer: std::net::SocketAddr) -> Res {
    let cfg = &state.cfg;
    if req.uri().path().starts_with("/socket.io/") {
        return socket_io(&mut req, state.clone(), peer);
    }
    let origin = header(&req, "origin").map(String::from);
    let host = header(&req, "host").map(String::from);
    // Express matches without case or a trailing slash.
    let path = req.uri().path().trim_end_matches('/').to_ascii_lowercase();
    let raw = req.uri().path();
    let auth = header(&req, "authorization");
    let at = host.as_deref().unwrap_or("unknown");
    let mounted_rest = |at: &str| mounted(raw, at).map(String::from);
    let options = req.method() == Method::OPTIONS;
    let mut res = if options {
        route_table(&req, state, &path, host.as_deref())
    } else if let Some(rest) = mounted_rest("/api/members") {
        crate::rest::members(state, auth, at, req.method(), &rest)
    } else if let Some(rest) = mounted_rest("/api/messages") {
        crate::rest::messages(state, auth, at, req.method(), &rest, req.uri().query())
    } else {
        route_table(&req, state, &path, host.as_deref())
    };
    cors::apply(res.headers_mut(), origin.as_deref(), &cfg.cors_origins, host.as_deref());
    if path == "/info" {
        res.headers_mut().insert("access-control-allow-origin", HeaderValue::from_static("*"));
    }
    res
}

fn route_table(req: &Request<Incoming>, state: &Arc<State>, path: &str, host: Option<&str>) -> Res {
    match (req.method(), path) {
        (&Method::OPTIONS, _) => {
            let mut r = Response::new(full(Bytes::new()));
            *r.status_mut() = StatusCode::NO_CONTENT;
            r
        }
        (&Method::GET | &Method::HEAD, "/health") => health(state),
        (&Method::GET | &Method::HEAD, "/info") => info(state, header(req, "authorization"), host),
        (&Method::GET | &Method::HEAD, "/icon") => crate::server_icon::get(state, header(req, "if-none-match")),
        (&Method::DELETE, "/api/server/icon") => crate::server_icon::delete(state, header(req, "authorization"), host.unwrap_or("unknown")),
        (&Method::DELETE, "/api/uploads/avatar") => crate::uploads::delete_avatar(state, header(req, "authorization"), host.unwrap_or("unknown")),
        (&Method::DELETE, "/api/uploads/banner") => crate::uploads::delete_banner(state, header(req, "authorization"), host.unwrap_or("unknown")),
        _ => cannot(req.method(), req.uri().path()),
    }
}

/// Express's own 404, from `finalhandler`: "Cannot GET /path" as a small HTML page.
pub(crate) fn cannot(method: &Method, path: &str) -> Res {
    let b = path.as_bytes();
    let mut url = String::new();
    for (i, &c) in b.iter().enumerate() {
        let hex2 = |j: usize| b.get(j).is_some_and(u8::is_ascii_hexdigit);
        let ok = matches!(c, 0x21 | 0x23..=0x3B | 0x3D | 0x3F..=0x5F | 0x61..=0x7A | 0x7C | 0x7E) && (c != b'%' || (hex2(i + 1) && hex2(i + 2)));
        if ok { url.push(c as char) } else { url.push_str(&format!("%{c:02X}")) }
    }
    error_page(method, StatusCode::NOT_FOUND, &format!("Cannot {method} {url}"))
}

/// finalhandler's page: an unmatched route, or an error no handler took.
pub(crate) fn error_page(method: &Method, status: StatusCode, msg: &str) -> Res {
    let escaped: String = msg.chars().map(|c| match c { '&' => "&amp;".into(), '<' => "&lt;".into(), '>' => "&gt;".into(), '"' => "&quot;".into(), '\'' => "&#39;".into(), c => c.to_string() }).collect();
    let body = format!("<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<title>Error</title>\n</head>\n<body>\n<pre>{escaped}</pre>\n</body>\n</html>\n");
    let len = body.len();
    let mut res = Response::new(full(if method == Method::HEAD { String::new() } else { body }));
    *res.status_mut() = status;
    let h = res.headers_mut();
    h.insert("content-security-policy", HeaderValue::from_static("default-src 'none'"));
    h.insert("x-content-type-options", HeaderValue::from_static("nosniff"));
    h.insert(CONTENT_TYPE, HeaderValue::from_static("text/html; charset=utf-8"));
    h.insert("content-length", HeaderValue::from(len));
    res
}

/// Used by the Docker healthcheck, so a database we can't write answers 503.
fn health(state: &State) -> Res {
    let mut body = json!({
        "status": "healthy",
        "service": "signaling-server",
        "serverName": state.cfg.server_name.as_deref().unwrap_or("unknown"),
        "timestamp": time::iso_now(),
    });
    let unhealthy = match &state.db {
        None => Some("init failed"),
        Some(conn) => (!writable(state, conn)).then_some("not writable"),
    };
    let Some(detail) = unhealthy else { return json(StatusCode::OK, &body) };
    body["status"] = json!("unhealthy");
    body["reason"] = json!("database");
    body["detail"] = json!(detail);
    json(StatusCode::SERVICE_UNAVAILABLE, &body)
}

fn writable(state: &State, conn: &Mutex<rusqlite::Connection>) -> bool {
    let mut probed = state.probed.lock().unwrap_or_else(|e| e.into_inner());
    if probed.0.is_some_and(|at| at.elapsed() < WRITE_PROBE_INTERVAL) {
        return probed.1;
    }
    probed.0 = Some(Instant::now());
    let result = db::probe_write(&conn.lock().unwrap_or_else(|e| e.into_inner()));
    // Busy means another process is writing, so the file works; keep the last answer.
    if result != WriteProbe::Busy {
        let now = result == WriteProbe::Ok;
        if probed.1 && !now {
            eprintln!("SQLite database can't be written. Check that the data folder and gryt.db belong to the user the server runs as.");
        } else if !probed.1 && now {
            eprintln!("SQLite database is writable again");
        }
        probed.1 = now;
    }
    probed.1
}

/// The TS server's answer when it can't read its config, which is all there is before slice 2.
/// `^Bearer\s+(.+)$` without case, trimmed.
pub(crate) fn bearer(header: Option<&str>) -> Option<&str> {
    let h = header?;
    let rest = h.get(..6).filter(|p| p.eq_ignore_ascii_case("bearer")).map(|_| &h[6..])?;
    let token = crate::js::trim(rest);
    (token.len() < rest.len() && rest.starts_with(|c: char| crate::js::trim(c.encode_utf8(&mut [0; 4])).is_empty()) && !token.is_empty())
        .then_some(token)
}

/// Open to anybody, for the add-server flow, so it falls back to the stricter
/// answer when the config can't be read.
fn info(state: &State, auth: Option<&str>, host: Option<&str>) -> Res {
    let cfg = &state.cfg;
    let db = state.db.as_ref().map(|d| d.lock().unwrap());
    let row = db.as_ref().and_then(|db| db::members::server_config(db).ok().flatten());
    let now = time::now_ms() / 1000;
    let member = row.as_ref().is_some_and(|row| {
        bearer(auth)
            .and_then(|t| crate::auth::tokens::verify_access_token(t, &cfg.jwt_secret, now, true))
            .is_some_and(|p| p.server_host == host.unwrap_or("unknown") && p.token_version == row.token_version)
    });
    if row.as_ref().is_some_and(|r| !r.discoverable) && !member {
        return json(StatusCode::NOT_FOUND, &json!({ "error": "not_found" }));
    }
    let pick = |db_value: Option<&String>, env: &Option<String>, default: &str| {
        db_value.filter(|v| !v.is_empty()).or(env.as_ref()).map_or(default.to_string(), Clone::clone)
    };
    let count = db.as_ref().and_then(|db| db::members::registered_user_count(db).ok()).unwrap_or(0);
    let mut body = json!({
        "serverId": cfg.instance_id,
        "name": pick(row.as_ref().and_then(|r| r.display_name.as_ref()), &cfg.server_name, "Unknown Server"),
        "description": pick(row.as_ref().and_then(|r| r.description.as_ref()), &cfg.description, "A Gryt server"),
        "members": count.to_string(),
    });
    if member {
        body["version"] = cfg.server_version.clone().into();
    }
    body["lanOpen"] = row.as_ref().is_some_and(|r| r.lan_open).into();
    body["identityTiers"] = json!(cfg.identity_tiers);
    body["joinPolicy"] = row.as_ref().map_or("invite", |r| r.join_policy).into();
    body["linkHistory"] = (!cfg.uploads_disabled && row.as_ref().is_none_or(|r| r.link_history_enabled)).into();
    json(StatusCode::OK, &body)
}

/// engine.io's own error answers: JSON for a plain request, a raw 400 for an upgrade.
fn engine_error(upgrade: bool, code: u8, message: &str) -> Res {
    if upgrade {
        let mut res = Response::new(full(message.to_string()));
        *res.status_mut() = StatusCode::BAD_REQUEST;
        res.headers_mut().insert(CONTENT_TYPE, HeaderValue::from_static("text/html"));
        res.headers_mut().insert("connection", HeaderValue::from_static("close"));
        return res;
    }
    let status = if code == 4 { StatusCode::FORBIDDEN } else { StatusCode::BAD_REQUEST };
    json(status, &json!({ "code": code, "message": message }))
}

fn socket_io(req: &mut Request<Incoming>, state: Arc<State>, peer: std::net::SocketAddr) -> Res {
    let cfg = &state.cfg;
    let upgrade = header(req, "upgrade").is_some_and(|u| u.eq_ignore_ascii_case("websocket"));
    let query: Vec<(&str, &str)> = req
        .uri()
        .query()
        .unwrap_or("")
        .split('&')
        .filter_map(|kv| kv.split_once('='))
        .collect();
    let param = |k: &str| query.iter().find(|(key, _)| *key == k).map(|(_, v)| *v);

    // shortcut: no polling transport, since every Gryt client connects with websocket only.
    if param("transport") != Some("websocket") {
        return engine_error(upgrade, 0, "Transport unknown");
    }
    if param("EIO") != Some("4") {
        return engine_error(upgrade, 5, "Unsupported protocol version");
    }
    if param("sid").is_some() {
        return engine_error(upgrade, 1, "Session ID unknown");
    }
    if req.method() != Method::GET {
        return engine_error(upgrade, 2, "Bad handshake method");
    }
    if !upgrade {
        return engine_error(false, 3, "Bad request");
    }
    // No origin at all is a non-browser client: a bot, curl, the SFU.
    if let Some(origin) = header(req, "origin")
        && !cors::origin_allowed(origin, &cfg.cors_origins, header(req, "host"))
    {
        return engine_error(true, 4, &format!("CORS origin not allowed: {origin}"));
    }
    let Some(key) = header(req, "sec-websocket-key").filter(|_| header(req, "sec-websocket-version") == Some("13"))
    else {
        return engine_error(true, 3, "Bad request");
    };
    let accept = derive_accept_key(key.as_bytes());
    let host = (header(req, "host").map(String::from), header(req, "user-agent").map(String::from));
    let forwarded = req.headers().get_all("x-forwarded-for").iter().filter_map(|v| v.to_str().ok()).collect::<Vec<_>>().join(",");
    let hops = state.cfg.trusted_proxy_hops;
    let from = (crate::address::client_ip(&peer.ip().to_string(), &forwarded, hops), crate::address::is_own(&forwarded, hops));

    let on_upgrade = hyper::upgrade::on(req);
    tokio::spawn(async move {
        let Ok(upgraded) = on_upgrade.await else { return };
        let config = WebSocketConfig::default().max_message_size(Some(socket::MAX_PAYLOAD)).max_frame_size(Some(socket::MAX_PAYLOAD));
        let ws = WebSocketStream::from_raw_socket(TokioIo::new(upgraded), Role::Server, Some(config)).await;
        socket::run(ws, host, from, state).await;
    });

    let mut res = Response::new(full(Bytes::new()));
    *res.status_mut() = StatusCode::SWITCHING_PROTOCOLS;
    let h = res.headers_mut();
    h.insert("upgrade", HeaderValue::from_static("websocket"));
    h.insert("connection", HeaderValue::from_static("Upgrade"));
    h.insert("sec-websocket-accept", HeaderValue::from_str(&accept).expect("base64 is a valid header"));
    res
}
