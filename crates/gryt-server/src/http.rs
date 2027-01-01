use std::collections::HashMap;
use std::convert::Infallible;
use std::sync::{Arc, OnceLock};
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
use crate::lock::Mutex;
use crate::{Config, cors, socket, time};

pub(crate) type Body = http_body_util::combinators::BoxBody<Bytes, std::io::Error>;
pub(crate) type Res = Response<Body>;

pub(crate) fn full(b: impl Into<Bytes>) -> Body {
    use http_body_util::BodyExt;
    Full::new(b.into()).map_err(|never| match never {}).boxed()
}

const BODY_IDLE: Duration = Duration::from_secs(60);

// A slow upload may take as long as it likes while some of it keeps arriving.
pub(crate) async fn next_frame<B: hyper::body::Body<Data = Bytes> + Unpin>(body: &mut B) -> Option<Result<hyper::body::Frame<Bytes>, ()>> {
    use http_body_util::BodyExt;
    tokio::time::timeout(BODY_IDLE, body.frame()).await.map_or(Some(Err(())), |f| f.map(|r| r.map_err(drop)))
}

const WRITE_PROBE_INTERVAL: Duration = Duration::from_secs(30);

pub(crate) struct State {
    pub(crate) browser_files: crate::browser_files::Handoffs,
    pub(crate) browser_page: crate::browser_page::Relays,
    pub(crate) browser: crate::browser::Shared,
    pub cfg: Config,
    pub db: Option<Mutex<rusqlite::Connection>>,
    probed: Mutex<(Option<Instant>, bool)>,
    pub challenges: Challenges,
    pub clients: Mutex<HashMap<String, Client>>,
    pub sockets: Mutex<HashMap<String, socket::Conn>>,
    pub last_clients: Mutex<HashMap<String, String>>,
    pub last_members: Mutex<HashMap<String, String>>,
    pub clients_paced: Mutex<crate::members::Paced>,
    pub members_paced: Mutex<crate::members::Paced>,
    pub limiter: Mutex<crate::rate::Limiter>,
    pub invite_cooldowns: Mutex<crate::cooldown::Cooldowns>,
    pub push_sent: Mutex<HashMap<String, i64>>,
    server_key: Mutex<Option<Arc<ServerKey>>>,
    pub spam: Mutex<crate::spam::Filter>,
    pub typing: Mutex<HashMap<String, tokio::task::AbortHandle>>,
    pub drafts: Mutex<HashMap<String, crate::readme_draft::Draft>>,
    pub rings: Mutex<HashMap<String, crate::calls::Ring>>,
    pub sfu: OnceLock<Arc<crate::sfu::Sfu>>,
    pub rooms: Mutex<HashMap<String, std::collections::HashSet<String>>>,
    pub last_call_members: Mutex<HashMap<String, String>>,
    pub voice_since: Mutex<HashMap<String, i64>>,
    pub stash: Mutex<HashMap<String, crate::voice::Stash>>,
    pub grace: Mutex<HashMap<String, i64>>,
    pub caps_sent: Mutex<HashMap<String, String>>,
    pub unrecognised: Mutex<HashMap<String, i64>>,
    pub add_asks: Mutex<HashMap<String, Vec<(String, String, i64)>>>,
    pub approve_asks: Mutex<HashMap<String, Vec<(String, String)>>>,
    pub messages: Mutex<crate::message_cache::Cache>,
    pub theme_art: Arc<tokio::sync::Semaphore>,
    pub this: std::sync::OnceLock<std::sync::Weak<State>>,
    pub setup_code: Mutex<Option<String>>,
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
    pub is_server_muted: bool,
    pub is_server_deafened: bool,
    pub permissions: Option<Vec<crate::permissions::Permission>>,
    pub color: &'static str,
    pub voice: Voice,
    pub latency: Option<Value>,
    pub app_in_background: bool,
    // Asked for only who changes, among the members and in calls, after the whole lists once.
    pub only_changes: bool,
    pub message_requests: bool,
    pub activity: Option<String>,
    pub rich_activity: Option<Value>,
    pub browser: bool,
}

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

