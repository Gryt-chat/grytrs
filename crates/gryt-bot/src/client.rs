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
const TOKEN_REFRESH: Duration = Duration::from_secs(10 * 60);
const WAITING_REJOIN: Duration = Duration::from_secs(15);
const IDENTITY_TIMEOUT: Duration = Duration::from_millis(gryt_core::session::IDENTITY_TIMEOUT_MS);

/// How a bot connects and what it asks for. Only `host` is required.
pub struct GrytBotOptions {
    /// The server to join, like `chat.example.com` or `localhost:5001`. The scheme is optional.
    pub host: String,
    /// The name in the member list. `Bot` when None.
    pub nickname: Option<String>,
    /// Where the key file lives, created on the first run. `./gryt-bot-identity.json` when None.
    pub identity_path: Option<PathBuf>,
    /// An identity you load yourself. When set, `identity_path` is ignored.
    pub identity: Option<BotIdentity>,
    /// Permissions to ask the admin for. Only the first run's request counts.
    pub wants: Vec<Permission>,
    /// One line shown to the admin beside the request. Say what the bot is for.
    pub description: Option<String>,
    /// A single-use token from a registration an admin set up, so there's no approval to wait for.
    pub bot_token: Option<String>,
    /// The command prefix, `!` when None. An empty string turns commands off.
    pub prefix: Option<String>,
    /// Whether to register the built-in `help` command. True by default.
    pub help_command: bool,
    /// Force TLS on or off. None uses TLS for anything but localhost, and a scheme in `host` overrides both.
    pub secure: Option<bool>,
    /// The host the server's sign-in challenge has to name, when a proxy makes it differ from `host`. None means `host`.
    pub expected_host: Option<String>,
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
            expected_host: None,
        }
    }
}

/// What `GrytBot::events` delivers.
#[derive(Debug, Clone)]
pub enum Event {
    /// The bot is in. Sent once, even across reconnects.
    Ready(ServerInfo),
    /// A new message from anyone but this bot.
    Message(Message),
    /// The whole member list, each time the server sends it.
    Members(Vec<Member>),
    /// The channels this bot can see, each time the server sends them.
    Channels(Vec<Channel>),
    /// Something went wrong, like a refusal from the server, a skipped command or a command handler's error.
    Error(Error),
    /// Waiting for an admin to approve the bot. Sent once, with the server's message.
    Waiting(String),
    /// The connection dropped, with the reason. The bot reconnects unless it was stopped or the server closed it.
    Disconnected(String),
}

/// What a command handler gets.
pub struct CommandContext {
    /// The message that invoked the command.
    pub message: Message,
    /// Everything after the command word, trimmed. Empty when there's nothing.
    pub rest: String,
    /// `rest` split on whitespace, without empty entries.
    pub args: Vec<String>,
    bot: GrytBot,
}

impl CommandContext {
    /// Posts `text` in the command's channel without quoting the message. Needs `send_messages`.
    pub async fn reply(&self, text: &str) -> Result<(), Error> {
        self.bot.send(&self.message.conversation_id, text, SendOptions::default()).await.map(drop)
    }

