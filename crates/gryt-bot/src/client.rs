//! A bot on one Gryt server, as `@gryt/bot`'s `GrytBot`. It joins like any other client: no
//! bot account type and no bypass, so what it may do is what its role says.

use std::collections::HashSet;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use base64::Engine as _;
use futures_util::{SinkExt, StreamExt};
use gryt_core::socketio::{self, Packet};
use serde_json::{json, Map, Value};
use tokio::sync::{mpsc, oneshot, Notify};
use tokio::time::{sleep_until, Instant};
use tokio_tungstenite::tungstenite::Message as Frame;

use crate::commands::{build_help_text, parse_command, split_args, CommandOptions};
use crate::identity::{load_identity, BotIdentity};
use crate::types::{Attachment, Channel, Member, Message, SearchHit, ServerInfo, ThreadSummary};
use crate::{Error, Permission, PERMISSIONS_BEFORE_CATALOGUE};

const DEFAULT_PREFIX: &str = "!";
const DEFAULT_IDENTITY_PATH: &str = "./gryt-bot-identity.json";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
/// A little before the 15-minute access token actually expires.
const TOKEN_REFRESH: Duration = Duration::from_secs(10 * 60);
const WAITING_REJOIN: Duration = Duration::from_secs(15);

pub struct GrytBotOptions {
    /// `chat.example.com`, or `localhost:5001`. Scheme optional.
    pub host: String,
    pub nickname: Option<String>,
    /// Where the key lives. The file is the bot.
    pub identity_path: Option<PathBuf>,
    /// An already-loaded identity, if you keep the key somewhere of your own.
    pub identity: Option<BotIdentity>,
    /// Sent the first time it turns up, and shown to whoever approves it.
    pub wants: Vec<Permission>,
    pub description: Option<String>,
    /// A single-use token from a registration an operator set up in advance.
    pub bot_token: Option<String>,
    /// The command prefix. `Some("")` turns the router off.
    pub prefix: Option<String>,
    /// Whether to answer `help` with a listing.
    pub help_command: bool,
    /// Force wss/ws rather than guessing from the host.
    pub secure: Option<bool>,
}

impl Default for GrytBotOptions {
    fn default() -> Self {
        Self {
            host: String::new(),
            nickname: None,
            identity_path: None,
            identity: None,
            wants: Vec::new(),
            description: None,
            bot_token: None,
            prefix: None,
            help_command: true,
            secure: None,
        }
    }
}

#[derive(Debug, Clone)]
pub enum Event {
    Ready(ServerInfo),
    Message(Message),
    Members(Vec<Member>),
    Channels(Vec<Channel>),
    /// Something the server refused. Often a permission.
    Error(Error),
    /// Turned away pending approval. Not an error.
    Waiting(String),
    Disconnected(String),
}

pub struct CommandContext {
    /// The message that invoked it.
    pub message: Message,
    /// Everything after the command word, trimmed.
    pub rest: String,
    /// `rest` split on whitespace.
    pub args: Vec<String>,
    bot: GrytBot,
}

impl CommandContext {
    /// Reply in the channel the command came from.
    pub async fn reply(&self, text: &str) -> Result<(), Error> {
        self.bot.send(&self.message.conversation_id, text, SendOptions::default()).await.map(drop)
    }

    /// React to the message that invoked it.
    pub fn react(&self, emoji: &str) -> Result<(), Error> {
        self.bot.react(&self.message.conversation_id, &self.message.message_id, emoji)
    }
}

type Handler = Arc<dyn Fn(CommandContext) -> Pin<Box<dyn Future<Output = Result<(), Error>> + Send>> + Send + Sync>;

struct Registered {
    name: String,
    options: CommandOptions,
    handler: Handler,
}

#[derive(Debug, Clone, Default)]
pub struct SendOptions {
    pub reply_to: Option<String>,
    pub thread_id: Option<String>,
}

/// What `history` and `thread` take: a page size and a message's ISO timestamp to read before.
#[derive(Debug, Clone, Default)]
pub struct Page {
    pub limit: Option<u32>,
    pub before: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct SearchOptions {
    pub query: Option<String>,
    pub conversation_id: Option<String>,
    pub sender_server_user_id: Option<String>,
    pub before: Option<String>,
    pub after: Option<String>,
    pub limit: Option<u32>,
}

#[derive(Debug, Clone)]
pub struct History {
    pub messages: Vec<Message>,
    pub threads: Vec<ThreadSummary>,
    pub has_more: bool,
}

#[derive(Debug, Clone)]
pub struct ThreadPage {
    pub thread: Option<ThreadSummary>,
    pub root: Option<Message>,
    pub replies: Vec<Message>,
    pub has_more: bool,
}

#[derive(Debug, Clone)]
pub struct SearchResults {
    pub hits: Vec<SearchHit>,
    pub total: u64,
}

struct Waiter {
    id: u64,
    reply: &'static str,
    errors: &'static [&'static str],
    matches: Box<dyn Fn(&Value) -> bool + Send>,
    tx: oneshot::Sender<Result<Value, Error>>,
}