impl State {
    pub(crate) fn new(cfg: Config, db: Option<rusqlite::Connection>) -> State {
        State { browser_files: Default::default(), browser_page: Default::default(), browser: Default::default(), cfg, db: db.map(Mutex::new), probed: Mutex::new((None, true)), challenges: Challenges::default(), clients: Mutex::default(), sockets: Mutex::default(), last_clients: Mutex::default(), last_members: Mutex::default(), clients_paced: Mutex::default(), members_paced: Mutex::default(), limiter: Mutex::default(), invite_cooldowns: Mutex::default(), push_sent: Mutex::default(), server_key: Mutex::default(), spam: Mutex::default(), typing: Mutex::default(), drafts: Mutex::default(), approve_asks: Mutex::default(), rings: Mutex::default(), sfu: OnceLock::new(), rooms: Mutex::default(), last_call_members: Mutex::default(), voice_since: Mutex::default(), stash: Mutex::default(), grace: Mutex::default(), caps_sent: Mutex::default(), unrecognised: Mutex::default(), add_asks: Mutex::default(), messages: Mutex::default(), theme_art: Arc::new(tokio::sync::Semaphore::new(crate::theme_art::AT_ONCE)), this: Default::default(), setup_code: Mutex::default() }
    }
}

pub async fn serve(listener: TcpListener, mut cfg: Config, db: Option<rusqlite::Connection>) -> std::io::Result<()> {
    cfg.load_jwt_secret().map_err(std::io::Error::other)?;
    let cfg = Arc::new(State::new(cfg, db));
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
        crate::join::offer_setup_code(&cfg, &db.lock().unwrap());
        crate::mdns::start(c, &db.lock().unwrap());
    }
    if cfg.cfg.theme_art {
        gryt_core::packs::open(&crate::theme_art::dir(&cfg));
    }
    crate::plugins::start(Arc::downgrade(&cfg));
    crate::sfu::start(&cfg);
    crate::media::start(&cfg);
    crate::upload_post::start();
    crate::link_preview::start();
    crate::message_cache::start(&cfg);
    crate::emoji_queue::start(&cfg);
    crate::mls_retention::start(&cfg);
    crate::management::start(&cfg);
    crate::metrics::start(cfg.cfg.metrics_host.clone(), cfg.cfg.metrics_port);
    crate::discord::bridge::start(&cfg);
    crate::discord_import::resume(&cfg);
    crate::link_history::clear_on_start(&cfg);
    loop {
        let (stream, peer) = match listener.accept().await {
            Ok(pair) => pair,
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

pub(crate) fn etag(body: &[u8]) -> String {
    use base64::Engine;
    use sha1::Digest;
    let hash = base64::engine::general_purpose::STANDARD.encode(sha1::Sha1::digest(body));
    format!("W/\"{:x}-{}\"", body.len(), &hash[..27])
}

fn conditional(method: &Method, none_match: Option<&str>, modified_since: bool, cache_control: Option<&str>, mut res: Res) -> Res {
    let tag = res.headers().get("etag").and_then(|v| v.to_str().ok()).filter(|t| t.starts_with("W/")).map(String::from);
    let (Some(tag), true) = (tag, matches!(*method, Method::GET | Method::HEAD) && res.status().is_success()) else { return res };
    if none_match.is_none() && !modified_since {
        return res;
    }
    if cache_control.is_some_and(|c| c.split(',').any(|part| crate::js::trim(part) == "no-cache")) {
        return res;
    }
    if let Some(m) = none_match.filter(|m| *m != "*") {
        let hit = m.split(',').map(|t| t.trim_start_matches(' ').trim_end_matches(' ')).any(|t| t == tag || format!("W/{t}") == tag || format!("W/{tag}") == t);
        if !hit {
            return res;
        }
    }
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

pub(crate) async fn with_validators<F: std::future::Future<Output = Res>>(req: Request<Incoming>, handler: impl FnOnce(Request<Incoming>) -> F) -> Res {
    let method = req.method().clone();
    let none_match = header(&req, "if-none-match").map(String::from);
    let modified_since = header(&req, "if-modified-since").is_some_and(|v| !v.is_empty());
    let cache_control = header(&req, "cache-control").map(String::from);
    let res = handler(req).await;
    conditional(&method, none_match.as_deref().filter(|v| !v.is_empty()), modified_since, cache_control.as_deref(), res)
}

async fn route_inner(req: Request<Incoming>, state: &Arc<State>, peer: std::net::SocketAddr) -> Res {
    if req.method() != Method::OPTIONS
        && let Some(mut res) = limit(&req, state, peer)
    {
        cors::apply(res.headers_mut(), header(&req, "origin"), &state.cfg.cors_origins, header(&req, "host"));
        return res;
    }
    let raw = req.uri().path().trim_end_matches('/').to_string();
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
        let ip = request_ip(&req, state, peer);
        let mut res = crate::emojis::route(state, req, &rest, &ip).await;
        cors::apply(res.headers_mut(), origin.as_deref(), &state.cfg.cors_origins, host.as_deref());
        return res;
    }
    if req.method() != Method::OPTIONS
        && let Some(rest) = mounted(req.uri().path(), "/api/browser/backgrounds").map(String::from)
    {
        let origin = header(&req, "origin").map(String::from);
        let host = header(&req, "host").map(String::from);
        let mut res = crate::backgrounds::route(state, req, &rest).await;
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
        let under = |p: &str| rest.get(..p.len()).filter(|x| x.eq_ignore_ascii_case(p)).map(|_| &rest[p.len()..]).filter(|id| !id.is_empty() && !id.contains('/'));
        let image = under("/image/");
        let icon = under("/game-icon/").map(|id| (true, id)).or_else(|| under("/card-icon/").map(|name| (false, name)));
        let mut res = if rest.is_empty() {
            crate::link_preview::get(state, header(&req, "authorization"), &at, req.uri().query(), &request_ip(&req, state, peer)).await
        } else if let Some(id) = image {
            crate::link_preview::image(state, &percent_decode(id), &at, req.uri().query()).await
        } else if let Some((game, id)) = icon {
            match crate::api::limited(state, &request_ip(&req, state, peer), "http:public", &crate::api::PUBLIC) {
                Some(res) => res,
                None if game => crate::link_preview::game_icon(&percent_decode(id)).await,
                None => crate::link_preview::card_icon(&percent_decode(id)).await,
            }
        } else {
            cannot(req.method(), req.uri().path())
        };
        cors::apply(res.headers_mut(), origin.as_deref(), &state.cfg.cors_origins, host.as_deref());
        return res;
    }
    if matches!(*req.method(), Method::GET | Method::HEAD)
        && mounted(req.uri().path(), "/api/gifs").is_some_and(|rest| rest.is_empty() || rest == "/")
    {
        let origin = header(&req, "origin").map(String::from);
        let host = header(&req, "host").map(String::from);
        let mut res = crate::gifs::get(state, header(&req, "authorization"), host.as_deref().unwrap_or("unknown"), req.uri().query(), &request_ip(&req, state, peer)).await;
        cors::apply(res.headers_mut(), origin.as_deref(), &state.cfg.cors_origins, host.as_deref());
        return res;
    }
    if matches!(*req.method(), Method::GET | Method::HEAD | Method::PUT | Method::DELETE) && mounted(req.uri().path(), "/api/gifs") == Some("/favorites") {
        let origin = header(&req, "origin").map(String::from);
        let host = header(&req, "host").map(String::from);
        let mut res = crate::gifs::favorites(state, req.method(), header(&req, "authorization"), host.as_deref().unwrap_or("unknown"), req.uri().query(), &request_ip(&req, state, peer)).await;
        cors::apply(res.headers_mut(), origin.as_deref(), &state.cfg.cors_origins, host.as_deref());
        return res;
    }
    if state.cfg.theme_art
        && matches!(*req.method(), Method::GET | Method::HEAD)
        && let Some(sha256) = mounted(req.uri().path(), "/api/theme-art").and_then(|rest| rest.strip_prefix('/')).filter(|rest| !rest.is_empty() && !rest.contains('/'))
    {
        let origin = header(&req, "origin").map(String::from);
        let host = header(&req, "host").map(String::from);
        let mut res = crate::theme_art::get(state, sha256, req.uri().query(), host.as_deref().unwrap_or("unknown"), &request_ip(&req, state, peer)).await;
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
    let art = (req.method() == Method::POST).then(|| mounted(req.uri().path(), "/api/server")).flatten().and_then(|rest| crate::server_art::Art::at(&rest.trim_end_matches('/').to_ascii_lowercase()));
    let pick = (req.method() == Method::PUT).then(|| mounted(req.uri().path(), "/api/server")).flatten().and_then(|rest| crate::server_art::Pick::at(&rest.trim_end_matches('/').to_ascii_lowercase()));
    if let Some(pick) = pick {
        let origin = header(&req, "origin").map(String::from);
        let host = header(&req, "host").map(String::from);
        let mut res = crate::server_art::put(state.clone(), req, host.clone().unwrap_or("unknown".into()), pick).await;
        cors::apply(res.headers_mut(), origin.as_deref(), &state.cfg.cors_origins, host.as_deref());
        return res;
    }
    if let Some(art) = art {
        let origin = header(&req, "origin").map(String::from);
        let host = header(&req, "host").map(String::from);
        let mut res = crate::server_art::post(state.clone(), req, host.clone().unwrap_or("unknown".into()), art).await;
        cors::apply(res.headers_mut(), origin.as_deref(), &state.cfg.cors_origins, host.as_deref());
        return res;
    }
    if let Some(rest) = mounted(req.uri().path(), "/api/browser/page").filter(|_| matches!(*req.method(), Method::GET | Method::POST)) {
        let picture = rest.trim_matches('/').to_string();
        let origin = header(&req, "origin").map(String::from);
        let host = header(&req, "host").map(String::from);
        let mut res = crate::browser_page::handle(&state, req, host.as_deref().unwrap_or("unknown"), &picture).await;
        cors::apply(res.headers_mut(), origin.as_deref(), &state.cfg.cors_origins, host.as_deref());
        return res;
    }
    if let Some(rest) = mounted(req.uri().path(), "/api/browser/files") {
        let id = rest.trim_matches('/').to_string();
        let origin = header(&req, "origin").map(String::from);
        let host = header(&req, "host").map(String::from);
        let at = host.clone().unwrap_or("unknown".into());
        let mut res = match (req.method(), id.is_empty()) {
            (&Method::POST, true) => crate::browser_files::post(state.clone(), req, at).await,
            (&Method::GET, false) => crate::browser_files::get(&state, &req, &id, &at),
            _ => return handle(req, state, peer),
        };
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

fn request_ip(req: &Request<Incoming>, state: &State, peer: std::net::SocketAddr) -> String {
    let forwarded = req.headers().get_all("x-forwarded-for").iter().map(|v| String::from_utf8_lossy(v.as_bytes())).collect::<Vec<_>>().join(",");
    crate::address::client_ip(&peer.ip().to_string(), &forwarded, state.cfg.trusted_proxy_hops)
}

fn invite_code(path: &str) -> Option<&str> {
    mounted(path, "/api/invites")?.strip_prefix('/').map(|c| c.trim_end_matches('/')).filter(|c| !c.is_empty() && !c.contains('/'))
}

pub(crate) fn mounted<'a>(path: &'a str, at: &str) -> Option<&'a str> {
    path.get(..at.len()).filter(|p| p.eq_ignore_ascii_case(at)).map(|_| &path[at.len()..]).filter(|rest| rest.is_empty() || rest.starts_with('/'))
}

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
    if mounted(path, "/api/browser/files").is_some() || mounted(path, "/api/uploads").is_some_and(|rest| !rest.starts_with("/files")) {
        return crate::api::limited(state, &ip(), "http:upload", &crate::api::CHAT_UPLOAD);
    }
    if mounted(path, "/api/messages").is_some() || mounted(path, "/api/members").is_some() || mounted(path, "/api/imports/discord").is_some() || mounted(path, "/api/discord/bridge").is_some() || mounted(path, "/api/discord/link").is_some() || mounted(path, "/api/discord/people").is_some() {
        return crate::api::limited(state, &ip(), "http:api", &crate::api::API);
    }
    let get = matches!(req.method(), &Method::GET | &Method::HEAD);
    if mounted(path, "/api/theme-art").is_some() {
        return crate::api::limited(state, &ip(), "http:theme-art", &crate::api::API);
    }
    if mounted(path, "/api/discord/avatar").is_some() || mounted(path, "/api/invites").is_some() {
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
    if mounted(path, "/api/webhooks").is_some() {
        return crate::api::limited(state, &ip(), "http:webhook", &crate::api::WEBHOOK);
    }
    let trimmed = path.trim_end_matches('/');
    if get && (trimmed.eq_ignore_ascii_case("/info") || trimmed.eq_ignore_ascii_case("/icon") || trimmed.eq_ignore_ascii_case("/icon/video") || crate::server_art::Art::at(trimmed.to_ascii_lowercase().trim_end_matches("/video")).is_some()) {
        return crate::api::limited(state, &ip(), "http:public", &crate::api::PUBLIC);
    }
    None
}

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
    } else if let Some(code) = (req.method() == Method::GET).then(|| invite_code(raw)).flatten() {
        crate::invites::preview(state, &percent_decode(code), &request_ip(&req, state, peer))
    } else {
        route_table(&req, state, &path, host.as_deref())
    };
    cors::apply(res.headers_mut(), origin.as_deref(), &cfg.cors_origins, host.as_deref());
    // Read by gryt.chat's invite page, which isn't one of the server's own origins. All of it is public already.
    if path == "/info" || path == "/icon" || (req.method() == Method::GET && invite_code(req.uri().path()).is_some()) {
        res.headers_mut().insert("access-control-allow-origin", HeaderValue::from_static("*"));
    }
    res
}

fn art_at(path: &str) -> crate::server_art::Art {
    crate::server_art::Art::at(path.strip_prefix("/api/server").unwrap_or(path).trim_end_matches("/video")).expect("the route matched")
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
        (&Method::GET | &Method::HEAD, "/icon") => crate::server_icon::get(state, header(req, "if-none-match"), None, false),
        (&Method::GET | &Method::HEAD, "/icon/video") => crate::server_icon::get(state, header(req, "if-none-match"), header(req, "range"), true),
        (&Method::GET | &Method::HEAD, "/banner" | "/invite-background") => crate::server_art::get(state, header(req, "if-none-match"), None, art_at(path), false),
        (&Method::GET | &Method::HEAD, "/banner/video" | "/invite-background/video") => crate::server_art::get(state, header(req, "if-none-match"), header(req, "range"), art_at(path), true),
        (&Method::DELETE, "/api/server/banner" | "/api/server/invite-background") => crate::server_art::delete(state, header(req, "authorization"), host.unwrap_or("unknown"), art_at(path)),
        (&Method::DELETE, "/api/server/icon") => crate::server_icon::delete(state, header(req, "authorization"), host.unwrap_or("unknown")),
        (&Method::DELETE, "/api/uploads/avatar") => crate::uploads::delete_avatar(state, header(req, "authorization"), host.unwrap_or("unknown")),
        (&Method::DELETE, "/api/uploads/banner") => crate::uploads::delete_banner(state, header(req, "authorization"), host.unwrap_or("unknown")),
        _ => cannot(req.method(), req.uri().path()),
    }
}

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
    let mut probed = state.probed.lock().unwrap();
    if probed.0.is_some_and(|at| at.elapsed() < WRITE_PROBE_INTERVAL) {
        return probed.1;
    }
    probed.0 = Some(Instant::now());
    let result = db::probe_write(&conn.lock().unwrap());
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