    /// Reacts to the command's message. Needs `add_reactions`.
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

/// Extras for `GrytBot::send`.
#[derive(Debug, Clone, Default)]
pub struct SendOptions {
    /// The id of the message this replies to.
    pub reply_to: Option<String>,
    /// Posts in this thread instead of the channel.
    pub thread_id: Option<String>,
}

/// Which page to fetch. The default is the newest 50.
#[derive(Debug, Clone, Default)]
pub struct Page {
    /// How many messages, 50 when None.
    pub limit: Option<u32>,
    /// An ISO 8601 timestamp. Only older messages come back.
    pub before: Option<String>,
    /// Sent to the server, but Gryt servers page by `before` only.
    pub before_message_id: Option<String>,
}

/// Search filters. With no query, sender, date or channel set, the server finds nothing.
#[derive(Debug, Clone, Default)]
pub struct SearchOptions {
    pub query: Option<String>,
    /// Search only this channel.
    pub conversation_id: Option<String>,
    /// Only messages from this member.
    pub sender_server_user_id: Option<String>,
    /// Only messages older than this ISO 8601 timestamp.
    pub before: Option<String>,
    /// Only messages newer than this ISO 8601 timestamp.
    pub after: Option<String>,
    /// How many hits. The server sends 25 when None and caps it at 50.
    pub limit: Option<u32>,
}

/// A page of a channel, oldest first.
#[derive(Debug, Clone)]
pub struct History {
    pub messages: Vec<Message>,
    /// The threads started on messages in this page.
    pub threads: Vec<ThreadSummary>,
    /// Whether there are older messages to fetch.
    pub has_more: bool,
}

/// A page of a thread's replies, oldest first.
#[derive(Debug, Clone)]
pub struct ThreadPage {
    pub thread: Option<ThreadSummary>,
    /// The message the thread was started on. Only on the first page, None once `before` is set.
    pub root: Option<Message>,
    pub replies: Vec<Message>,
    /// Whether there are older replies to fetch.
    pub has_more: bool,
}

/// What `GrytBot::search` found.
#[derive(Debug, Clone)]
pub struct SearchResults {
    pub hits: Vec<SearchHit>,
    /// How many messages matched in all, which can be more than `hits`.
    pub total: u64,
}

struct Pending<'a> {
    bot: &'a GrytBot,
    id: u64,
}

impl Drop for Pending<'_> {
    fn drop(&mut self) {
        self.bot.state().waiters.retain(|w| w.id != self.id);
    }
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
    identify: Option<(String, Instant)>,
    proved_key: Option<String>,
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

/// A bot on one Gryt server. Clones share the same connection.
#[derive(Clone)]
pub struct GrytBot(Arc<Inner>);

// socket.io-client's randomizationFactor of 0.5, so bots dropped together don't reconnect together.
fn jittered(delay: Duration) -> Duration {
    let r = rand_core::RngCore::next_u32(&mut rand_core::OsRng) as f64 / u32::MAX as f64;
    delay.mul_f64(0.5 + r)
}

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