#[derive(Default)]
struct State {
    out: Option<mpsc::UnboundedSender<String>>,
    access_token: Option<String>,
    refresh_token: Option<String>,
    info: Option<ServerInfo>,
    permissions: Vec<Permission>,
    server_knows: HashSet<Permission>,
    server_user_id: Option<String>,
    stopped: bool,
    members: Vec<Member>,
    channels: Vec<Channel>,
    announced_wait: bool,
    waiters: Vec<Waiter>,
    next_waiter: u64,
    refresh_at: Option<Instant>,
    rejoin_at: Option<Instant>,
}

struct Inner {
    host: String,
    options: GrytBotOptions,
    identity: OnceLock<BotIdentity>,
    commands: Mutex<Vec<Registered>>,
    state: Mutex<State>,
    subscribers: Mutex<Vec<mpsc::UnboundedSender<Event>>>,
    raw: Mutex<Vec<mpsc::UnboundedSender<(String, Value)>>>,
    stop: Notify,
}

/// Cheap to clone; every clone is the same bot.
#[derive(Clone)]
pub struct GrytBot(Arc<Inner>);

/// `host` without its scheme, and whether to use TLS: on unless the host is this machine.
fn ws_target(host: &str, secure: Option<bool>) -> (String, bool) {
    let trimmed = host.trim_end_matches('/');
    if let Some(rest) = trimmed.strip_prefix("https://") {
        return (rest.into(), true);
    }
    if let Some(rest) = trimmed.strip_prefix("http://") {
        return (rest.into(), false);
    }
    let is_local = ["localhost", "127.0.0.1", "[::1]"]
        .iter()
        .any(|l| trimmed.strip_prefix(l).is_some_and(|r| r.is_empty() || r.starts_with(':')));
    (trimmed.into(), secure.unwrap_or(!is_local))
}

fn uuid_v4() -> String {
    let mut b = [0u8; 16];
    rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut b);
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..])
}

fn str_of(v: &Value) -> Option<String> {
    v.as_str().map(String::from)
}

fn to_error(payload: &Value) -> Error {
    if let Some(s) = payload.as_str() {
        return Error::new(s);
    }
    let code = str_of(&payload["error"]).or_else(|| str_of(&payload["code"]));
    let message = str_of(&payload["message"]).filter(|m| !m.is_empty()).or_else(|| code.clone().filter(|c| !c.is_empty()));
    Error { message: message.unwrap_or_else(|| "Server refused".into()), code }
}

fn set_some(payload: &mut Value, key: &str, value: &Option<String>) {
    if let Some(v) = value {
        payload[key] = v.as_str().into();
    }
}

fn to_thread(raw: &Value) -> Option<ThreadSummary> {
    let thread_id = str_of(&raw["thread_id"]).filter(|s| !s.is_empty())?;
    let root_message_id = str_of(&raw["root_message_id"]).filter(|s| !s.is_empty())?;
    Some(ThreadSummary {
        thread_id,
        conversation_id: str_of(&raw["conversation_id"]).unwrap_or_default(),
        root_message_id,
        title: str_of(&raw["title"]),
        reply_count: raw["reply_count"].as_u64().unwrap_or(0),
        status: str_of(&raw["status"]).unwrap_or_else(|| "open".into()),
        last_message_at: str_of(&raw["last_message_at"]).unwrap_or_default(),
    })
}

fn to_hit(h: &Value) -> SearchHit {
    let text = |k: &str| str_of(&h[k]).unwrap_or_default();
    SearchHit {
        conversation_id: text("conversation_id"),
        message_id: text("message_id"),
        thread_id: str_of(&h["thread_id"]),
        sender_server_user_id: text("sender_server_id"),
        sender_nickname: str_of(&h["sender_display_name"]),
        created_at: text("created_at"),
        snippet: text("snippet"),
    }
}

/// This bot's own id, read unverified out of the token it was just handed.
fn server_user_id_of(token: &str) -> Option<String> {
    let payload = token.split('.').nth(1)?;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(payload).ok()?;
    str_of(&serde_json::from_slice::<Value>(&bytes).ok()?["serverUserId"])
}

impl GrytBot {
    pub fn new(mut options: GrytBotOptions) -> Self {
        let identity = OnceLock::new();
        if let Some(id) = options.identity.take() {
            let _ = identity.set(id);
        }
        let bot = Self(Arc::new(Inner {
            host: options.host.clone(),
            options,
            identity,
            commands: Mutex::new(Vec::new()),
            state: Mutex::new(State { server_knows: PERMISSIONS_BEFORE_CATALOGUE.iter().map(|p| p.to_string()).collect(), ..State::default() }),
            subscribers: Mutex::new(Vec::new()),
            raw: Mutex::new(Vec::new()),
            stop: Notify::new(),
        }));
        if bot.0.options.help_command {
            let options = CommandOptions { description: Some("What I can do here".into()), requires: vec!["send_messages".into()] };
            bot.command("help", |ctx| async move { ctx.reply(&ctx.bot.help_text()).await }, options);
        }
        bot
    }

    pub fn host(&self) -> &str {
        &self.0.host
    }

    pub fn prefix(&self) -> &str {
        self.0.options.prefix.as_deref().unwrap_or(DEFAULT_PREFIX)
    }

