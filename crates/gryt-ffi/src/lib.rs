use std::collections::VecDeque;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use gryt_core::identity::{Identity, SELF_ISSUER};
use gryt_core::protocol::Message;
use gryt_core::seed::{identity_scope_for, local_identity, SEED_BYTES};
use gryt_core::server_pins::Pins;
use gryt_core::session::{Command, Event, Session, State};
use gryt_session::connection::{self, Attempt, Dropped};
use gryt_session::dm_feeds;
use gryt_session::state::ServerState;
use gryt_session::storage::{load_pins, save_pins, seed_or_create, Storage};
use serde_json::{json, Value};
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};
use tokio::sync::Notify;

mod dm;

type EventCallback = extern "C" fn(*mut c_void, *const c_char);

struct Listener {
    callback: EventCallback,
    user_data: *mut c_void,
}

// SAFETY: gryt.h asks for a callback any thread may call; Outbox's Mutex keeps calls to one at a time.
unsafe impl Send for Listener {}

impl Listener {
    fn deliver(&self, event: &Value) {
        let json = CString::new(event.to_string()).expect("no NUL in JSON");
        (self.callback)(self.user_data, json.as_ptr());
    }
}

#[derive(Default)]
struct Outbox {
    queue: VecDeque<Value>,
    listener: Option<Listener>,
}

type Events = Arc<Mutex<Outbox>>;

pub struct GrytSession {
    events: Events,
    link: Mutex<Option<Link>>,
    storage: Option<Arc<HostStorage>>,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct GrytStorage {
    ctx: *mut c_void,
    get: Option<extern "C" fn(*mut c_void, *const c_char, *mut GrytValue) -> c_int>,
    put: Option<extern "C" fn(*mut c_void, *const c_char, *const u8, usize) -> c_int>,
    delete_key: Option<extern "C" fn(*mut c_void, *const c_char) -> c_int>,
    get_seed: Option<extern "C" fn(*mut c_void, *mut GrytValue) -> c_int>,
    put_seed: Option<extern "C" fn(*mut c_void, *const u8, usize) -> c_int>,
}

pub struct GrytValue(Option<Vec<u8>>);

struct Callbacks {
    ctx: *mut c_void,
    get: extern "C" fn(*mut c_void, *const c_char, *mut GrytValue) -> c_int,
    put: extern "C" fn(*mut c_void, *const c_char, *const u8, usize) -> c_int,
    delete: extern "C" fn(*mut c_void, *const c_char) -> c_int,
    get_seed: extern "C" fn(*mut c_void, *mut GrytValue) -> c_int,
    put_seed: extern "C" fn(*mut c_void, *const u8, usize) -> c_int,
}

// SAFETY: the header asks for callbacks any thread may call; the Mutex keeps them to one at a time.
unsafe impl Send for Callbacks {}

struct HostStorage(Mutex<Callbacks>);

fn done(what: &str, status: c_int) -> Result<(), String> {
    if status == 0 { Ok(()) } else { Err(format!("the app's storage couldn't {what} ({status})")) }
}

fn c_key(key: &str) -> CString {
    CString::new(key).expect("keys have no NUL")
}

impl Storage for HostStorage {
    fn get(&self, key: &str) -> Result<Option<Vec<u8>>, String> {
        let c = self.0.lock().expect("storage");
        let mut out = GrytValue(None);
        done("read", (c.get)(c.ctx, c_key(key).as_ptr(), &mut out))?;
        Ok(out.0)
    }
    fn put(&self, key: &str, value: &[u8]) -> Result<(), String> {
        let c = self.0.lock().expect("storage");
        done("save", (c.put)(c.ctx, c_key(key).as_ptr(), value.as_ptr(), value.len()))
    }
    fn delete(&self, key: &str) -> Result<(), String> {
        let c = self.0.lock().expect("storage");
        done("delete", (c.delete)(c.ctx, c_key(key).as_ptr()))
    }
    fn seed(&self) -> Result<Option<[u8; SEED_BYTES]>, String> {
        let c = self.0.lock().expect("storage");
        let mut out = GrytValue(None);
        done("unlock your identity", (c.get_seed)(c.ctx, &mut out))?;
        out.0.map(|b| b.try_into().map_err(|_| "the saved identity isn't 32 bytes".to_string())).transpose()
    }
    fn put_seed(&self, seed: &[u8; SEED_BYTES]) -> Result<(), String> {
        let c = self.0.lock().expect("storage");
        done("save your identity", (c.put_seed)(c.ctx, seed.as_ptr(), seed.len()))
    }
}

impl Drop for GrytSession {
    fn drop(&mut self) {
        self.events.lock().expect("event queue").listener = None;
    }
}

struct Link {
    commands: UnboundedSender<Command>,
    closing: Arc<AtomicBool>,
    nudge: Arc<Notify>,
    state: Arc<Mutex<ServerState>>,
    mls: Option<UnboundedSender<gryt_session::mls_dm::Input>>,
}

impl Drop for Link {
    fn drop(&mut self) {
        self.closing.store(true, Ordering::SeqCst);
        self.nudge.notify_one();
    }
}

fn push(events: &Events, event: Value) {
    let mut outbox = events.lock().expect("event queue");
    match &outbox.listener {
        Some(listener) => listener.deliver(&event),
        None => outbox.queue.push_back(event),
    }
}

fn message_json(m: &Message) -> Value {
    json!({ "type": "message", "conversation_id": m.conversation_id, "message_id": m.message_id, "sender_id": m.sender_id, "nickname": m.sender_nickname, "text": m.body() })
}

impl GrytSession {
    fn identity(&self, host: &str, secret: Option<Vec<u8>>, pins: Option<&Arc<Mutex<Pins>>>) -> Result<(Vec<u8>, Option<[u8; SEED_BYTES]>), String> {
        if let Some(secret) = secret {
            return match Identity::from_secret(&secret, SELF_ISSUER) {
                Ok(_) => Ok((secret, None)),
                Err(_) => Err("secret isn't a P-256 key".into()),
            };
        }
        let Some(storage) = self.storage.as_deref() else { return Ok((Identity::generate().secret_bytes().to_vec(), None)) };
        let seed = seed_or_create(storage)?.bytes;
        let origin = pins.and_then(|p| p.lock().expect("pins").origin_key_id(host));
        let identity = local_identity(&seed, &identity_scope_for(host, origin.as_deref()))?;
        Ok((identity.secret_bytes().to_vec(), Some(seed)))
    }