fn paged(mut payload: Value, page: &Page) -> Value {
    set_some(&mut payload, "before", &page.before);
    set_some(&mut payload, "beforeMessageId", &page.before_message_id);
    payload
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

fn server_user_id_of(token: &str) -> Option<String> {
    let payload = token.split('.').nth(1)?;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(payload).ok()?;
    str_of(&serde_json::from_slice::<Value>(&bytes).ok()?["serverUserId"])
}

impl GrytBot {
    /// Sets up the bot and its `help` command. Nothing connects until `start`.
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

    /// The host as given in the options.
    pub fn host(&self) -> &str {
        &self.0.host
    }

    /// The command prefix in use.
    pub fn prefix(&self) -> &str {
        self.0.options.prefix.as_deref().unwrap_or(DEFAULT_PREFIX)
    }

    /// What the server says this bot may do here. Empty until it's in.
    pub fn permissions(&self) -> Vec<Permission> {
        self.state().permissions.clone()
    }

    /// The last member list the server sent. Empty until it has sent one.
    pub fn members(&self) -> Vec<Member> {
        self.state().members.clone()
    }

    /// The channels this bot can see. Empty until it's in.
    pub fn channels(&self) -> Vec<Channel> {
        self.state().channels.clone()
    }

    /// The server's view of this bot. None until it's in.
    pub fn server_info(&self) -> Option<ServerInfo> {
        self.state().info.clone()
    }

    /// Whether the bot holds `permission`. False until it's in, and true for one the server doesn't know about.
    pub fn can(&self, permission: &str) -> bool {
        let s = self.state();
        s.info.is_some() && (s.permissions.iter().any(|p| p == permission) || !s.server_knows.contains(permission))
    }

    /// A new event channel. Each call gets its own, starting from now.
    pub fn events(&self) -> mpsc::UnboundedReceiver<Event> {
        let (tx, rx) = mpsc::unbounded_channel();
        self.0.subscribers.lock().unwrap().push(tx);
        rx
    }

    /// Every socket event as name and payload, for anything this crate doesn't wrap.
    pub fn raw_events(&self) -> mpsc::UnboundedReceiver<(String, Value)> {
        let (tx, rx) = mpsc::unbounded_channel();
        self.0.raw.lock().unwrap().push(tx);
        rx
    }

    /// Registers a command. Names are case-insensitive, and registering a name again replaces the handler.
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

    /// Connects and returns once the bot is in, which on a first run waits for an admin. The first error before that fails it.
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

    /// Disconnects and stops reconnecting.
    pub fn stop(&self) {
        self.state().stopped = true;
        self.0.stop.notify_one();
    }

    /// Posts `text` in a channel and returns it once the server has saved it. Needs `send_messages`.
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

    /// Reacts to a message with an emoji. Needs `add_reactions`, and Ok only means it was sent.
    pub fn react(&self, conversation_id: &str, message_id: &str, reaction_src: &str) -> Result<(), Error> {
        self.require("add_reactions")?;
        self.emit_authed("chat:react", json!({ "conversationId": conversation_id, "messageId": message_id, "reactionSrc": reaction_src }))
    }

    /// Deletes a message, needing `delete_own_messages` when `own` is set and `manage_messages` otherwise. Ok only means it was sent.
    pub fn delete(&self, conversation_id: &str, message_id: &str, own: bool) -> Result<(), Error> {
        self.require(if own { "delete_own_messages" } else { "manage_messages" })?;
        self.emit_authed("chat:delete", json!({ "conversationId": conversation_id, "messageId": message_id }))
    }

    /// Shows the typing indicator in a channel or thread for about 8 seconds. Needs `send_messages`.
    pub fn typing(&self, conversation_id: &str, thread_id: Option<&str>) -> Result<(), Error> {
        self.require("send_messages")?;
        self.emit_raw("chat:typing", json!({ "conversationId": conversation_id, "threadId": thread_id }));
        Ok(())
    }

    /// Takes the typing indicator down now instead of after 8 seconds.
    pub fn stop_typing(&self, conversation_id: &str, thread_id: Option<&str>) {
        self.emit_raw("chat:stop_typing", json!({ "conversationId": conversation_id, "threadId": thread_id }));
    }

    /// Sets the line under the bot's name in the member list. None clears it, and setting one needs `set_activity`.
    pub fn set_activity(&self, text: Option<&str>) -> Result<(), Error> {
        if text.is_some() {
            self.require("set_activity")?;
        }
        self.emit_raw("presence:activity", json!({ "activity": text.unwrap_or("") }));
        Ok(())
    }

    /// A page of a channel's messages. Needs `read_messages`.
    pub async fn history(&self, conversation_id: &str, page: Page) -> Result<History, Error> {
        self.require("read_messages")?;
        let payload = paged(json!({ "conversationId": conversation_id, "limit": page.limit.unwrap_or(50) }), &page);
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

    /// A page of a thread's replies. Needs `read_messages`.
    pub async fn thread(&self, conversation_id: &str, thread_id: &str, page: Page) -> Result<ThreadPage, Error> {
        self.require("read_messages")?;
        let payload = paged(json!({ "conversationId": conversation_id, "threadId": thread_id, "limit": page.limit.unwrap_or(50) }), &page);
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

    /// Searches the text channels this bot can read. Needs `read_messages`, and errors if the server refuses.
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

    /// Starts a thread on a message, or returns the one it already has. Needs `send_messages`.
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

    /// The server's voice room, latency and SFU numbers as raw JSON. Needs `view_diagnostics`.
    pub async fn diagnostics(&self) -> Result<Value, Error> {
        self.require("view_diagnostics")?;
        self.request("server:diagnostics", &["server:error"], |_| true, || self.emit_authed("server:diagnostics", json!({}))).await
    }

    /// Uploads `image` as the bot's avatar and returns its file id. Needs `upload_avatar_image`.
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

    /// Asks for the last `limit` messages without waiting. The answer only comes as a raw `chat:history` event, so `history` is usually what you want.
    pub fn fetch(&self, conversation_id: &str, limit: u32) -> Result<(), Error> {
        self.require("read_messages")?;
        self.emit_raw("chat:fetch", json!({ "conversationId": conversation_id, "limit": limit }));
        Ok(())
    }

    /// Sends a socket event as is, with no access token or permission check. Does nothing while disconnected.
    pub fn emit_raw(&self, event: &str, payload: Value) {
        if let Some(out) = &self.state().out {
            let _ = out.send(socketio::encode_event(event, &[payload]));
        }
    }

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
        let _pending = Pending { bot: self, id };
        emit()?;
        match tokio::time::timeout(REQUEST_TIMEOUT, rx).await {
            Ok(Ok(answer)) => answer,
            Ok(Err(_)) => Err(self.not_joined()),
            Err(_) => {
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

    fn identify(&self) {
        let nonce = gryt_core::server_pins::client_nonce();
        self.state().identify = Some((nonce.clone(), Instant::now() + IDENTITY_TIMEOUT));
        self.emit_raw("server:identify", json!({ "clientNonce": nonce }));
    }

    // The bot keeps no pin store, so an empty Pins only checks the proof and names the key this connection proved.
    fn settle_identity(&self, proof: Option<&str>, vouches: &[String]) {
        use gryt_core::server_pins::{Decision, Failure, Pins, Thrown};
        let Some((nonce, _)) = self.state().identify.take() else { return };
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
        match Pins::default().evaluate(&self.0.host, proof, &nonce, vouches, now).unwrap_or_else(|Thrown(why)| Decision::Block(Failure::Malformed(why))) {
            Decision::Block(f) => self.refuse(format!("{} did not prove its identity: {}", self.0.host, f.detail())),
            Decision::Pin { key_id, .. } | Decision::Trusted { key_id, .. } | Decision::Rotated { key_id, .. } => {
                self.state().proved_key = Some(key_id);
                self.join();
            }
            Decision::Unauthenticated => self.join(),
        }
    }

    fn refuse(&self, why: String) {
        self.emit(Event::Error(Error::new(why)));
        self.stop();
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

    async fn run(self) {
        let mut delay = Duration::from_secs(1);
        loop {
            let (connected, reason) = self.connection().await;
            {
                let mut s = self.state();
                s.out = None;
                s.access_token = None;
                s.rejoin_at = None;
                s.identify = None;
                s.proved_key = None;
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
                _ = tokio::time::sleep(jittered(delay)) => {}
                _ = self.0.stop.notified() => return,
            }
            delay = (delay * 2).min(Duration::from_secs(30));
        }
    }

    async fn connection(&self) -> (bool, &'static str) {
        let (host, secure) = ws_target(&self.0.host, self.0.options.secure);
        let Ok((stream, _)) = gryt_core::tls::ws_connect(socketio::url(&host, secure), false).await else {
            return (false, "transport error");
        };
        let (mut write, mut read) = stream.split();
        let (out, mut outgoing) = mpsc::unbounded_channel::<String>();
        self.state().out = Some(out);
        let mut connected = false;
        let far = Instant::now() + Duration::from_secs(365 * 24 * 3600);
        let (mut heard, mut silence) = (Instant::now(), Duration::from_secs(45));

        loop {
            let (refresh_at, rejoin_at, identify_at) = {
                let s = self.state();
                (s.refresh_at, s.rejoin_at, s.identify.as_ref().map(|(_, at)| *at))
            };
            tokio::select! {
                frame = read.next() => {
                    heard = Instant::now();
                    let text = match frame {
                        Some(Ok(Frame::Text(t))) => t,
                        Some(Ok(Frame::Ping(p))) => { let _ = write.send(Frame::Pong(p)).await; continue; }
                        Some(Ok(Frame::Close(_))) | None => return (connected, "transport close"),
                        Some(Err(_)) => return (connected, "transport error"),
                        Some(Ok(_)) => continue,
                    };
                    match socketio::decode(&text) {
                        Ok(Packet::Open(h)) => {
                            if h.ping_interval_ms > 0 { silence = Duration::from_millis(h.ping_interval_ms + h.ping_timeout_ms); }
                            let _ = write.send(Frame::Text(socketio::encode_connect().into())).await;
                        }
                        Ok(Packet::Ping) => { let _ = write.send(Frame::Text(socketio::encode_pong().into())).await; }
                        Ok(Packet::Connect(_)) => { connected = true; self.identify(); }
                        Ok(Packet::Disconnect) => return (connected, "io server disconnect"),
                        Ok(Packet::Close) => return (connected, "transport close"),
                        Ok(Packet::Event { name, data }) => self.on_event(&name, data.first().cloned().unwrap_or(Value::Null), data.get(1)),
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
                _ = sleep_until(heard + silence) => return (connected, "ping timeout"),
                _ = sleep_until(refresh_at.unwrap_or(far)), if refresh_at.is_some() => {
                    let token = { let mut s = self.state(); s.refresh_at = None; s.refresh_token.clone() };
                    self.emit_raw("token:refresh", json!({ "refreshToken": token, "rotate": true }));
                }
                _ = sleep_until(identify_at.unwrap_or(far)), if identify_at.is_some() => self.settle_identity(None, &[]),
                _ = sleep_until(rejoin_at.unwrap_or(far)), if rejoin_at.is_some() => {
                    self.state().rejoin_at = None;
                    if !self.state().stopped { self.join(); }
                }
            }
        }
    }

    fn on_event(&self, name: &str, payload: Value, metadata: Option<&Value>) {
        self.0.raw.lock().unwrap().retain(|s| s.send((name.to_string(), payload.clone())).is_ok());
        self.answer_waiters(name, &payload, metadata);
        match name {
            "server:identity" => {
                let vouches: Vec<String> = payload["vouches"].as_array().map(|a| a.iter().filter_map(str_of).collect()).unwrap_or_default();
                self.settle_identity(payload["proof"].as_str(), &vouches);
            }
            "server:challenge" => {
                let Some(identity) = self.0.identity.get() else { return };
                let nonce = str_of(&payload["nonce"]).unwrap_or_default();
                let audience = str_of(&payload["serverHost"]).unwrap_or_default();
                let o = &self.0.options;
                let expected = ws_target(o.expected_host.as_deref().filter(|h| !h.is_empty()).unwrap_or(&self.0.host), o.secure).0;
                if !gryt_core::challenge_host::challenge_host_matches(&expected, &audience) {
                    return self.refuse(format!("The join request names {audience:?}, not {expected}. Not signing in."));
                }
                let proved = self.state().proved_key.clone();
                let server_key = match gryt_core::challenge_host::bind_challenge_to_server(payload["serverKey"].as_str(), proved.as_deref()) {
                    Ok(k) => k,
                    Err(why) => return self.refuse(why.into()),
                };
                match identity.certificate().and_then(|c| Ok((c, identity.bound_assertion(&audience, &nonce, server_key)?))) {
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
                if let Some(t) = str_of(&payload["refreshToken"]) {
                    s.refresh_token = Some(t);
                }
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
                let Some(message) = self.to_message(&payload).filter(|m| !m.is_own) else { return };
                self.emit(Event::Message(message.clone()));
                tokio::spawn(self.clone().run_command(message));
            }
            "server:error" => {
                let code = str_of(&payload["error"]).or_else(|| str_of(&payload["code"]));
                // Waiting to be let in is the first run; the server never reports the approval to a waiting socket, so knock again.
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

    fn answer_waiters(&self, name: &str, payload: &Value, metadata: Option<&Value>) {
        let mut s = self.state();
        let correlation = metadata.filter(|m| m["nonce"].is_string()).or_else(|| payload["nonce"].is_string().then_some(payload));
        let mut candidates = s.waiters.iter().filter(|w| {
            w.errors.contains(&name) && correlation.is_none_or(|m| w.reply == "chat:new" && (w.matches)(m))
        });
        let rejected = candidates.next().map(|w| w.id).filter(|_| candidates.next().is_none());
        let mut i = 0;
        while i < s.waiters.len() {
            let w = &s.waiters[i];
            let answer = if w.reply == name && (w.matches)(payload) {
                Some(Ok(payload.clone()))
            } else if rejected == Some(w.id) {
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
    fn an_older_page_sends_the_oldest_message_id_next_to_its_time() {
        let page = Page { limit: None, before: Some("2026-01-01T00:00:01.000Z".into()), before_message_id: Some("m2".into()) };
        assert_eq!(paged(json!({ "limit": 50 }), &page), json!({ "limit": 50, "before": "2026-01-01T00:00:01.000Z", "beforeMessageId": "m2" }));
        assert_eq!(paged(json!({ "limit": 50 }), &Page::default()), json!({ "limit": 50 }));
    }

    #[test]
    fn errors_only_resolve_a_correlated_or_unambiguous_waiter() {
        let bot = GrytBot::new(GrytBotOptions::default());
        let mut replies = Vec::new();
        for (id, reply, nonce) in [(1, "chat:new", "a"), (2, "chat:new", "b"), (3, "chat:history", "")] {
            let (tx, rx) = oneshot::channel();
            bot.state().waiters.push(Waiter {
                id, reply, errors: &["chat:error"], matches: Box::new(move |m| m["nonce"] == nonce), tx,
            });
            replies.push(rx);
        }
        bot.on_event("chat:error", json!("ambiguous"), None);
        assert_eq!(bot.state().waiters.len(), 3);
        bot.on_event("chat:error", json!("rejected"), Some(&json!({"nonce":"b"})));
        assert!(replies[1].try_recv().unwrap().is_err());
        bot.on_event("chat:new", json!({"nonce":"a"}), None);
        assert!(replies[0].try_recv().unwrap().is_ok());
        bot.on_event("chat:error", json!("late"), Some(&json!({"nonce":"b"})));
        assert_eq!(bot.state().waiters.len(), 1);
        bot.on_event("chat:error", json!("refused"), None);
        assert!(replies[2].try_recv().unwrap().is_err());
    }

    #[tokio::test]
    async fn cancelling_a_request_removes_its_waiter() {
        let bot = GrytBot::new(GrytBotOptions::default());
        let (tx, _rx) = mpsc::unbounded_channel();
        bot.state().out = Some(tx);
        {
            let request = bot.request("reply", &[], |_| true, || Ok(()));
            tokio::pin!(request);
            assert!(request.as_mut().poll(&mut std::task::Context::from_waker(std::task::Waker::noop())).is_pending());
            assert_eq!(bot.state().waiters.len(), 1);
        }
        assert!(bot.state().waiters.is_empty());
    }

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
            // The client writes the headers and the body separately, so one read can stop short of the file.
            let (mut got, mut buf) = (Vec::new(), [0u8; 4096]);
            loop {
                let n = sock.read(&mut buf).await.unwrap();
                got.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&got).to_lowercase();
                let len = text.split("content-length: ").nth(1).and_then(|v| v.lines().next()?.trim().parse::<usize>().ok());
                if n == 0 || text.split_once("\r\n\r\n").zip(len).is_some_and(|((_, body), len)| body.len() >= len) {
                    break;
                }
            }
            let reply = r#"{"avatarFileId":"f_1"}"#;
            sock.write_all(format!("HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{reply}", reply.len()).as_bytes()).await.unwrap();
            String::from_utf8_lossy(&got).into_owned()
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

    #[test]
    fn reconnect_delay_stays_within_half_either_side() {
        for _ in 0..200 {
            let d = jittered(Duration::from_secs(10));
            assert!(d >= Duration::from_secs(5) && d <= Duration::from_secs(15));
        }
    }

    fn proving_bot() -> (GrytBot, mpsc::UnboundedReceiver<String>, mpsc::UnboundedReceiver<Event>) {
        let identity = gryt_core::identity::Identity::generate_bot();
        let bot = GrytBot::new(GrytBotOptions { host: "chat.example.com".into(), identity: Some(identity), help_command: false, ..Default::default() });
        let (tx, rx) = mpsc::unbounded_channel();
        bot.state().out = Some(tx);
        let events = bot.events();
        (bot, rx, events)
    }

    fn sent(rx: &mut mpsc::UnboundedReceiver<String>) -> Vec<(String, Value)> {
        std::iter::from_fn(|| rx.try_recv().ok())
            .filter_map(|f| match socketio::decode(&f) {
                Ok(Packet::Event { name, data }) => Some((name, data.into_iter().next().unwrap_or(Value::Null))),
                _ => None,
            })
            .collect()
    }

    fn proof_for(nonce: &str) -> (String, String) {
        let server = gryt_core::identity::Identity::generate_bot();
        let k = server.public_jwk();
        let header = json!({ "alg": "ES256", "jwk": { "crv": k.crv, "kty": k.kty, "x": k.x, "y": k.y } });
        (server.sign_jws_with_header(&header.to_string(), &json!({ "nonce": nonce }).to_string()), k.thumbprint())
    }

    fn answer(bot: &GrytBot, rx: &mut mpsc::UnboundedReceiver<String>, server_key: Option<&str>) -> Option<Value> {
        answer_as(bot, rx, "chat.example.com", server_key)
    }

    fn answer_as(bot: &GrytBot, rx: &mut mpsc::UnboundedReceiver<String>, server_host: &str, server_key: Option<&str>) -> Option<Value> {
        let mut challenge = json!({ "nonce": "n1", "serverHost": server_host });
        if let Some(k) = server_key {
            challenge["serverKey"] = k.into();
        }
        bot.on_event("server:challenge", challenge, None);
        let (name, verify) = sent(rx).into_iter().next()?;
        assert_eq!(name, "server:verify");
        let (_, claims, _) = gryt_core::identity::jws_parts(verify["assertion"].as_str().unwrap()).unwrap();
        Some(serde_json::from_str(&claims).unwrap())
    }

    #[test]
    fn signs_the_server_key_this_connection_proved_into_the_assertion() {
        let (bot, mut rx, _events) = proving_bot();
        bot.identify();
        let (name, identify) = sent(&mut rx).remove(0);
        assert_eq!(name, "server:identify");
        let (proof, key) = proof_for(identify["clientNonce"].as_str().unwrap());
        bot.on_event("server:identity", json!({ "proof": proof, "vouches": [] }), None);
        assert_eq!(sent(&mut rx)[0].0, "server:join");
        assert_eq!(answer(&bot, &mut rx, Some(&key)).unwrap()["server_key"], key.as_str());
        assert_eq!(answer(&bot, &mut rx, None).unwrap()["server_key"], key.as_str());
    }

    #[test]
    fn refuses_a_challenge_naming_a_key_this_connection_did_not_prove() {
        let (bot, mut rx, mut events) = proving_bot();
        bot.identify();
        let nonce = sent(&mut rx)[0].1["clientNonce"].as_str().unwrap().to_string();
        bot.on_event("server:identity", json!({ "proof": proof_for(&nonce).0 }), None);
        sent(&mut rx);
        assert!(answer(&bot, &mut rx, Some("key-of-another-server")).is_none());
        assert!(matches!(events.try_recv(), Ok(Event::Error(_))));
        assert!(bot.state().stopped);

        let (bot, mut rx, _events) = proving_bot();
        bot.identify();
        sent(&mut rx);
        bot.settle_identity(None, &[]);
        sent(&mut rx);
        assert!(answer(&bot, &mut rx, Some("k")).is_none());
    }

    #[test]
    fn an_old_server_that_proves_nothing_and_names_no_key_still_lets_it_in() {
        let (bot, mut rx, _events) = proving_bot();
        bot.identify();
        sent(&mut rx);
        bot.on_event("server:identity", json!({ "error": "identity_unavailable" }), None);
        assert_eq!(sent(&mut rx)[0].0, "server:join");
        assert!(answer(&bot, &mut rx, None).unwrap().get("server_key").is_none());
    }

    #[test]
    fn signs_only_for_the_host_it_dialled_or_the_one_it_was_told_to_expect() {
        let (bot, mut rx, _events) = proving_bot();
        assert!(answer_as(&bot, &mut rx, "CHAT.example.com.", None).is_some());

        let (bot, mut rx, mut events) = proving_bot();
        assert!(answer_as(&bot, &mut rx, "other.example.com", None).is_none());
        assert!(matches!(events.try_recv(), Ok(Event::Error(_))));
        assert!(bot.state().stopped);

        let identity = gryt_core::identity::Identity::generate_bot();
        let options = GrytBotOptions { host: "http://gryt-server:5000".into(), expected_host: Some("chat.example.com".into()), identity: Some(identity), ..Default::default() };
        let bot = GrytBot::new(options);
        let (tx, mut rx) = mpsc::unbounded_channel();
        bot.state().out = Some(tx);
        assert_eq!(answer_as(&bot, &mut rx, "chat.example.com", None).unwrap()["aud"], "chat.example.com");
        assert!(answer_as(&bot, &mut rx, "gryt-server:5000", None).is_none());
    }

    #[test]
    fn an_empty_expected_host_means_the_host_it_dialled() {
        let identity = gryt_core::identity::Identity::generate_bot();
        let options = GrytBotOptions { host: "chat.example.com".into(), expected_host: Some(String::new()), identity: Some(identity), ..Default::default() };
        let bot = GrytBot::new(options);
        let (tx, mut rx) = mpsc::unbounded_channel();
        bot.state().out = Some(tx);
        assert_eq!(answer_as(&bot, &mut rx, "chat.example.com", None).unwrap()["aud"], "chat.example.com");
    }

    #[test]
    fn a_proof_for_another_nonce_stops_it_before_joining() {
        let (bot, mut rx, mut events) = proving_bot();
        bot.identify();
        sent(&mut rx);
        bot.on_event("server:identity", json!({ "proof": proof_for("replayed").0 }), None);
        assert!(sent(&mut rx).is_empty());
        assert!(matches!(events.try_recv(), Ok(Event::Error(_))));
    }

    #[tokio::test]
    async fn a_silent_server_times_out_after_interval_plus_timeout() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let mut ws = tokio_tungstenite::accept_async(listener.accept().await.unwrap().0).await.unwrap();
            ws.send(Frame::Text(r#"0{"sid":"a","pingInterval":100,"pingTimeout":50}"#.into())).await.unwrap();
            tokio::time::sleep(Duration::from_secs(30)).await;
        });
        let bot = GrytBot::new(GrytBotOptions { host: format!("127.0.0.1:{port}"), secure: Some(false), ..GrytBotOptions::default() });
        let at = std::time::Instant::now();
        let ended = tokio::time::timeout(Duration::from_secs(5), bot.connection()).await.unwrap();
        assert_eq!(ended, (false, "ping timeout"));
        assert!(at.elapsed() >= Duration::from_millis(150));
    }
}