    /// What the server says this bot may do here. Empty until `Ready`.
    pub fn permissions(&self) -> Vec<Permission> {
        self.state().permissions.clone()
    }

    /// The last member list the server sent.
    pub fn members(&self) -> Vec<Member> {
        self.state().members.clone()
    }

    /// The channels this bot can see. Empty until `Ready`.
    pub fn channels(&self) -> Vec<Channel> {
        self.state().channels.clone()
    }

    /// The server's own view of this bot. None until `Ready`.
    pub fn server_info(&self) -> Option<ServerInfo> {
        self.state().info.clone()
    }

    /// False before `Ready`. True for a permission the server's catalogue does not have: that
    /// is a server older than the permission, not a refusal.
    pub fn can(&self, permission: &str) -> bool {
        let s = self.state();
        s.info.is_some() && (s.permissions.iter().any(|p| p == permission) || !s.server_knows.contains(permission))
    }

    /// Everything that happens from now on. Subscribe before `start` to see `Waiting`.
    pub fn events(&self) -> mpsc::UnboundedReceiver<Event> {
        let (tx, rx) = mpsc::unbounded_channel();
        self.0.subscribers.lock().unwrap().push(tx);
        rx
    }

    /// Every socket event as it arrives, name and first argument, for what `Event` does not cover.
    /// The counterpart of `bot.socket` in TS.
    pub fn raw_events(&self) -> mpsc::UnboundedReceiver<(String, Value)> {
        let (tx, rx) = mpsc::unbounded_channel();
        self.0.raw.lock().unwrap().push(tx);
        rx
    }

    /// Register a command. A later registration of the same name replaces the earlier.
    pub fn command<F, Fut>(&self, name: &str, handler: F, options: CommandOptions) -> &Self
    where
        F: Fn(CommandContext) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<(), Error>> + Send + 'static,
    {
        let name = name.to_lowercase();
        let handler: Handler = Arc::new(move |ctx| Box::pin(handler(ctx)));
        let mut commands = self.0.commands.lock().unwrap();
        match commands.iter_mut().find(|c| c.name == name) {
            Some(c) => (c.options, c.handler) = (options, handler),
            None => commands.push(Registered { name, options, handler }),
        }
        self
    }

    /// Connect, join, and return once the server has said who this bot is. On a first run it
    /// waits at the door until an admin approves it; `Waiting` says so.
    pub async fn start(&self) -> Result<ServerInfo, Error> {
        if self.0.identity.get().is_none() {
            let path = self.0.options.identity_path.clone().unwrap_or_else(|| DEFAULT_IDENTITY_PATH.into());
            let _ = self.0.identity.set(load_identity(path)?);
        }
        let mut events = self.events();
        tokio::spawn(self.clone().run());
        while let Some(e) = events.recv().await {
            match e {
                Event::Ready(info) => return Ok(info),
                Event::Error(err) => return Err(err),
                _ => {}
            }
        }
        Err(Error::new("the bot stopped before it was ready"))
    }

    /// Leave, and stop reconnecting.
    pub fn stop(&self) {
        self.state().stopped = true;
        self.0.stop.notify_one();
    }

    /// Post in a channel. Fails before sending if the bot lacks `send_messages`.
    pub async fn send(&self, conversation_id: &str, text: &str, opts: SendOptions) -> Result<Message, Error> {
        self.require("send_messages")?;
        let nonce = uuid_v4();
        let mut payload = json!({ "conversationId": conversation_id, "text": text, "nonce": nonce });
        if let Some(r) = opts.reply_to {
            payload["replyToMessageId"] = r.into();
        }
        if let Some(t) = opts.thread_id {
            payload["threadId"] = t.into();
        }
        let raw = self
            .request("chat:new", &["chat:error", "thread:error"], move |raw| raw["nonce"] == nonce.as_str(), || self.emit_authed("chat:send", payload))
            .await?;
        self.to_message(&raw).ok_or_else(|| Error::new("the server sent a message without an id"))
    }

    pub fn react(&self, conversation_id: &str, message_id: &str, reaction_src: &str) -> Result<(), Error> {
        self.require("add_reactions")?;
        self.emit_authed("chat:react", json!({ "conversationId": conversation_id, "messageId": message_id, "reactionSrc": reaction_src }))
    }

    /// Its own message is `delete_own_messages`; anybody else's is `manage_messages`.
    pub fn delete(&self, conversation_id: &str, message_id: &str, own: bool) -> Result<(), Error> {
        self.require(if own { "delete_own_messages" } else { "manage_messages" })?;
        self.emit_authed("chat:delete", json!({ "conversationId": conversation_id, "messageId": message_id }))
    }

    /// Shows "typing…" for about 8 seconds. Call again to keep it up.
    pub fn typing(&self, conversation_id: &str, thread_id: Option<&str>) -> Result<(), Error> {
        self.require("send_messages")?;
        self.emit_raw("chat:typing", json!({ "conversationId": conversation_id, "threadId": thread_id }));
        Ok(())
    }