    fn handle(&self, command: Value) {
        let text = |key: &str| command.get(key).and_then(Value::as_str).map(str::to_string);
        let mut link = self.link.lock().expect("link");
        let event = match (command.get("type").and_then(Value::as_str), link.as_ref()) {
            (Some("ping"), _) => Some(json!({ "type": "pong", "id": command.get("id") })),
            (Some("connect"), None) => match (text("host"), text("secret").map(|s| gryt_core::pairing_relay::unb64(&s))) {
                (None, _) => Some(json!({ "type": "error", "message": "connect needs a host" })),
                (_, Some(None)) => Some(json!({ "type": "error", "message": "secret isn't base64url" })),
                (Some(host), secret) => {
                    let pins = self.storage.as_deref().map(|s| Arc::new(Mutex::new(load_pins(s))));
                    match self.identity(&host, secret.flatten(), pins.as_ref()) {
                        Ok((secret, seed)) => {
                            let secure = command.get("secure").and_then(Value::as_bool).unwrap_or(false);
                            let nickname = text("nickname").unwrap_or_else(|| "Gryt".into());
                            let phone = Phone { host, nickname, secret, seed, pins, closing: Arc::new(AtomicBool::new(false)), events: self.events.clone() };
                            *link = Some(start(phone, secure, self.storage.clone()));
                            None
                        }
                        Err(message) => Some(json!({ "type": "error", "message": message })),
                    }
                }
            },
            (Some("connect"), Some(_)) => Some(json!({ "type": "error", "message": "already connected" })),
            (Some("join" | "send" | "dms" | "dm_open" | "dm_send" | "contact_prefs"), None) => Some(json!({ "type": "error", "message": "not connected" })),
            (Some("join"), Some(l)) => match text("conversation_id") {
                Some(id) => {
                    l.state.lock().expect("state").open = Some(id.clone());
                    let _ = l.commands.send(Command::FetchHistory { conversation_id: id, limit: 50 });
                    None
                }
                None => Some(json!({ "type": "error", "message": "join needs a conversation_id" })),
            },
            (Some("dms"), Some(l)) => {
                let _ = l.commands.send(Command::ListDirectMessages);
                None
            }
            (Some("dm_open"), Some(l)) => match text("server_user_id") {
                Some(target_server_user_id) => {
                    let _ = l.commands.send(Command::OpenDirectMessage { target_server_user_id });
                    None
                }
                None => Some(json!({ "type": "error", "message": "dm_open needs a server_user_id" })),
            },
            (Some("contact_prefs"), Some(l)) => dm::contact_prefs(&l.commands, &command),
            (Some("dm_send"), Some(Link { mls: Some(mls), .. })) => dm::send(mls, &command),
            (Some("dm_send"), Some(_)) => Some(json!({ "type": "error", "message": "dm_send needs a session with storage" })),
            (Some("send"), Some(l)) => match (text("conversation_id"), text("text")) {
                (Some(conversation_id), Some(text)) => {
                    let _ = l.commands.send(Command::Send { thread_id: None, conversation_id, text, reply_to: None, attachments: vec![] });
                    None
                }
                _ => Some(json!({ "type": "error", "message": "send needs a conversation_id and text" })),
            },
            (other, _) => Some(json!({ "type": "error", "message": format!("unknown command {}", other.unwrap_or("without a type")) })),
        };
        drop(link);
        if let Some(event) = event {
            push(&self.events, event);
        }
    }
}

struct Phone {
    host: String,
    nickname: String,
    secret: Vec<u8>,
    seed: Option<[u8; SEED_BYTES]>,
    pins: Option<Arc<Mutex<Pins>>>,
    closing: Arc<AtomicBool>,
    events: Events,
}

impl connection::Host for Phone {
    fn closing(&mut self) -> bool {
        self.closing.load(Ordering::SeqCst)
    }
    fn session(&mut self) -> Session {
        let identity = Identity::from_secret(&self.secret, SELF_ISSUER).expect("checked at connect");
        let session = Session::new(identity, &self.nickname, &self.host).with_pins(self.pins.clone().unwrap_or_default());
        match self.seed {
            Some(seed) => session.with_seed(seed),
            None => session,
        }
    }
    fn dropped(&mut self, d: Dropped<'_>) {
        push(&self.events, json!({ "type": "dropped", "error": d.error.to_string(), "misses": d.misses, "gave_up": d.gave_up }));
    }
    fn connecting(&mut self) {
        push(&self.events, json!({ "type": "connecting" }));
    }
}

fn start(mut phone: Phone, secure: bool, storage: Option<Arc<HostStorage>>) -> Link {
    let (commands, mut rx) = unbounded_channel();
    let closing = phone.closing.clone();
    let nudge = Arc::new(Notify::new());
    let state = Arc::new(Mutex::new(ServerState::default()));
    let (n, st, events, host) = (nudge.clone(), state.clone(), phone.events.clone(), phone.host.clone());
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("tokio runtime");
    let mut mls = phone.seed.map(|seed| dm::spawn(&rt, seed, phone.nickname.clone(), commands.clone(), events.clone()));
    let mls_inputs = mls.as_ref().map(|m| m.inputs.clone());
    let inputs = mls_inputs.clone();
    std::thread::spawn(move || {
        let (_idle_tx, mut idle) = unbounded_channel();
        let (requests, pushes) = match mls.as_mut() {
            Some(m) => (&mut m.requests, Some(m.pushes.clone())),
            None => (&mut idle, None),
        };
        rt.block_on(connection::run(&host, secure, &mut rx, requests, pushes, &n, &mut phone, |s, event, at| {
            if let (Event::PinsChanged(pins), Some(storage)) = (&event, storage.as_deref()) {
                save_pins(storage, pins);
            }
            if let Some(inputs) = &inputs {
                dm::forward(inputs, s, &event);
            }
            let out = apply(&mut st.lock().expect("state"), &host, s, event, at);
            if let Some(out) = out {
                push(&events, out);
            }
            true
        }));
    });
    Link { commands, closing, nudge, state, mls: mls_inputs }
}

fn apply(st: &mut ServerState, host: &str, s: &Session, event: Event, at: &mut Attempt) -> Option<Value> {
    match event {
        Event::Ready => {
            at.came_up = true;
            let info = s.info()?;
            st.apply_info(info);
            Some(json!({ "type": "ready", "server": info.name, "me": s.server_user_id() }))
        }
        Event::Channels(cs) => {
            st.apply_channels(cs);
            Some(json!({ "type": "channels", "channels": st.channels.iter().map(|c| json!({ "id": c.id, "name": c.name, "kind": c.kind })).collect::<Vec<_>>() }))
        }
        Event::Members(ms) => {
            st.apply_members(ms);
            Some(json!({ "type": "members", "members": st.members.iter().map(|m| json!({ "id": m.id, "name": m.name, "presence": m.presence })).collect::<Vec<_>>() }))
        }
        Event::Message(m) => {
            let out = message_json(&m);
            st.apply_message(m);
            Some(out)
        }
        Event::DirectMessages { conversations, allow_dms } => {
            dm_feeds::store().apply_list(host, conversations, allow_dms);
            Some(dms_json(host))
        }
        Event::DirectOpened(c) => {
            dm_feeds::store().apply_opened(host, *c);
            Some(dms_json(host))
        }
        Event::DirectLeft(id) => {
            dm_feeds::store().apply_left(host, &id);
            Some(dms_json(host))
        }
        Event::History(ms, _) => Some(json!({ "type": "history", "messages": ms.iter().map(message_json).collect::<Vec<_>>() })),
        Event::Refused(why, refusal) => {
            Some(json!({ "type": "refused", "message": refusal.message.unwrap_or(why), "error": refusal.error, "fatal": s.state() == State::Failed }))
        }
        Event::IdentityRefused { reason, message, .. } => {
            at.refused = true;
            Some(json!({ "type": "identity_refused", "reason": reason, "message": message }))
        }
        _ => None,
    }
}

fn dms_json(host: &str) -> Value {
    let feeds = dm_feeds::store();
    let conversations: Vec<Value> = feeds
        .for_host(host)
        .iter()
        .map(|c| json!({ "id": c.conversation_id, "kind": c.kind, "title": gryt_core::dm::conversation_title(c), "last_message_at": c.last_message_at }))
        .collect();
    json!({ "type": "dms", "conversations": conversations, "dms_off": feeds.dms_off(host) })
}

fn parse(s: *const c_char) -> Option<Value> {
    if s.is_null() {
        return None;
    }
    // SAFETY: the header asks for a NUL-terminated string that outlives the call.
    let text = unsafe { CStr::from_ptr(s) }.to_str().ok()?;
    serde_json::from_str(text).ok()
}

#[unsafe(no_mangle)]
pub extern "C" fn gryt_session_new(config_json: *const c_char, storage: *const GrytStorage) -> *mut GrytSession {
    // SAFETY: NULL, or a GrytStorage the caller owns for the length of this call.
    let storage = match unsafe { storage.as_ref() }.copied() {
        None => None,
        Some(GrytStorage { ctx, get: Some(get), put: Some(put), delete_key: Some(delete), get_seed: Some(get_seed), put_seed: Some(put_seed) }) => {
            Some(Arc::new(HostStorage(Mutex::new(Callbacks { ctx, get, put, delete, get_seed, put_seed }))))
        }
        Some(_) => return std::ptr::null_mut(),
    };
    match parse(config_json) {
        Some(Value::Object(_)) => Box::into_raw(Box::new(GrytSession { events: Events::default(), link: Mutex::default(), storage })),
        _ => std::ptr::null_mut(),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gryt_value_set(out: *mut GrytValue, bytes: *const u8, len: usize) {
    // SAFETY: out is the GrytValue a storage callback was handed; bytes is len readable bytes or NULL.
    let Some(out) = (unsafe { out.as_mut() }) else { return };
    out.0 = Some(if bytes.is_null() { Vec::new() } else { unsafe { std::slice::from_raw_parts(bytes, len) }.to_vec() });
}

#[unsafe(no_mangle)]
pub extern "C" fn gryt_session_send_json(session: *mut GrytSession, command_json: *const c_char) -> c_int {
    // SAFETY: a pointer from gryt_session_new that hasn't been freed, or NULL.
    let (Some(session), Some(command)) = (unsafe { session.as_ref() }, parse(command_json)) else { return -1 };
    session.handle(command);
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn gryt_session_poll_event_json(session: *mut GrytSession) -> *mut c_char {
    // SAFETY: as in gryt_session_send_json.
    let Some(session) = (unsafe { session.as_ref() }) else { return std::ptr::null_mut() };
    match session.events.lock().expect("event queue").queue.pop_front() {
        Some(event) => CString::new(event.to_string()).expect("no NUL in JSON").into_raw(),
        None => std::ptr::null_mut(),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gryt_session_set_event_callback(session: *mut GrytSession, callback: Option<EventCallback>, user_data: *mut c_void) {
    // SAFETY: as in gryt_session_send_json.
    let Some(session) = (unsafe { session.as_ref() }) else { return };
    let mut outbox = session.events.lock().expect("event queue");
    let outbox = &mut *outbox;
    outbox.listener = callback.map(|callback| Listener { callback, user_data });
    if let Some(listener) = &outbox.listener {
        outbox.queue.drain(..).for_each(|event| listener.deliver(&event));
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gryt_string_free(s: *mut c_char) {
    if !s.is_null() {
        // SAFETY: only strings this library handed out come back here.
        drop(unsafe { CString::from_raw(s) });
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gryt_session_free(session: *mut GrytSession) {
    if !session.is_null() {
        // SAFETY: a pointer from gryt_session_new, freed once.
        drop(unsafe { Box::from_raw(session) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn poll(s: *mut GrytSession) -> Option<Value> {
        let p = gryt_session_poll_event_json(s);
        if p.is_null() {
            return None;
        }
        let v = serde_json::from_str(unsafe { CStr::from_ptr(p) }.to_str().unwrap()).unwrap();
        gryt_string_free(p);
        Some(v)
    }

    #[test]
    fn a_ping_comes_back_as_a_pong_and_junk_is_refused() {
        assert!(gryt_session_new(c"[]".as_ptr(), std::ptr::null()).is_null());
        assert!(gryt_session_new(std::ptr::null(), std::ptr::null()).is_null());
        let s = gryt_session_new(c"{}".as_ptr(), std::ptr::null());
        assert!(!s.is_null());
        assert_eq!(gryt_session_send_json(s, c"not json".as_ptr()), -1);
        assert_eq!(gryt_session_send_json(s, c"{\"type\":\"ping\",\"id\":7}".as_ptr()), 0);
        assert_eq!(gryt_session_send_json(s, c"{\"type\":\"fly\"}".as_ptr()), 0);
        assert_eq!(poll(s), Some(json!({ "type": "pong", "id": 7 })));
        assert_eq!(poll(s).unwrap()["type"], "error");
        assert_eq!(poll(s), None);
        assert_eq!(gryt_session_send_json(std::ptr::null_mut(), c"{}".as_ptr()), -1);
        assert_eq!(gryt_session_send_json(s, c"{\"type\":\"send\",\"conversation_id\":\"c\",\"text\":\"hi\"}".as_ptr()), 0);
        assert_eq!(poll(s).unwrap()["message"], "not connected");
        assert_eq!(gryt_session_send_json(s, c"{\"type\":\"connect\",\"host\":\"h\",\"secret\":\"!\"}".as_ptr()), 0);
        assert_eq!(poll(s).unwrap()["message"], "secret isn't base64url");
        assert_eq!(gryt_session_send_json(s, c"{\"type\":\"dm_send\",\"conversation_id\":\"c\",\"text\":\"hi\"}".as_ptr()), 0);
        assert_eq!(poll(s).unwrap()["message"], "not connected");
        gryt_session_free(s);
    }

    extern "C" fn collect(user_data: *mut c_void, event_json: *const c_char) {
        let seen = unsafe { &*(user_data as *const Mutex<Vec<Value>>) };
        seen.lock().unwrap().push(serde_json::from_str(unsafe { CStr::from_ptr(event_json) }.to_str().unwrap()).unwrap());
    }

    #[test]
    fn the_callback_takes_queued_events_then_new_ones_until_it_is_unset() {
        let seen = Mutex::new(Vec::<Value>::new());
        let data = &seen as *const _ as *mut c_void;
        let s = gryt_session_new(c"{}".as_ptr(), std::ptr::null());
        gryt_session_send_json(s, c"{\"type\":\"ping\",\"id\":1}".as_ptr());
        gryt_session_set_event_callback(s, Some(collect), data);
        gryt_session_send_json(s, c"{\"type\":\"ping\",\"id\":2}".as_ptr());
        assert_eq!(*seen.lock().unwrap(), vec![json!({ "type": "pong", "id": 1 }), json!({ "type": "pong", "id": 2 })]);
        assert_eq!(poll(s), None);
        gryt_session_set_event_callback(s, None, std::ptr::null_mut());
        gryt_session_send_json(s, c"{\"type\":\"ping\",\"id\":3}".as_ptr());
        assert_eq!(poll(s), Some(json!({ "type": "pong", "id": 3 })));
        assert_eq!(seen.lock().unwrap().len(), 2);
        gryt_session_set_event_callback(std::ptr::null_mut(), Some(collect), data);
        gryt_session_free(s);
    }

    static SEED: Mutex<Option<Vec<u8>>> = Mutex::new(None);
    static SEED_PUTS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

    extern "C" fn nothing(_: *mut c_void, _: *const c_char, _: *mut GrytValue) -> c_int {
        0
    }
    extern "C" fn put(_: *mut c_void, _: *const c_char, _: *const u8, _: usize) -> c_int {
        0
    }
    extern "C" fn delete(_: *mut c_void, _: *const c_char) -> c_int {
        0
    }
    extern "C" fn get_seed(_: *mut c_void, out: *mut GrytValue) -> c_int {
        if let Some(seed) = SEED.lock().unwrap().as_ref() {
            gryt_value_set(out, seed.as_ptr(), seed.len());
        }
        0
    }
    extern "C" fn put_seed(_: *mut c_void, seed: *const u8, len: usize) -> c_int {
        *SEED.lock().unwrap() = Some(unsafe { std::slice::from_raw_parts(seed, len) }.to_vec());
        SEED_PUTS.fetch_add(1, Ordering::SeqCst);
        0
    }

    #[test]
    fn the_seed_comes_from_the_host_and_the_identity_is_per_server() {
        let storage = GrytStorage { ctx: std::ptr::null_mut(), get: Some(nothing), put: Some(put), delete_key: Some(delete), get_seed: Some(get_seed), put_seed: Some(put_seed) };
        let s = gryt_session_new(c"{}".as_ptr(), &storage);
        let session = unsafe { &*s };
        let (one, seed) = session.identity("one.example", None, None).unwrap();
        assert_eq!(session.identity("one.example", None, None).unwrap().0, one);
        assert_ne!(session.identity("two.example", None, None).unwrap().0, one);
        assert_eq!(SEED_PUTS.load(Ordering::SeqCst), 1);
        assert_eq!(SEED.lock().unwrap().as_deref(), seed.as_ref().map(|s| &s[..]));
        let mut missing = storage;
        missing.put_seed = None;
        assert!(gryt_session_new(c"{}".as_ptr(), &missing).is_null());
        gryt_session_free(s);
    }
}