pub(crate) fn bearer(header: Option<&str>) -> Option<&str> {
    let h = header?;
    let rest = h.get(..6).filter(|p| p.eq_ignore_ascii_case("bearer")).map(|_| &h[6..])?;
    let token = crate::js::trim(rest);
    (token.len() < rest.len() && rest.starts_with(|c: char| crate::js::trim(c.encode_utf8(&mut [0; 4])).is_empty()) && !token.is_empty())
        .then_some(token)
}

pub(crate) fn server_name(cfg: &Config, row: Option<&db::members::ServerConfig>) -> String {
    row.and_then(|r| r.display_name.clone()).filter(|v| !v.is_empty()).or_else(|| cfg.server_name.clone()).unwrap_or_else(|| "Unknown Server".into())
}

fn still_member(db: &rusqlite::Connection, p: &crate::auth::tokens::TokenPayload) -> bool {
    matches!(db::members::check_session(db, &p.gryt_user_id, &p.server_user_id, time::now_ms()), Ok(Ok(u)) if p.user_token_version.unwrap_or(0) == u.token_version)
}

fn info(state: &State, auth: Option<&str>, host: Option<&str>) -> Res {
    let cfg = &state.cfg;
    let db = state.db.as_ref().map(|d| d.lock().unwrap());
    let row = db.as_ref().and_then(|db| db::members::server_config(db).ok().flatten());
    let now = time::now_ms() / 1000;
    let member = row.as_ref().is_some_and(|row| {
        bearer(auth)
            .and_then(|t| crate::auth::tokens::verify_access_token(t, &cfg.jwt_secret, now, false))
            .is_some_and(|p| p.server_host == host.unwrap_or("unknown") && p.token_version == row.token_version && db.as_deref().is_some_and(|db| still_member(db, &p)))
    });
    if (!cfg.discoverable || row.as_ref().is_some_and(|r| !r.discoverable)) && !member {
        return json(StatusCode::NOT_FOUND, &json!({ "error": "not_found" }));
    }
    let pick = |db_value: Option<&String>, env: &Option<String>, default: &str| {
        db_value.filter(|v| !v.is_empty()).or(env.as_ref()).map_or(default.to_string(), Clone::clone)
    };
    let count = db.as_ref().and_then(|db| db::members::registered_user_count(db).ok()).unwrap_or(0);
    let mut body = json!({
        "serverId": cfg.instance_id,
        "name": server_name(cfg, row.as_ref()),
        "description": pick(row.as_ref().and_then(|r| r.description.as_ref()), &cfg.description, "A Gryt server"),
        "members": count.to_string(),
    });
    if member {
        body["version"] = cfg.server_version.clone().into();
    }
    body["lanOpen"] = (cfg.lan_join && row.as_ref().is_some_and(|r| r.lan_open)).into();
    body["identityTiers"] = json!(cfg.identity_tiers);
    // Only there when set.
    for (k, art) in [("banner", crate::server_art::Art::Banner), ("inviteBackground", crate::server_art::Art::InviteBackground)] {
        if let Some(v) = art.version(&cfg.data_dir) {
            body[k] = v.into();
        }
    }
    if let Some(c) = crate::server_art::colour(&cfg.data_dir) {
        body["bannerColour"] = c.into();
    }
    if let Some(s) = crate::server_art::scene(&cfg.data_dir) {
        body["inviteScene"] = s.into();
    }
    if let Some(c) = crate::server_art::invite_colour(&cfg.data_dir) {
        body["inviteColour"] = c.into();
    }
    body["joinPolicy"] = row.as_ref().map_or("invite", |r| r.join_policy).into();
    body["linkHistory"] = (!cfg.uploads_disabled && row.as_ref().is_none_or(|r| r.link_history_enabled)).into();
    json(StatusCode::OK, &body)
}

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
    let forwarded = req.headers().get_all("x-forwarded-for").iter().map(|v| String::from_utf8_lossy(v.as_bytes())).collect::<Vec<_>>().join(",");
    let hops = state.cfg.trusted_proxy_hops;
    let from = (crate::address::client_ip(&peer.ip().to_string(), &forwarded, hops), crate::address::is_own(&forwarded, hops));
    let slot = if !crate::address::capped(&from.0, from.1) { None } else {
        match socket::IpSlot::claim(&from.0, state.cfg.sockets_per_ip) {
            Some(s) => Some(s),
            None => return engine_error(true, 3, "Too many connections from this address"),
        }
    };

    let on_upgrade = hyper::upgrade::on(req);
    tokio::spawn(async move {
        let _slot = slot;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn info_on_a_hidden_server_is_for_current_members_only() {
        let dir = std::env::temp_dir().join(format!("gryt-http-info-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let db = crate::db::open(&dir).unwrap();
        let version = db::members::seed_server_config(&db, 0, None, None, false).unwrap().token_version;
        let user = db::members::upsert_user(&db, "acct-mia", "mia", None, 0).unwrap();
        let mut cfg = Config::from_map(&[("JWT_SECRET".to_string(), "test-only".to_string())].into());
        cfg.data_dir = dir.clone();
        let state = State::new(cfg, Some(db));
        let p = crate::auth::tokens::TokenPayload {
            gryt_user_id: user.gryt_user_id.clone(),
            server_user_id: user.server_user_id.clone(),
            nickname: "mia".into(),
            server_host: "chat.test".into(),
            token_version: version,
            user_token_version: Some(user.token_version),
        };
        let auth = format!("Bearer {}", crate::auth::tokens::access_token(&p, &state.cfg.jwt_secret, time::now_ms() / 1000));
        assert_eq!(info(&state, Some(&auth), Some("chat.test")).status(), StatusCode::OK);
        assert_eq!(info(&state, None, Some("chat.test")).status(), StatusCode::NOT_FOUND);
        state.db.as_ref().unwrap().lock().unwrap().execute("UPDATE users SET is_active = 0 WHERE server_user_id = ?", [&user.server_user_id]).unwrap();
        assert_eq!(info(&state, Some(&auth), Some("chat.test")).status(), StatusCode::NOT_FOUND);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn info_on_a_hidden_server_turns_away_an_expired_token() {
        let dir = std::env::temp_dir().join(format!("gryt-http-info-expired-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let db = crate::db::open(&dir).unwrap();
        let version = db::members::seed_server_config(&db, 0, None, None, false).unwrap().token_version;
        let user = db::members::upsert_user(&db, "acct-mia", "mia", None, 0).unwrap();
        let mut cfg = Config::from_map(&[("JWT_SECRET".to_string(), "test-only".to_string())].into());
        cfg.data_dir = dir.clone();
        let state = State::new(cfg, Some(db));
        let p = crate::auth::tokens::TokenPayload {
            gryt_user_id: user.gryt_user_id.clone(),
            server_user_id: user.server_user_id.clone(),
            nickname: "mia".into(),
            server_host: "chat.test".into(),
            token_version: version,
            user_token_version: Some(user.token_version),
        };
        let hour_ago = time::now_ms() / 1000 - 3600;
        let auth = format!("Bearer {}", crate::auth::tokens::access_token(&p, &state.cfg.jwt_secret, hour_ago));
        assert_eq!(info(&state, Some(&auth), Some("chat.test")).status(), StatusCode::NOT_FOUND);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