    pub fn stop_typing(&self, conversation_id: &str, thread_id: Option<&str>) {
        self.emit_raw("chat:stop_typing", json!({ "conversationId": conversation_id, "threadId": thread_id }));
    }

    /// The line under the bot's name in the member list. None clears it.
    pub fn set_activity(&self, text: Option<&str>) -> Result<(), Error> {
        if text.is_some() {
            self.require("set_activity")?;
        }
        self.emit_raw("presence:activity", json!({ "activity": text.unwrap_or("") }));
        Ok(())
    }

    /// A page of a channel, oldest first. `before` is a message's ISO timestamp.
    pub async fn history(&self, conversation_id: &str, page: Page) -> Result<History, Error> {
        self.require("read_messages")?;
        let mut payload = json!({ "conversationId": conversation_id, "limit": page.limit.unwrap_or(50) });
        set_some(&mut payload, "before", &page.before);
        let (id, before) = (conversation_id.to_string(), page.before);
        let raw = self
            .request("chat:history", &["chat:error"], move |raw| raw["conversation_id"] == id.as_str() && str_of(&raw["before"]) == before, || {
                self.emit_raw("chat:fetch", payload);
                Ok(())
            })
            .await?;
        Ok(History {
            messages: self.to_messages(&raw["items"]),
            threads: raw["threads"].as_array().map(|a| a.iter().filter_map(to_thread).collect()).unwrap_or_default(),
            has_more: raw["hasMore"] == true,
        })
    }

    /// A thread's root and replies, oldest first.
    pub async fn thread(&self, conversation_id: &str, thread_id: &str, page: Page) -> Result<ThreadPage, Error> {
        self.require("read_messages")?;
        let mut payload = json!({ "conversationId": conversation_id, "threadId": thread_id, "limit": page.limit.unwrap_or(50) });
        set_some(&mut payload, "before", &page.before);
        let (id, before) = (thread_id.to_string(), page.before);
        let raw = self
            .request(
                "thread:history",
                &["thread:error"],
                move |raw| to_thread(&raw["thread"]).is_some_and(|t| t.thread_id == id) && str_of(&raw["before"]) == before,
                || {
                    self.emit_raw("thread:fetch", payload);
                    Ok(())
                },
            )
            .await?;
        Ok(ThreadPage {
            thread: to_thread(&raw["thread"]),
            root: self.to_message(&raw["root"]),
            replies: self.to_messages(&raw["items"]),
            has_more: raw["hasMore"] == true,
        })
    }

    /// Text channels this bot can read. Something has to narrow it, or the server returns nothing.
    pub async fn search(&self, opts: SearchOptions) -> Result<SearchResults, Error> {
        self.require("read_messages")?;
        let request_id = uuid_v4();
        let mut payload = json!({ "requestId": request_id });
        set_some(&mut payload, "query", &opts.query);
        set_some(&mut payload, "conversationId", &opts.conversation_id);
        set_some(&mut payload, "senderServerId", &opts.sender_server_user_id);
        set_some(&mut payload, "before", &opts.before);
        set_some(&mut payload, "after", &opts.after);
        if let Some(l) = opts.limit {
            payload["limit"] = l.into();
        }
        let raw = self
            .request("chat:search:results", &[], move |raw| raw["requestId"] == request_id.as_str(), || {
                self.emit_raw("chat:search", payload);
                Ok(())
            })
            .await?;
        if let Some(e) = str_of(&raw["error"]).filter(|e| !e.is_empty()) {
            return Err(Error::new(format!("Search refused: {e}")));
        }
        let hits = raw["items"].as_array().map(|a| a.iter().map(to_hit).collect()).unwrap_or_default();
        Ok(SearchResults { hits, total: raw["total"].as_u64().unwrap_or(0) })
    }

    /// Start a thread on a message. Starting one that exists returns that one.
    pub async fn start_thread(&self, conversation_id: &str, root_message_id: &str, title: Option<&str>) -> Result<ThreadSummary, Error> {
        self.require("send_messages")?;
        let mut payload = json!({ "conversationId": conversation_id, "rootMessageId": root_message_id });
        if let Some(t) = title {
            payload["title"] = t.into();
        }
        let root = root_message_id.to_string();
        let raw = self
            .request("thread:created", &["thread:error"], move |raw| to_thread(raw).is_some_and(|t| t.root_message_id == root), || {
                self.emit_authed("thread:create", payload)
            })
            .await?;
        to_thread(&raw).ok_or_else(|| Error::new("the server sent a thread without an id"))
    }

    /// Voice rooms, latency and SFU numbers. Needs `view_diagnostics`, which owners hold.
    pub async fn diagnostics(&self) -> Result<Value, Error> {
        self.require("view_diagnostics")?;
        self.request("server:diagnostics", &["server:error"], |_| true, || self.emit_authed("server:diagnostics", json!({}))).await
    }

    /// Upload a picture as this bot's avatar, the way a person sets theirs. Gives its file id.
    pub async fn set_avatar(&self, image: &[u8], filename: &str, mime: &str) -> Result<String, Error> {
        self.require("upload_avatar_image")?;
        let token = self.state().access_token.clone().ok_or_else(|| self.not_joined())?;
        let (host, secure) = ws_target(&self.0.host, self.0.options.secure);
        let url = format!("{}://{host}/api/uploads/avatar", if secure { "https" } else { "http" });
        let boundary = gryt_core::http::boundary();
        let form = gryt_core::http::multipart(&[], "file", filename, mime, image, &boundary);
        let content_type = format!("multipart/form-data; boundary={boundary}");
        let body = gryt_core::http::Body { content_type: &content_type, bytes: &form };
        let res = gryt_core::http::send("POST", &url, 1 << 20, Some(&token), Some(&body)).await.map_err(|e| Error::new(e.0))?;
        let json: Value = serde_json::from_slice(&res.body).unwrap_or(Value::Null);
        match str_of(&json["avatarFileId"]).filter(|_| (200..300).contains(&res.status)) {
            Some(id) => Ok(id),
            None => Err(Error::new(
                str_of(&json["message"]).or_else(|| str_of(&json["error"])).unwrap_or_else(|| format!("{} refused the avatar ({}).", self.0.host, res.status)),
            )),
        }
    }

    /// Ask for the last `limit` messages in a channel. The server answers with `chat:history`.
    pub fn fetch(&self, conversation_id: &str, limit: u32) -> Result<(), Error> {
        self.require("read_messages")?;
        self.emit_raw("chat:fetch", json!({ "conversationId": conversation_id, "limit": limit }));
        Ok(())
    }

    /// Emit anything this SDK does not wrap. Dropped while not connected.
    pub fn emit_raw(&self, event: &str, payload: Value) {
        if let Some(out) = &self.state().out {
            let _ = out.send(socketio::encode_event(event, &[payload]));
        }
    }

    // ── Internals ──

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.0.state.lock().unwrap()
    }

    fn emit(&self, event: Event) {
        self.0.subscribers.lock().unwrap().retain(|s| s.send(event.clone()).is_ok());
    }

    fn require(&self, permission: &str) -> Result<(), Error> {
        let held = self.permissions();
        if held.iter().any(|p| p == permission) {
            return Ok(());
        }
        let list = if held.is_empty() { "nothing".to_string() } else { held.join(", ") };
        Err(Error::new(format!(
            "This bot does not have \"{permission}\" on {}. Give its role that permission in the server's role editor. It currently holds: {list}.",
            self.0.host
        )))
    }

    fn not_joined(&self) -> Error {
        Error::new(format!("Not joined to {} yet — await bot.start() first.", self.0.host))
    }

    fn emit_authed(&self, event: &str, mut payload: Value) -> Result<(), Error> {
        let s = self.state();
        let (Some(out), Some(token)) = (&s.out, &s.access_token) else { return Err(self.not_joined()) };
        payload["accessToken"] = token.as_str().into();
        let _ = out.send(socketio::encode_event(event, &[payload]));
        Ok(())
    }

    /// Emit, then answer with the first `reply` that `matches`. Any of `errors` fails it: the
    /// server mostly does not say which call a refusal answers.
    async fn request(
        &self,
        reply: &'static str,
        errors: &'static [&'static str],
        matches: impl Fn(&Value) -> bool + Send + 'static,
        emit: impl FnOnce() -> Result<(), Error>,
    ) -> Result<Value, Error> {
        let (tx, rx) = oneshot::channel();
        let id = {
            let mut s = self.state();
            if s.out.is_none() {
                return Err(self.not_joined());
            }
            s.next_waiter += 1;
            let id = s.next_waiter;
            s.waiters.push(Waiter { id, reply, errors, matches: Box::new(matches), tx });
            id
        };
        let forget = || self.state().waiters.retain(|w| w.id != id);
        if let Err(e) = emit() {
            forget();
            return Err(e);
        }
        match tokio::time::timeout(REQUEST_TIMEOUT, rx).await {
            Ok(Ok(answer)) => answer,
            Ok(Err(_)) => Err(self.not_joined()),
            Err(_) => {
                forget();
                Err(Error::new(format!("{} did not answer {reply} within {}s.", self.0.host, REQUEST_TIMEOUT.as_secs())))
            }
        }
    }

    fn to_messages(&self, items: &Value) -> Vec<Message> {
        items.as_array().map(|a| a.iter().filter_map(|m| self.to_message(m)).collect()).unwrap_or_default()
    }

    fn help_text(&self) -> String {
        let commands = self.0.commands.lock().unwrap();
        build_help_text(commands.iter().map(|c| (c.name.as_str(), &c.options)), self.prefix(), |p| self.can(p))
    }

    fn to_message(&self, raw: &Value) -> Option<Message> {
        let conversation_id = str_of(&raw["conversation_id"]).filter(|s| !s.is_empty())?;
        let message_id = str_of(&raw["message_id"]).filter(|s| !s.is_empty())?;
        let sender = str_of(&raw["sender_server_id"]).unwrap_or_default();
        let is_own = !sender.is_empty() && self.state().server_user_id.as_deref() == Some(sender.as_str());
        Some(Message {
            conversation_id,
            message_id,
            sender_nickname: str_of(&raw["sender_nickname"]),
            text: str_of(&raw["text"]),
            attachments: serde_json::from_value::<Vec<Attachment>>(raw["enriched_attachments"].clone()).unwrap_or_default(),
            created_at: str_of(&raw["created_at"]).unwrap_or_default(),
            edited_at: str_of(&raw["edited_at"]).filter(|s| !s.is_empty()),
            reply_to_message_id: str_of(&raw["reply_to_message_id"]),
            thread_id: str_of(&raw["thread_id"]),
            is_system: sender == "system",
            is_own,
            sender_server_user_id: sender,
        })
    }

    fn join(&self) {
        let o = &self.0.options;
        let mut bot = Map::new();
        bot.insert("permissions".into(), json!(o.wants));
        if let Some(d) = &o.description {
            bot.insert("description".into(), d.as_str().into());
        }
        if let Some(t) = &o.bot_token {
            bot.insert("claimToken".into(), t.as_str().into());
        }
        let nickname = o.nickname.as_deref().unwrap_or("Bot");
        self.emit_raw("server:join", json!({ "nickname": nickname, "bot": bot }));
    }

    /// Reconnects with a doubling delay, as socket.io-client does, until stopped or the
    /// server itself disconnects us.
    async fn run(self) {
        let mut delay = Duration::from_secs(1);
        loop {
            let (connected, reason) = self.connection().await;
            {
                let mut s = self.state();
                s.out = None;
                s.access_token = None;
                s.rejoin_at = None;
                s.waiters.clear();
            }
            if connected {
                delay = Duration::from_secs(1);
                self.emit(Event::Disconnected(reason.into()));
            }
            if self.state().stopped || reason == "io server disconnect" {
                return;
            }
            tokio::select! {
                _ = tokio::time::sleep(delay) => {}
                _ = self.0.stop.notified() => return,
            }
            delay = (delay * 2).min(Duration::from_secs(30));
        }
    }

    /// One socket, until it closes. Says whether it got as far as connecting, and why it ended.
    async fn connection(&self) -> (bool, &'static str) {
        let (host, secure) = ws_target(&self.0.host, self.0.options.secure);
        let Ok((stream, _)) = tokio_tungstenite::connect_async(socketio::url(&host, secure)).await else {
            return (false, "transport error");
        };
        let (mut write, mut read) = stream.split();
        let (out, mut outgoing) = mpsc::unbounded_channel::<String>();
        self.state().out = Some(out);
        let mut connected = false;
        let far = Instant::now() + Duration::from_secs(365 * 24 * 3600);

        loop {
            let (refresh_at, rejoin_at) = {
                let s = self.state();
                (s.refresh_at, s.rejoin_at)
            };
            tokio::select! {
                frame = read.next() => {
                    let text = match frame {
                        Some(Ok(Frame::Text(t))) => t,
                        Some(Ok(Frame::Ping(p))) => { let _ = write.send(Frame::Pong(p)).await; continue; }
                        Some(Ok(Frame::Close(_))) | None => return (connected, "transport close"),
                        Some(Err(_)) => return (connected, "transport error"),
                        Some(Ok(_)) => continue,
                    };
                    match socketio::decode(&text) {
                        Ok(Packet::Open(_)) => { let _ = write.send(Frame::Text(socketio::encode_connect().into())).await; }
                        Ok(Packet::Ping) => { let _ = write.send(Frame::Text(socketio::encode_pong().into())).await; }
                        Ok(Packet::Connect(_)) => { connected = true; self.join(); }
                        Ok(Packet::Disconnect) => return (connected, "io server disconnect"),
                        Ok(Packet::Close) => return (connected, "transport close"),
                        Ok(Packet::Event { name, data }) => self.on_event(&name, data.into_iter().next().unwrap_or(Value::Null)),
                        _ => {}
                    }
                }
                Some(frame) = outgoing.recv() => {
                    if write.send(Frame::Text(frame.into())).await.is_err() {
                        return (connected, "transport error");
                    }
                }
                _ = self.0.stop.notified() => {
                    let _ = write.send(Frame::Text("41".into())).await;
                    let _ = write.close().await;
                    return (connected, "io client disconnect");
                }
                _ = sleep_until(refresh_at.unwrap_or(far)), if refresh_at.is_some() => {
                    let token = { let mut s = self.state(); s.refresh_at = None; s.refresh_token.clone() };
                    self.emit_raw("token:refresh", json!({ "refreshToken": token }));
                }
                _ = sleep_until(rejoin_at.unwrap_or(far)), if rejoin_at.is_some() => {
                    self.state().rejoin_at = None;
                    if !self.state().stopped { self.join(); }
                }
            }
        }
    }

    fn on_event(&self, name: &str, payload: Value) {
        self.0.raw.lock().unwrap().retain(|s| s.send((name.to_string(), payload.clone())).is_ok());
        self.answer_waiters(name, &payload);
        match name {
            "server:challenge" => {
                let Some(identity) = self.0.identity.get() else { return };
                let nonce = str_of(&payload["nonce"]).unwrap_or_default();
                let audience = str_of(&payload["serverHost"]).unwrap_or_default();
                match identity.certificate().and_then(|c| Ok((c, identity.assertion(&audience, &nonce)?))) {
                    Ok((certificate, assertion)) => self.emit_raw("server:verify", json!({ "certificate": certificate, "assertion": assertion })),
                    Err(e) => self.emit(Event::Error(Error::new(e.to_string()))),
                }
            }
            "server:joined" => {
                let mut s = self.state();
                s.rejoin_at = None;
                s.access_token = str_of(&payload["accessToken"]);
                s.refresh_token = str_of(&payload["refreshToken"]);
                if let Some(id) = s.access_token.as_deref().and_then(server_user_id_of) {
                    s.server_user_id = Some(id);
                }
                s.refresh_at = (!s.stopped && s.refresh_token.is_some()).then(|| Instant::now() + TOKEN_REFRESH);
            }
            "token:refreshed" => {
                let mut s = self.state();
                s.access_token = str_of(&payload["accessToken"]);
                s.refresh_at = (!s.stopped && s.refresh_token.is_some()).then(|| Instant::now() + TOKEN_REFRESH);
            }
            "server:details" => self.absorb_details(&payload),
            "members:list" => {
                let Value::Array(rows) = payload else { return };
                let members: Vec<Member> = rows.into_iter().filter_map(|r| serde_json::from_value(r).ok()).collect();
                self.state().members = members.clone();
                self.emit(Event::Members(members));
            }
            "chat:new" => {
                // A bot answering its own messages loops.
                let Some(message) = self.to_message(&payload).filter(|m| !m.is_own) else { return };
                self.emit(Event::Message(message.clone()));
                tokio::spawn(self.clone().run_command(message));
            }
            "server:error" => {
                let code = str_of(&payload["error"]).or_else(|| str_of(&payload["code"]));
                // Waiting to be let in is the ordinary first run. The server does not tell a
                // waiting socket about the approval, so knock again.
                if code.as_deref() == Some("bot_not_approved") {
                    let announce = {
                        let mut s = self.state();
                        s.rejoin_at = Some(Instant::now() + WAITING_REJOIN);
                        !std::mem::replace(&mut s.announced_wait, true)
                    };
                    if announce {
                        let message = payload.as_str().map(String::from).or_else(|| str_of(&payload["message"]));
                        self.emit(Event::Waiting(message.unwrap_or_else(|| "Waiting to be approved by a server admin.".into())));
                    }
                    return;
                }
                self.emit(Event::Error(to_error(&payload)));
            }
            "chat:error" => self.emit(Event::Error(to_error(&payload))),
            _ => {}
        }
    }

    fn answer_waiters(&self, name: &str, payload: &Value) {
        let mut s = self.state();
        let mut i = 0;
        while i < s.waiters.len() {
            let w = &s.waiters[i];
            let answer = if w.reply == name && (w.matches)(payload) {
                Some(Ok(payload.clone()))
            } else if w.errors.contains(&name) {
                Some(Err(to_error(payload)))
            } else {
                None
            };
            match answer {
                Some(a) => {
                    let _ = s.waiters.swap_remove(i).tx.send(a);
                }
                None => i += 1,
            }
        }
    }

    fn absorb_details(&self, details: &Value) {
        let info = &details["server_info"];
        if !info.is_object() {
            return;
        }
        let strings = |v: &Value| -> Option<Vec<String>> { v.as_array().map(|a| a.iter().filter_map(str_of).collect()) };
        let mut permissions: Vec<String> = Vec::new();
        for p in strings(&info["permissions"]).unwrap_or_default() {
            if !permissions.contains(&p) {
                permissions.push(p);
            }
        }
        let ready = ServerInfo {
            server_id: str_of(&info["server_id"]).unwrap_or_default(),
            name: str_of(&info["name"]).unwrap_or_else(|| self.0.host.clone()),
            description: str_of(&info["description"]).unwrap_or_default(),
            permissions: permissions.clone(),
            role: str_of(&info["role"]).unwrap_or_default(),
        };
        let was_ready = {
            let mut s = self.state();
            s.server_knows = match strings(&info["permission_catalogue"]) {
                Some(c) => c.into_iter().collect(),
                None => PERMISSIONS_BEFORE_CATALOGUE.iter().map(|p| p.to_string()).collect(),
            };
            s.permissions = permissions;
            s.info.replace(ready.clone()).is_some()
        };
        if let Value::Array(rows) = &details["channels"] {
            let channels: Vec<Channel> = rows.iter().filter_map(|r| serde_json::from_value(r.clone()).ok()).collect();
            self.state().channels = channels.clone();
            self.emit(Event::Channels(channels));
        }
        // Re-sent whenever anybody's role changes, which is how a bot learns it was promoted.
        if !was_ready {
            self.emit(Event::Ready(ready));
        }
    }

    async fn run_command(self, message: Message) {
        let prefix = self.prefix();
        let Some(text) = message.text.as_deref().filter(|_| !prefix.is_empty() && !message.is_system) else { return };
        let Some(parsed) = parse_command(text, prefix) else { return };
        let Some((requires, handler)) = self.0.commands.lock().unwrap().iter().find(|c| c.name == parsed.name).map(|c| (c.options.requires.clone(), c.handler.clone())) else {
            return;
        };
        // Skipped rather than attempted, so a command that cannot post does not look like it ran.
        let missing: Vec<String> = requires.into_iter().filter(|p| !self.can(p)).collect();
        if !missing.is_empty() {
            let err = format!("Skipped \"{}\": this bot is missing {} on {}.", parsed.name, missing.join(", "), self.0.host);
            return self.emit(Event::Error(Error::new(err)));
        }
        let ctx = CommandContext { args: split_args(&parsed.rest), rest: parsed.rest, message, bot: self.clone() };
        if let Err(e) = handler(ctx).await {
            self.emit(Event::Error(e));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guesses_tls_from_the_host() {
        assert_eq!(ws_target("chat.example.com", None), ("chat.example.com".into(), true));
        assert_eq!(ws_target("localhost:5001", None), ("localhost:5001".into(), false));
        assert_eq!(ws_target("127.0.0.1", None), ("127.0.0.1".into(), false));
        assert_eq!(ws_target("localhost.example.com", None), ("localhost.example.com".into(), true));
        assert_eq!(ws_target("http://chat.example.com/", None), ("chat.example.com".into(), false));
        assert_eq!(ws_target("localhost:5001", Some(true)), ("localhost:5001".into(), true));
    }

    #[test]
    fn a_refusal_reads_error_then_code_then_message() {
        let e = to_error(&json!({ "error": "rate_limited", "message": "" }));
        assert_eq!((e.message.as_str(), e.code.as_deref()), ("rate_limited", Some("rate_limited")));
        assert_eq!(to_error(&json!({ "code": "x", "message": "Nope" })).message, "Nope");
        assert_eq!(to_error(&json!("plain")).message, "plain");
        assert_eq!(to_error(&json!({})).message, "Server refused");
    }

    #[test]
    fn reads_its_own_id_out_of_the_token() {
        let claims = gryt_core::identity::b64url(br#"{"serverUserId":"u_7"}"#);
        assert_eq!(server_user_id_of(&format!("e30.{claims}.sig")).as_deref(), Some("u_7"));
        assert_eq!(server_user_id_of("not a token"), None);
    }

    #[test]
    fn can_is_false_before_ready_and_true_for_what_the_server_does_not_know() {
        let bot = GrytBot::new(GrytBotOptions { host: "localhost:1".into(), ..Default::default() });
        assert!(!bot.can("send_messages"));
        bot.absorb_details(&json!({ "server_info": { "permissions": ["send_messages"], "permission_catalogue": ["send_messages", "kick_members"] } }));
        assert!(bot.can("send_messages"));
        assert!(!bot.can("kick_members"));
        assert!(bot.can("from_a_newer_server"));
        assert!(bot.require("kick_members").unwrap_err().message.contains("It currently holds: send_messages."));
    }

    #[test]
    fn a_help_listing_comes_first_and_a_re_registration_keeps_its_place() {
        let bot = GrytBot::new(GrytBotOptions { host: "h".into(), ..Default::default() });
        let none = || CommandOptions::default();
        bot.command("Ping", |_| async { Ok(()) }, none()).command("say", |_| async { Ok(()) }, none());
        bot.command("ping", |_| async { Ok(()) }, CommandOptions { description: Some("again".into()), requires: vec![] });
        bot.absorb_details(&json!({ "server_info": { "permissions": ["send_messages"] } }));
        assert_eq!(bot.help_text(), "`!help` — What I can do here\n`!ping` — again\n`!say`");
    }

    #[test]
    fn a_thread_needs_both_ids_and_defaults_the_rest() {
        assert_eq!(to_thread(&json!({ "thread_id": "t" })), None);
        let t = to_thread(&json!({ "thread_id": "t", "root_message_id": "m" })).unwrap();
        assert_eq!((t.status.as_str(), t.reply_count, t.title, t.last_message_at.as_str()), ("open", 0, None, ""));
    }

    #[tokio::test]
    async fn set_avatar_posts_the_file_with_the_token_and_reads_the_id() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let host = listener.local_addr().unwrap().to_string();
        let server = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut got = vec![0u8; 4096];
            let n = sock.read(&mut got).await.unwrap();
            let reply = r#"{"avatarFileId":"f_1"}"#;
            sock.write_all(format!("HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{reply}", reply.len()).as_bytes()).await.unwrap();
            String::from_utf8_lossy(&got[..n]).into_owned()
        });
        let bot = GrytBot::new(GrytBotOptions { host, ..Default::default() });
        assert!(bot.set_avatar(b"x", "a.png", "image/png").await.unwrap_err().message.contains("upload_avatar_image"));
        {
            let mut s = bot.state();
            s.permissions = vec!["upload_avatar_image".into()];
            s.access_token = Some("tok".into());
        }
        assert_eq!(bot.set_avatar(b"PNGDATA", "a.png", "image/png").await.unwrap(), "f_1");
        let request = server.await.unwrap();
        assert!(request.starts_with("POST /api/uploads/avatar HTTP/1.1"));
        assert!(request.to_lowercase().contains("authorization: bearer tok"));
        assert!(request.contains("filename=\"a.png\"") && request.contains("PNGDATA"));
    }
}
