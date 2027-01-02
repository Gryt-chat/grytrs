use gryt_core::trn;
use gryt_core::lang::tr;
use gryt_core::trf;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::ffi::{c_char, c_int, c_uint, c_void, CStr, CString};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use gryt_core::lang;
use gryt_core::identity::{Identity, SELF_ISSUER};
use gryt_core::protocol::{Message, SearchKind, SearchRequest};
use gryt_core::sealed_message::{self, SealedState};
use gryt_core::seed::{identity_scope_for, local_identity, SEED_BYTES};
use gryt_core::server_pins::Pins;
use gryt_core::session::{Command, Event, Session, State};
use gryt_session::connection::{self, Attempt, Dropped};
use gryt_session::{dm_feeds, friends, let_in, turn};
use gryt_session::state::ServerState;
use gryt_session::storage::{imported_keys, try_load_pins, nickname, save_pin_changes, seed_or_create, set_nickname, Storage, BACKUP_UNREACHABLE};
use serde_json::{json, Value};
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};
use tokio::sync::Notify;

mod account;
mod accounts;
mod admin;
mod definitions;
mod art;
mod attach;
mod card;
mod cards;
mod channels;
mod contacts;
mod discord;
mod forum;
mod history;
mod dm;
mod dm_theme;
mod editor;
mod editors;
mod feedback;
mod identity;
mod inbox;
mod lan;
mod lookup;
mod markdown;
mod notify;
mod scope;
mod profile_editors;
mod server_editors;
mod pairing;
mod picture;
mod poll;
mod reactions;
mod readme;
mod suggestions;
mod previews;
mod theme;
mod tour;
mod video;
mod scan;
mod sealed;
mod custom_emoji;
mod moderation_pages;
mod folders;
mod settings_form;
mod webhooks;
mod sidebar;
#[cfg(test)]
mod test_store;
mod voice;

type EventCallback = extern "C" fn(*mut c_void, *const c_char);

struct Listener {
    callback: EventCallback,
    user_data: *mut c_void,
}

// SAFETY: gryt.h asks for a callback any thread may call; Outbox's Mutex keeps calls to one at a time.
unsafe impl Send for Listener {}

impl Listener {
    fn deliver(&self, event: &Value) {
        if let Ok(json) = CString::new(event.to_string()) {
            (self.callback)(self.user_data, json.as_ptr());
        }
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
    scan: Mutex<Option<gryt_session::lan_scan::LanScan>>,
    pairing: Mutex<pairing::Runs>,
    old_messages: Mutex<gryt_session::old_messages::OldMessages>,
    mic_test: Mutex<Option<gryt_voice_engine::Engine>>,
    video: video::Video,
    turn: u64,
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

struct HostStorage(Mutex<Option<Callbacks>>, Events);

const SEED_UNREACHABLE: c_int = 1;

impl HostStorage {
    fn with<T>(&self, call: impl FnOnce(&Callbacks) -> Result<T, String>) -> Result<T, String> {
        match self.0.lock().expect("storage").as_ref() {
            Some(c) => call(c),
            None => Err("the session is closed".into()),
        }
    }
}

// The apps edit the shown draft; this puts each mention back as the link it was loaded from.
fn restored(state: &Mutex<ServerState>, original: Option<&str>, text: String) -> String {
    match original {
        Some(o) => gryt_core::edit_draft::restore(&text, &markdown::edit_draft(&state.lock().expect("state"), o)),
        None => text,
    }
}

// What the hold menu asks of a channel, or of the server in a DM.
const HOLD_MENU: &[&str] = &["send_messages", "add_reactions", "edit_own_messages", "delete_own_messages", "report_messages", "manage_messages", "manage_channels", "share_video", "share_screen"];

fn done(what: &str, status: c_int) -> Result<(), String> {
    if status == 0 { Ok(()) } else { Err(format!("the app's storage couldn't {what} ({status})")) }
}

fn c_key(key: &str) -> Result<CString, String> {
    CString::new(key).map_err(|_| format!("the storage key {key:?} has a NUL byte"))
}

impl Storage for HostStorage {
    fn get(&self, key: &str) -> Result<Option<Vec<u8>>, String> {
        self.with(|c| {
            let mut out = GrytValue(None);
            done("read", (c.get)(c.ctx, c_key(key)?.as_ptr(), &mut out))?;
            Ok(out.0)
        })
    }
    fn put(&self, key: &str, value: &[u8]) -> Result<(), String> {
        self.with(|c| done("save", (c.put)(c.ctx, c_key(key)?.as_ptr(), value.as_ptr(), value.len())))
    }
    fn delete(&self, key: &str) -> Result<(), String> {
        self.with(|c| done("delete", (c.delete)(c.ctx, c_key(key)?.as_ptr())))
    }
    fn seed(&self) -> Result<Option<[u8; SEED_BYTES]>, String> {
        let mut out = GrytValue(None);
        let status = self.with(|c| Ok((c.get_seed)(c.ctx, &mut out)))?;
        if status == SEED_UNREACHABLE {
            push(&self.1, json!({ "type": "backup_unreachable" }));
            return Err(tr(BACKUP_UNREACHABLE).into());
        }
        done("unlock your identity", status)?;
        out.0.map(|b| b.try_into().map_err(|_| "the saved identity isn't 32 bytes".to_string())).transpose()
    }
    fn put_seed(&self, seed: &[u8; SEED_BYTES]) -> Result<(), String> {
        self.with(|c| done("save your identity", (c.put_seed)(c.ctx, seed.as_ptr(), seed.len())))
    }
}

impl Drop for GrytSession {
    fn drop(&mut self) {
        self.events.lock().expect("event queue").listener = None;
        video::set_sink(&self.video, None, std::ptr::null_mut());
        if let Some(storage) = &self.storage {
            *storage.0.lock().expect("storage") = None;
        }
    }
}

struct Link {
    commands: UnboundedSender<Command>,
    closing: Arc<AtomicBool>,
    nudge: Arc<Notify>,
    state: Arc<Mutex<ServerState>>,
    mls: Option<UnboundedSender<gryt_session::mls_dm::Input>>,
    host: String,
    call: voice::Calls,
    senders: voice::Senders,
    upload: picture::Upload,
    files: sealed::Files,
    emojis: custom_emoji::List,
    dm_reactions: dm::Reactions,
}

impl Link {
    fn push_lists(&self, events: &Events, store: Option<&dyn Storage>) {
        contacts::push_lists(events, store, &self.host, &|id, thumb| sealed::link(&self.files, id, thumb).unwrap_or_default());
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.closing.store(true, Ordering::SeqCst);
        if let Some(mls) = &self.mls {
            pairing::unregister(&self.host, mls);
        }
        voice::stop(&self.call);
        let _ = self.commands.send(Command::Close);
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

// The name in the member's top role colour, banded for dark and light like the desktop.
fn members_json(st: &ServerState, sign: &dyn Fn(&str, bool) -> String) -> Value {
    let voice = |m: &gryt_session::state::MemberRow| m.voice.as_ref().and_then(|v| st.channels.iter().find(|c| &c.id == v)).map(|c| c.name.clone());
    json!({ "type": "members", "members": st.members.iter().map(|m| {
        let (color, color_light) = name_colors(st, &m.role);
        let picture = art::avatar_url(&m.name, m.worn.as_deref(), m.avatar.as_ref().map(|id| sign(id, m.avatar_video)));
        let banner = m.banner.as_ref().map(|(id, video)| sign(id, *video));
        let banner_video = m.banner.as_ref().filter(|(_, video)| *video).map(|(id, _)| sign(id, false));
        json!({ "id": m.id, "name": m.name, "presence": m.presence, "picture": picture, "color": color, "color_light": color_light, "banner": banner, "banner_video": banner_video, "tag": m.tag, "voice_channel": voice(m) })
    }).collect::<Vec<_>>() })
}

fn name_colors(st: &ServerState, role: &str) -> (Option<String>, Option<String>) {
    let rgb = st.roles.iter().find(|r| r.id == role).and_then(|r| r.color.as_deref()).and_then(|h| u32::from_str_radix(h.trim_start_matches('#'), 16).ok());
    let hex = |dark| rgb.map(|c| format!("#{:06x}", gryt_core::role_color::readable(c, dark)));
    (hex(true), hex(false))
}

type FileUrl<'a> = &'a dyn Fn(&str, bool) -> String;

// Links are signed now and lapse after five to ten minutes, as the desktop's do.
fn files_json(m: &Message, url: FileUrl) -> Value {
    m.files().iter().map(|a| file_json(a, url)).collect()
}

// A sealed file has no link to draw from: the app asks for it with open_file.
fn file_json(a: &gryt_core::protocol::Attachment, url: FileUrl) -> Value {
    let url = |id: &str, thumb: bool| (!a.open_sealed).then(|| url(id, thumb));
    {
        let video = a.mime.as_deref().is_some_and(|m| m.starts_with("video/"));
        let state = if a.voice.is_some() && !a.deleted { "voice" } else if a.deleted { if a.is_image() { "image_deleted" } else { "deleted" } } else if a.processing { "checking" } else if a.refused { "refused" } else if a.is_image() { "image" } else if video { "video" } else { "file" };
        let image = state == "image";
        // A GIF moves, and the server makes other moving pictures WebP. Their small version stands still.
        let small = a.has_thumbnail && !matches!(a.mime.as_deref(), Some("image/gif" | "image/webp"));
        json!({ "id": a.file_id, "name": a.name(), "state": state, "size": a.human_size(), "width": a.width, "height": a.height, "blur": image.then(|| art::blur(&a.palette, a.width.unwrap_or(1) as u32, a.height.unwrap_or(1) as u32)).flatten(),
                "url": (image || state == "video" && a.has_thumbnail).then(|| url(&a.file_id, if image { small } else { true })).flatten(), "full": (image || state == "video").then(|| url(&a.file_id, false)).flatten(), "sealed": a.open_sealed, "voice": a.voice.as_ref().map(|v| json!({ "seconds": v.seconds, "wave": v.bars() })) })
    }
}

// An update carries only what changed, so the apps get the merged summary.
fn threads_json(st: &mut ServerState, kind: &str, payload: Value) -> Value {
    st.apply_thread_summary(kind, &payload);
    let list = if payload.is_array() { payload } else { json!([payload]) };
    let threads: Vec<Value> = list.as_array().into_iter().flatten().filter_map(|t| match (kind, t["root_message_id"].as_str()) {
        ("deleted", _) => Some(t.clone()),
        (_, Some(root)) => st.thread_summaries.get(root).map(|m| Value::Object(m.clone())),
        _ => None,
    }).collect();
    json!({ "type": "threads", "kind": kind, "threads": threads })
}

fn thread_json(t: &gryt_core::protocol::Thread) -> Value {
    json!({ "thread_id": t.thread_id, "conversation_id": t.conversation_id, "root_message_id": t.root_message_id, "title": t.title, "created_by": t.created_by, "status": t.status, "reply_count": t.reply_count, "locked": t.locked, "tags": t.tags, "answer_message_id": t.answer_message_id, "last_message_at": t.last_message_at })
}

fn message_json(st: &ServerState, m: &Message, url: FileUrl) -> Value {
    let translated = m.is_system_line().then(|| gryt_core::lang::server(m.body()));
    let body = translated.as_deref().unwrap_or(m.body());
    let mut out = json!({ "type": "message", "conversation_id": m.conversation_id, "message_id": m.message_id, "sender_id": m.sender_id, "nickname": m.sender_nickname, "text": body, "thread_id": m.thread_id, "created_at": m.created_at, "files": files_json(m, url), "reply_to": m.reply_to, "edited": m.edited_at.is_some() });
    if m.sealed.is_some() {
        let state = m.sealed_state.unwrap_or(SealedState::Opening);
        out["sealed"] = json!(format!("{state:?}").to_lowercase());
        out["sealed_note"] = json!(sealed_message::placeholder(state));
    } else {
        if m.sender_id.as_deref() != Some("system") {
            out["links"] = json!(previews::urls(&m.body()));
        }
        out["blocks"] = markdown::blocks(st, body).unwrap_or(Value::Null);
        out["draft"] = json!(markdown::draft(st, body));
    }
    channels::add_sender(st, m, url, &mut out);
    if m.mls_placeholder.is_some() {
        out["placeholder"] = json!(true);
    }
    out["quote"] = json!(markdown::quote(st, body, m.files().len()));
    out["reactions"] = reactions::json(st, m);
    if let Some(p) = &m.poll {
        (out["poll"], out["text"], out["blocks"], out["links"]) = (poll::view(st, &m.conversation_id, p, now_ms()), json!(""), Value::Null, json!([]));
    }
    out
}

fn open_sealed(event: &mut Event, s: &Session, seed: &[u8; SEED_BYTES], files: &sealed::Files, store: Option<&dyn Storage>) {
    let rows: Vec<&mut Message> = match event {
        Event::Message(m) | Event::Edited(m) => vec![m],
        Event::History(ms, _) => ms.iter_mut().collect(),
        _ => return,
    };
    if !rows.iter().any(|m| m.sealed.is_some()) {
        return;
    }
    let scope = s.identity_scope();
    let (Some(me), Ok(keys)) = (s.server_user_id(), gryt_core::seed::dm_key_pair(seed, &scope)) else { return };
    let pins = store.and_then(|st| gryt_session::storage::load_peer_pins(st).ok()).unwrap_or_default();
    let pinned = |sender: &str| {
        if sender == me {
            return Some(keys.public_key);
        }
        let pin = gryt_core::peer_pins::get(&pins, &scope, sender)?;
        gryt_core::server_pins::base64url_decode(&pin.dm_public_key)?.try_into().ok()
    };
    for m in rows {
        let opened = sealed_message::open_row(m, Some((&me, &keys)), pinned, false);
        sealed::keep(files, &m.conversation_id, opened);
    }
}

impl GrytSession {
    fn identity(&self, host: &str, secret: Option<Vec<u8>>, pins: Option<&Arc<Mutex<Pins>>>, scope: Option<String>) -> Result<(Vec<u8>, Option<[u8; SEED_BYTES]>, BTreeMap<String, Vec<u8>>), String> {
        if let Some(secret) = secret {
            return match Identity::from_secret(&secret, SELF_ISSUER) {
                Ok(_) => Ok((secret, None, BTreeMap::new())),
                Err(_) => Err("secret isn't a P-256 key".into()),
            };
        }
        let Some(storage) = self.storage.as_deref() else { return Ok((Identity::generate().secret_bytes().to_vec(), None, BTreeMap::new())) };
        identity::finish_reset(storage);
        let seed = seed_or_create(storage)?.bytes;
        let imported: BTreeMap<String, Vec<u8>> = imported_keys(storage, &seed)?.into_iter().map(|k| (k.scope, k.identity.secret_bytes().to_vec())).collect();
        let origin = pins.and_then(|p| p.lock().expect("pins").origin_key_id(host));
        let scope = scope.unwrap_or_else(|| identity_scope_for(host, origin.as_deref()));
        let secret = match imported.get(&scope) {
            Some(secret) => secret.clone(),
            None => local_identity(&seed, &scope)?.secret_bytes().to_vec(),
        };
        Ok((secret, Some(seed), imported))
    }

    fn side(&self, l: &Link, st: &ServerState) -> Value {
        sidebar::json(st, notify::hidden_rows(self.storage.as_deref().map(|s| s as &dyn Storage), &l.host, st).as_ref(), &voice::carried(&l.senders))
    }

    fn handle(&self, command: Value) {
        let text = |key: &str| command.get(key).and_then(Value::as_str).map(str::to_string);
        let reply_to = || text("reply_to");
        let mut link = self.link.lock().expect("link");
        let event = match (command.get("type").and_then(Value::as_str), link.as_ref()) {
            (Some("ping"), _) => Some(json!({ "type": "pong", "id": command.get("id") })),
            (Some("connect"), None) => match (text("host"), text("secret").map(|s| gryt_core::pairing_relay::unb64(&s))) {
                (None, _) => Some(json!({ "type": "error", "message": "connect needs a host" })),
                (_, Some(None)) => Some(json!({ "type": "error", "message": "secret isn't base64url" })),
                (Some(host), secret) => {
                    let pins = self.storage.as_deref().map(|s| try_load_pins(s).map(|p| Arc::new(Mutex::new(p)))).transpose();
                    let scope = text("scope").filter(|s| !s.is_empty());
                    let scope_fixed = scope.is_some();
                    match pins.and_then(|pins| self.identity(&host, secret.flatten(), pins.as_ref(), scope).map(|identity| (pins, identity))) {
                        Ok((pins, (secret, seed, imported))) => {
                            let secure = command.get("secure").and_then(Value::as_bool).filter(|&s| s || gryt_core::server_scheme::plain(&host) != gryt_core::server_scheme::Plain::Never);
                            let nickname = text("nickname").or_else(|| self.storage.as_deref().and_then(|s| nickname(s).ok())).unwrap_or_else(|| "Gryt".into());
                            let (invite, note) = (text("invite").filter(|c| !c.trim().is_empty()), text("note"));
                            let phone = Phone { host, nickname, secret, seed, imported, scope_fixed, pins, invite, note, store: self.storage.clone(), closing: Arc::new(AtomicBool::new(false)), events: self.events.clone(), call: voice::with_video(self.video.clone()) };
                            *link = Some(start(phone, secure, self.storage.clone()));
                            None
                        }
                        Err(message) => Some(json!({ "type": "error", "message": message })),
                    }
                }
            },
            (Some("connect"), Some(_)) => Some(json!({ "type": "error", "message": "already connected" })),
            (Some("account" | "account_sign_in" | "account_callback" | "account_sign_out"), _) => account::handle(&command, self.storage.clone(), &self.events),
            (Some("owl"), _) => Some(art::owl(&command)),
            (Some("owl_png"), _) => Some(json!({ "type": "owl_png", "png": text("url").and_then(|u| art::owl_png(&u)) })),
            (Some("open_file"), Some(l)) => sealed::open(&l.files, &self.events, &command),
            (Some("file_link"), Some(l)) => text("url").map(|url| json!({ "type": "file_link", "url": url, "fresh": sealed::relink(&l.files, &url) })),
            (Some("member_card"), Some(l)) => Some(card::answer(&l.state, &l.files, &l.emojis, &self.events, &command)),
            (Some("channel_poster"), Some(l)) => channels::poster(&l.state.lock().expect("state"), &text("server").unwrap_or_default(), &|id, thumb| sealed::link(&l.files, id, thumb), &command),
            (Some("settings_page" | "edit"), Some(l)) if [("settings_page", "value"), ("edit", "page")].iter().any(|(t, k)| command["type"] == *t && text(k).is_some_and(|v| profile_editors::holds(&v))) => profile_editors::run(l, &self.events, &command),
            (Some("settings_page" | "edit"), Some(l)) if ["value", "page"].iter().any(|k| text(k).is_some_and(|v| server_editors::holds(&v))) => server_editors::run(l, &self.events, &command),
            (Some("settings_page" | "edit"), Some(l)) if ["value", "page"].iter().any(|k| text(k).is_some_and(|v| editors::holds(&v))) => editors::run(l, &self.events, &command),
            (Some("settings_page"), Some(l)) if text("value").is_some_and(|v| v.starts_with("channel:")) => channels::settings(&l.state.lock().expect("state"), &text("value").unwrap_or_default()),
            (Some("channel_set"), Some(l)) => Some(channels::set(&l.state.lock().expect("state"), &l.commands, &command).unwrap_or_else(|message| json!({ "type": "refused", "message": message, "fatal": false }))),
            (Some(kind), Some(l)) if channels::COMMANDS.contains(&kind) => {
                let made = channels::edit(&l.state.lock().expect("state"), &l.commands, &discord::new_id, &command);
                made.err().map(|message| json!({ "type": "refused", "message": message, "fatal": false }))
            }
            (Some("fetch_image"), _) => picture::fetch(&self.events, &command),
            (Some("discord_open"), _) => discord::open(&self.events, &command),
            (Some("discord_plan"), _) => discord::plan(&self.events, &command),
            (Some("discord_stop"), _) => discord::stop(),
            (Some("discord_start"), Some(Link { mls: Some(mls), upload, state, .. })) => discord::start(mls, upload, state.lock().expect("state").me.clone(), &self.events, &command),
            (Some("discord_start"), _) => Some(json!({ "type": "discord_done", "conversation_id": command.get("conversation_id"), "error": tr("Wait until you're connected.") })),
            (Some("planet"), _) => Some(art::planet(&command)),
            (Some("report_form"), _) => Some(feedback::form(self.storage.as_deref().map(|s| s as &dyn Storage), &command)),
            (Some("report_send"), _) => {
                feedback::send(self.storage.as_deref().map(|s| s as &dyn Storage), &self.events, &command);
                None
            }
            (Some("mic_test"), _) => voice::mic_test(&self.mic_test, &self.events, &command),
            (Some("user_volumes"), l) => voice::volume(l.as_ref().map(|l| &l.call), self.storage.as_deref().map(|s| s as &dyn Storage), &command),
            (Some("notify_prefs"), _) => Some(notify::view(self.storage.as_deref().map(|s| s as &dyn Storage))),
            (Some("notify_set"), _) => Some(notify::set(self.storage.as_deref().map(|s| s as &dyn Storage), &command)),
            (Some("editor_format"), _) => Some(editor::format(&command)),
            (Some("editor_look"), _) => Some(editor::look(&command)),
            (Some("reply_chain"), _) => Some(lookup::reply_chain(&command)),
            (Some("server_input"), _) => Some(lookup::typed(command["input"].as_str().unwrap_or_default())),
            (Some("tour_script"), _) => Some(gryt_core::phone_tour::script()),
            (Some("guide_owl"), _) => Some(tour::owl(&command)),
            (Some("tour_place"), _) => Some(tour::placed(&command)),
            (Some("dm_themes"), _) => Some(dm_theme::open(&self.events)),
            (Some("theme_store"), _) => {
                *LANG_EVENTS.lock().expect("language events") = Some(self.events.clone());
                dm_theme::store(&command)
            }
            (Some("dm_art"), _) => dm_theme::art(&self.events, &command),
            (Some("theme_make"), _) => Some(dm_theme::make(&command)),
            (Some("theme_turn"), _) => dm_theme::turn(&self.events, &command),
            (Some("theme_wear"), Some(l)) => dm_theme::wear(&l.upload, &l.commands, &l.host, &self.events, &command),
            (Some("dm_theme_set"), Some(l)) => match dm_theme::set(&l.commands, &l.host, &command) {
                Ok(()) => Some(dms_json(&l.host, &|id, thumb| sealed::link(&l.files, id, thumb).unwrap_or_default())),
                Err(message) => Some(json!({ "type": "chat_error", "message": message })),
            },
            (Some("theme_presets"), _) => Some(theme::presets(self.storage.as_deref().map(|s| s as &dyn Storage))),
            (Some("theme"), _) => {
                dm_theme::when_new_for(&self.events, &command);
                Some(theme::resolve(self.storage.as_deref().map(|s| s as &dyn Storage), &command))
            }
            (Some("theme_read"), _) => Some(theme::read(&command)),
            (Some("theme_save"), _) => Some(theme::save(self.storage.as_deref().map(|s| s as &dyn Storage), &command)),
            (Some("theme_delete"), _) => Some(theme::delete(self.storage.as_deref().map(|s| s as &dyn Storage), &command)),
            (Some("theme_editor"), _) => Some(theme::editor(self.storage.as_deref().map(|s| s as &dyn Storage), &command)),
            (Some("theme_edit"), _) => Some(theme::edit(self.storage.as_deref().map(|s| s as &dyn Storage), &command)),
            (Some("profile" | "set_nickname"), _) => Some(match (self.storage.as_deref(), text("nickname").filter(|n| !n.trim().is_empty())) {
                (None, _) => json!({ "type": "error", "message": "that needs a session with storage" }),
                (Some(store), _) if command["type"] == "profile" => profile(store),
                (Some(store), Some(name)) => set_nickname(store, &name).map_or_else(
                    |message| json!({ "type": "error", "message": message }),
                    |()| {
                        if let Some(l) = link.as_ref() {
                            let _ = l.commands.send(Command::Nickname(name.trim().to_string()));
                        }
                        profile(store)
                    },
                ),
                (Some(_), None) => json!({ "type": "error", "message": "set_nickname needs a nickname" }),
            }),
            (Some("qr"), _) => Some(art::qr(&command)),
            (Some("scan"), _) => Some(scan::judge(&command)),
            (Some("seed_words" | "seed_restore" | "seed_new"), _) => Some(match self.storage.as_deref() {
                None => json!({ "type": "error", "message": "that needs a session with storage" }),
                Some(_) if command["type"] != "seed_words" && link.is_some() => json!({ "type": "seed_restored", "ok": false, "message": tr("Disconnect before restoring an identity.") }),
                Some(store) if command["type"] == "seed_words" => identity::words(store),
                Some(store) if command["type"] == "seed_new" => identity::start_new(store, &command),
                Some(store) => identity::restore(store, &command),
            }),
            (Some("old_app"), _) => Some(match self.storage.as_deref() {
                Some(store) => identity::old_app(store, &command),
                None => json!({ "type": "error", "message": "that needs a session with storage" }),
            }),
            (Some("old_messages"), _) => match self.storage.as_deref() {
                Some(store) => identity::old_messages(store, &self.old_messages, &command),
                None => Some(json!({ "type": "error", "message": "that needs a session with storage" })),
            },
            (Some("lan_scan"), _) => lan::handle(&self.scan, &self.events, &command),
            (Some("link_start" | "link_ready" | "link_joined" | "link_committed" | "link_history_kept" | "link_match" | "link_stop" | "approve_start" | "approve" | "approve_stop"), _) => pairing::handle(&self.pairing, &self.events, self.storage.clone().map(|s| s as Arc<dyn Storage>), &command),
            (Some("lookup"), _) => lookup::spawn(&command, self.storage.clone(), self.events.clone()),
            (Some("notices" | "notices_read" | "notices_seen" | "notices_clear"), _) => inbox::handle(self.storage.as_deref().map(|s| s as &dyn Storage), &command),
            (Some("reconnect"), Some(l)) => {
                l.nudge.notify_one();
                None
            }
            (Some("push_open"), _) => Some(match self.storage.as_deref() {
                Some(store) => dm::push_open(store, &command),
                None => json!({ "type": "error", "message": "push_open needs a session with storage" }),
            }),
            (Some("join" | "channel_close" | "reconnect" | "send" | "dms" | "dm_open" | "friends" | "friend" | "friend_confirm" | "block" | "unblock" | "message_request" | "reachable" | "group_create" | "group_update" | "group_add" | "group_leave" | "dm_send" | "group_send" | "dm_mode" | "dm_history" | "dm_devices" | "dm_device_remove" | "dm_diagnose" | "dm_preview_sign" | "dm_ask" | "approve_deny" | "push_register" | "push_unregister" | "contact_prefs" | "edit" | "delete" | "report_message" | "pin" | "pins" | "history_older" | "history_newer" | "history_around" | "history_present" | "poll_vote" | "poll" | "react" | "quick_reactions" | "emoji_picker" | "emoji_search" | "mention_candidates" | "unread" | "owner_tour_seen" | "mark_read" | "hide_muted" | "notify_menu" | "typing" | "search" | "voice_join" | "voice_leave" | "voice_mute" | "call_ring" | "call_decline" | "call_cancel" | "dm_theme_set" | "theme_wear" | "set_picture" | "open_file" | "file_link" | "member_card" | "channel_poster" | "channel_save" | "channel_delete" | "channel_set" | "thread_start" | "thread_fetch" | "thread_close" | "thread_status" | "thread_tags" | "forum_filter" | "forum_create" | "scope_open" | "scope_choose" | "scope_role" | "scope_cell" | "scope_save" | "scope_follow" | "dm_codes"), None) => Some(json!({ "type": "error", "message": "not connected" })),
            (Some(kind), None) if admin::COMMANDS.contains(&kind) || webhooks::COMMANDS.contains(&kind) || readme::COMMANDS.contains(&kind) => Some(json!({ "type": "error", "message": "not connected" })),
            (Some("cloud_usage"), Some(l)) => {
                if l.state.lock().expect("state").is_owner && gryt_core::cloud::is_cloud_host(&l.host) {
                    account::cloud_usage(l.host.clone(), self.storage.clone(), self.events.clone());
                    None
                } else {
                    Some(json!({"type":"cloud_usage","host":l.host,"available":false}))
                }
            }
            (Some("definitions" | "save_template"), Some(l)) => definitions::handle(&l.commands, &l.state, &command),
            (Some(kind), Some(l)) if webhooks::COMMANDS.contains(&kind) || kind == "settings_page" && command["value"] == "webhooks" => webhooks::run(&l.upload, &l.state, &l.files, &self.events, &command),
            (Some(kind), Some(l)) if admin::COMMANDS.contains(&kind) => admin::handle(&l.commands, &l.state, &command),
            (Some("join"), Some(l)) => match text("conversation_id") {
                Some(id) => {
                    let mut st = l.state.lock().expect("state");
                    let before = st.open.replace(id.clone());
                    if before.as_deref() != Some(id.as_str()) {
                        history::opened(&mut st);
                        st.typing.clear();
                        st.typing_until.retain(|(thread, _), _| *thread);
                        push(&self.events, typing_json(&st));
                    }
                    forum::joined(&mut st, before.as_deref(), &id, &l.commands);
                    for read in st.mark_opened_read(&id) {
                        let _ = l.commands.send(read);
                    }
                    push(&self.events, unread_json(&st));
                    if readme::joined(&st, &id, &l.commands) {
                        readme::view(&st, &|id, thumb| sealed::link(&l.files, id, thumb).unwrap_or_default()).into_iter().for_each(|v| push(&self.events, v));
                    } else {
                        let _ = l.commands.send(Command::FetchHistory { conversation_id: id, limit: history::PAGE });
                    }
                    Some(self.side(l, &st))
                }
                None => Some(json!({ "type": "error", "message": "join needs a conversation_id" })),
            },
            (Some("channel_close"), Some(l)) => {
                let mut st = l.state.lock().expect("state");
                if st.open.is_some() && st.open.as_deref() == text("conversation_id").as_deref() {
                    st.open = None;
                }
                None
            }
            (Some("link_preview"), Some(l)) => previews::fetch(l, self.storage.clone(), &self.events, &command),
            (Some("link_preview"), None) => None,
            (Some("set_picture"), Some(l)) => picture::set(&l.upload, &l.commands, &self.events, &command),
            (Some("voice_join"), Some(l)) => voice::join(&l.call, self.storage.as_deref().map(|s| s as &dyn Storage), &self.events, &l.state, &l.commands, &command),
            (Some("voice_leave"), Some(l)) => {
                voice::sound(&self.events, "disconnect");
                voice::leave(&l.call, &l.state, &l.commands)
            }
            (Some("voice_mute"), Some(l)) => voice::mute(&l.call, &l.commands, &command),
            (Some("video_watch"), _) => video::watch(&self.video, &command),
            (Some("screen"), Some(l)) => {
                let shares = if command.get("on").and_then(Value::as_bool) == Some(true) {
                    vec![("gryt-video:1".to_owned(), tr("Screen").to_owned())]
                } else {
                    Vec::new()
                };
                let _ = l.commands.send(Command::ScreenState { shares });
                None
            }
            (Some("camera"), Some(l)) => {
                let _ = l.commands.send(Command::CameraState(command.get("on").and_then(Value::as_bool).unwrap_or(false)));
                None
            }
            (Some(kind @ ("call_ring" | "call_decline" | "call_cancel")), Some(l)) => match text("conversation_id") {
                Some(_) if l.state.lock().expect("state").me.is_empty() => Some(json!({ "type": "call_error", "error": "not_joined", "message": tr("Not connected to the server yet") })),
                Some(id) => {
                    let _ = l.commands.send(match kind {
                        "call_ring" => Command::RingCall(id),
                        "call_decline" => Command::DeclineCall(id),
                        _ => Command::CancelCall(id),
                    });
                    None
                }
                None => Some(json!({ "type": "error", "message": format!("{kind} needs a conversation_id") })),
            },
            (Some("dms"), Some(l)) => {
                let _ = l.commands.send(Command::ListDirectMessages);
                None
            }
            (Some("dm_open"), Some(l)) => match text("server_user_id") {
                Some(target_server_user_id) => {
                    let_in::store().expect_open(&l.host, &target_server_user_id);
                    let _ = l.commands.send(Command::OpenDirectMessage { target_server_user_id });
                    None
                }
                None => Some(json!({ "type": "error", "message": "dm_open needs a server_user_id" })),
            },
            (Some("friends" | "friend" | "friend_confirm" | "block" | "unblock" | "message_request" | "reachable" | "group_create" | "group_update" | "group_add" | "group_leave"), Some(l)) => {
                let out = contacts::handle(&l.commands, &l.host, &command);
                let kept = self.storage.as_deref().map(|s| s as &dyn Storage);
                contacts::keep(kept, &l.host);
                if let (Some(inputs), Some(id), false) = (&l.mls, command["conversation_id"].as_str(), command["accept"] != false) {
                    let _ = inputs.send(gryt_session::mls_dm::Input::Forget { conversation_id: id.into() });
                }
                if matches!(command["type"].as_str(), Some("friend_confirm" | "friend" | "block" | "message_request")) {
                    l.push_lists(&self.events, kept);
                }
                out
            }
            (Some("contact_prefs"), Some(l)) => {
                let out = dm::contact_prefs(&l.commands, &l.host, &command);
                l.push_lists(&self.events, self.storage.as_deref().map(|s| s as &dyn Storage));
                out
            }
            (Some("push_presence"), Some(l)) => {
                let _ = l.commands.send(Command::SetBackground(command.get("background").and_then(Value::as_bool).unwrap_or(false)));
                None
            }
            (Some("push_presence"), None) => None,
            // An edit or a delete is one more message to the server, so it waits like the rest.
            (Some("dm_send"), Some(l)) if command["content"].is_object() && contacts::waits(&l.host, &text("conversation_id").unwrap_or_default()).is_some() => contacts::waits(&l.host, &text("conversation_id").unwrap_or_default()),
            (Some("dm_send"), Some(Link { mls: Some(mls), upload, .. })) if command["files"].as_array().is_some_and(|f| !f.is_empty()) => attach::dm_send(upload, mls, &self.events, &command),
            (Some("dm_send"), Some(Link { mls: Some(mls), state, .. })) => {
                let mut command = command.clone();
                if let (Some(original), Some(text)) = (command["content"]["original"].as_str().map(str::to_string), command["content"]["text"].as_str().map(str::to_string)) {
                    command["content"]["text"] = json!(restored(state, Some(&original), text));
                    command["content"].as_object_mut().map(|c| c.remove("original"));
                }
                dm::send(mls, &command)
            }
            (Some("group_send"), Some(Link { mls: Some(mls), upload, .. })) if command["files"].as_array().is_some_and(|f| !f.is_empty()) => attach::group_send(upload, mls, &self.events, &command),
            (Some("group_send"), Some(Link { mls: Some(mls), .. })) => dm::group_send(mls, &command),
            (Some("dm_mode"), Some(Link { mls: Some(mls), .. })) => dm::mode(mls, &command),
            (Some("dm_find"), Some(Link { mls: Some(mls), .. })) => dm::find(mls, &command),
            (Some("dm_find"), _) => None,
            (Some("dm_history"), Some(Link { mls: Some(mls), .. })) => dm::history(mls, &command),
            (Some("dm_devices" | "dm_device_remove" | "dm_diagnose" | "dm_preview_sign"), Some(Link { mls: Some(mls), .. })) => dm::own(mls, &command),
            (Some("dm_ask"), Some(Link { mls: Some(mls), .. })) => dm::ask(mls, &command),
            (Some("dm_codes"), Some(Link { mls: Some(mls), .. })) => dm::codes(mls, &command),
            (Some("approve_deny"), Some(l)) => {
                if let Some(ask_id) = text("ask_id") {
                    let _ = l.commands.send(Command::ApproveDeny(ask_id));
                }
                None
            }
            (Some("push_register"), Some(Link { mls: Some(mls), host, state, .. })) => {
                let push = notify::push(self.storage.as_deref().map(|s| s as &dyn Storage), host, &state.lock().expect("state"));
                if push.off { dm::push_unregister(mls, host, &command) } else { dm::push_register(mls, host, &command, push) }
            }
            (Some("push_leave"), _) => dm::push_leave(self.storage.clone(), &self.events, &command),
            (Some("push_unregister"), Some(Link { mls: Some(mls), host, .. })) => dm::push_unregister(mls, host, &command),
            (Some("dm_send" | "group_send" | "dm_mode" | "dm_history" | "dm_devices" | "dm_device_remove" | "dm_diagnose" | "dm_preview_sign" | "dm_ask" | "dm_codes" | "push_register" | "push_unregister"), Some(_)) => Some(json!({ "type": "error", "message": "that needs a session with storage" })),
            (Some("edit"), Some(l)) => match (text("conversation_id"), text("message_id"), text("text")) {
                (Some(conversation_id), Some(message_id), Some(text)) => {
                    let text = restored(&l.state, command["original"].as_str(), text);
                    let _ = l.commands.send(Command::Edit { conversation_id, message_id, text, attachments: None });
                    None
                }
                _ => Some(json!({ "type": "error", "message": "edit needs a conversation_id, message_id and text" })),
            },
            (Some(kind @ ("delete" | "report_message")), Some(l)) => match (text("conversation_id"), text("message_id")) {
                (Some(conversation_id), Some(message_id)) => {
                    let _ = l.commands.send(match (kind, text("sender_id"), text("text")) {
                        ("delete", ..) => Command::Delete { conversation_id, message_id },
                        (_, Some(sender_server_user_id), Some(text)) => Command::ReportMlsMessage { conversation_id, message_id, sender_server_user_id, text },
                        _ => Command::ReportMessage { conversation_id, message_id },
                    });
                    None
                }
                _ => Some(json!({ "type": "error", "message": format!("{kind} needs a conversation_id and message_id") })),
            },
            (Some("emoji_picker"), Some(l)) => Some(reactions::picker(self.storage.as_deref().map(|s| s as &dyn Storage), &l.host, &l.emojis.lock().expect("emojis"))),
            (Some("mention_candidates"), Some(l)) => Some(suggestions::search(&l.state.lock().expect("state"), &command)),
            (Some("emoji_search"), Some(l)) => Some(reactions::search(text("query").as_deref().unwrap_or(""), &l.emojis.lock().expect("emojis"))),
            (Some("quick_reactions"), Some(l)) => Some(reactions::quick(self.storage.as_deref().map(|s| s as &dyn Storage), &l.host)),
            (Some("react"), Some(l)) => match (text("conversation_id"), text("message_id"), text("src")) {
                (Some(conversation_id), ..) if contacts::waits(&l.host, &conversation_id).is_some() => contacts::waits(&l.host, &conversation_id),
                (Some(conversation_id), Some(message_id), Some(src)) => {
                    let me = l.state.lock().expect("state").me.clone();
                    let mls = l.mls.as_ref().is_some_and(|m| dm::react(m, &l.dm_reactions, &me, &conversation_id, &message_id, &src));
                    if !mls {
                        let _ = l.commands.send(Command::React { conversation_id, message_id, src: src.clone() });
                    }
                    command["record"].as_bool().unwrap_or(false).then(|| reactions::record(self.storage.as_deref().map(|s| s as &dyn Storage), &l.host, &src))
                }
                _ => Some(json!({ "type": "error", "message": "react needs a conversation_id, message_id and src" })),
            },
            (Some("poll"), Some(l)) => match (text("conversation_id"), text("question")) {
                (Some(conversation_id), Some(question)) => {
                    let strings = |k: &str| command[k].as_array().map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect::<Vec<_>>());
                    let options = strings("options").unwrap_or_default();
                    let (multi, anonymous) = (command["multi"].as_bool().unwrap_or(false), command["anonymous"].as_bool().unwrap_or(false));
                    let _ = l.commands.send(Command::Poll { conversation_id, question, options, multi, anonymous, ends_in_seconds: command["ends_in_seconds"].as_i64(), allowed_roles: strings("allowed_roles") });
                    None
                }
                _ => Some(json!({ "type": "error", "message": "poll needs a conversation_id and question" })),
            },
            (Some("poll_vote"), Some(l)) => match (text("conversation_id"), text("message_id")) {
                (Some(conversation_id), Some(message_id)) => {
                    let choices = command["choices"].as_array().into_iter().flatten().filter_map(Value::as_u64).map(|c| c as usize).collect();
                    let _ = l.commands.send(Command::Vote { conversation_id, message_id, choices });
                    None
                }
                _ => Some(json!({ "type": "error", "message": "poll_vote needs a conversation_id and message_id" })),
            },
            (Some("pin"), Some(l)) => match (text("conversation_id"), text("message_id")) {
                (Some(conversation_id), Some(message_id)) => {
                    let pinned = command.get("pinned").and_then(Value::as_bool).unwrap_or(true);
                    let _ = l.commands.send(Command::Pin { conversation_id, message_id, pinned });
                    None
                }
                _ => Some(json!({ "type": "error", "message": "pin needs a conversation_id and message_id" })),
            },
            (Some("forum_filter" | "forum_create"), Some(l)) => forum::handle(&l.commands, &l.state, &command),
            (Some("readme_file"), Some(l)) => readme::add_file(&l.state, &l.commands, &l.upload, &self.events, &command),
            (Some(kind), Some(l)) if readme::COMMANDS.contains(&kind) => readme::handle(&mut l.state.lock().expect("state"), &l.commands, &l.upload, &self.events, &command),
            (Some(kind), Some(l)) if scope::COMMANDS.contains(&kind) => scope::handle(&l.commands, &l.state, &command),
            (Some("thread_start"), Some(l)) => match (text("conversation_id"), text("root_message_id")) {
                (Some(conversation_id), Some(root_message_id)) => {
                    let _ = l.commands.send(Command::CreateThread { conversation_id, root_message_id, title: None });
                    None
                }
                _ => Some(json!({ "type": "error", "message": "thread_start needs a conversation_id and root_message_id" })),
            },
            (Some("thread_fetch"), Some(l)) => match (text("conversation_id"), text("thread_id")) {
                (Some(conversation_id), Some(thread_id)) => {
                    let before = text("before");
                    let shown = before.is_none().then(|| {
                        let mut st = l.state.lock().expect("state");
                        st.show_thread(Some(thread_id.clone()));
                        push(&self.events, typing_json(&st));
                        if let Some(seen) = st.seen_thread() {
                            let _ = l.commands.send(seen);
                        }
                        unread_json(&st)
                    });
                    let _ = l.commands.send(Command::FetchThread { conversation_id, thread_id, limit: 50, before, before_id: text("before_message_id") });
                    shown
                }
                _ => Some(json!({ "type": "error", "message": "thread_fetch needs a conversation_id and thread_id" })),
            },
            (Some("thread_close"), Some(l)) => {
                let mut st = l.state.lock().expect("state");
                st.show_thread(None);
                Some(typing_json(&st))
            }
            (Some("thread_status"), Some(l)) => match (text("conversation_id"), text("thread_id"), text("status")) {
                (Some(conversation_id), Some(thread_id), Some(status)) => {
                    let _ = l.commands.send(Command::SetThreadStatus { conversation_id, thread_id, status, answer_message_id: text("answer_message_id") });
                    None
                }
                _ => Some(json!({ "type": "error", "message": "thread_status needs a conversation_id, thread_id and status" })),
            },
            (Some("thread_tags"), Some(l)) => match (text("conversation_id"), text("thread_id"), command["tag_ids"].as_array()) {
                (Some(conversation_id), Some(thread_id), Some(ids)) => {
                    let tag_ids = ids.iter().filter_map(Value::as_str).map(str::to_string).collect();
                    let _ = l.commands.send(Command::SetThreadTags { conversation_id, thread_id, tag_ids });
                    None
                }
                _ => Some(json!({ "type": "error", "message": "thread_tags needs a conversation_id, thread_id and tag_ids" })),
            },
            (Some("history_older" | "history_newer" | "history_around" | "history_present"), Some(l)) => history::command(&mut l.state.lock().expect("state"), &l.commands, &command, now_ms()),
            (Some("pins"), Some(l)) => match text("conversation_id") {
                Some(conversation_id) => {
                    let _ = l.commands.send(Command::FetchPins { conversation_id });
                    None
                }
                None => Some(json!({ "type": "error", "message": "pins needs a conversation_id" })),
            },
            (Some("mark_read"), Some(l)) => {
                let scope = text("conversation_id").map_or(gryt_core::mark_read::Scope::Server, |id| gryt_core::mark_read::Scope::Conversation { id });
                let mut st = l.state.lock().expect("state");
                for c in st.mark_read(&scope) {
                    let _ = l.commands.send(c);
                }
                Some(unread_json(&st))
            }
            (Some("hide_muted"), Some(l)) => {
                notify::set_hide_muted(self.storage.as_deref().map(|s| s as &dyn Storage), &l.host, command["on"] == true);
                Some(self.side(l, &l.state.lock().expect("state")))
            }
            (Some("notify_menu"), Some(l)) => match text("conversation_id") {
                Some(id) => Some(notify::menu(self.storage.as_deref().map(|s| s as &dyn Storage), &l.host, &l.state.lock().expect("state"), &id)),
                None => Some(json!({ "type": "error", "message": "notify_menu needs a conversation_id" })),
            },
            (Some("owner_tour_seen"), Some(l)) => {
                let _ = l.commands.send(Command::SeeTip(gryt_core::tour::OWNER_TIP));
                None
            }
            (Some("unread"), Some(l)) => {
                let _ = l.commands.send(Command::ListTips);
                let _ = l.commands.send(Command::ListRead);
                let _ = l.commands.send(Command::ListMentions);
                let mut st = l.state.lock().expect("state");
                st.muted = notify::muted(self.storage.as_deref().map(|s| s as &dyn Storage), &l.host, &st);
                push(&self.events, self.side(l, &st));
                Some(unread_json(&st))
            }
            (Some("typing"), Some(l)) => match text("conversation_id") {
                Some(conversation_id) => {
                    let typing = command.get("typing").and_then(Value::as_bool).unwrap_or(true);
                    let _ = l.commands.send(Command::Typing { conversation_id, thread_id: text("thread_id"), typing });
                    None
                }
                None => Some(json!({ "type": "error", "message": "typing needs a conversation_id" })),
            },
            (Some("search"), Some(l)) => match text("query") {
                Some(query) => {
                    let kind = if text("kind").as_deref() == Some("files") { SearchKind::Files } else { SearchKind::Messages };
                    let req = SearchRequest { query, kind, conversation_id: text("conversation_id"), limit: 25, ..Default::default() };
                    let ask = l.state.lock().expect("state").ask_search(req, command.get("more").and_then(Value::as_bool).unwrap_or(false));
                    let _ = l.commands.send(ask);
                    None
                }
                None => Some(json!({ "type": "error", "message": "search needs a query" })),
            },
            (Some("send"), Some(l)) => match (text("conversation_id"), text("text")) {
                (Some(conversation_id), Some(body)) if command["files"].as_array().is_some_and(|f| !f.is_empty()) => {
                    attach::send_with(&l.upload, &l.commands, &self.events, conversation_id, text("thread_id"), text("request_id"), body, reply_to(), command["files"].as_array().expect("checked"))
                }
                (Some(conversation_id), Some(body)) => {
                    let _ = l.commands.send(Command::Send { thread_id: text("thread_id"), conversation_id, text: body, reply_to: reply_to(), attachments: vec![] });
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
    imported: BTreeMap<String, Vec<u8>>,
    scope_fixed: bool,
    pins: Option<Arc<Mutex<Pins>>>,
    invite: Option<String>,
    note: Option<String>,
    store: Option<Arc<HostStorage>>,
    closing: Arc<AtomicBool>,
    events: Events,
    call: voice::Calls,
}

impl connection::Host for Phone {
    fn closing(&mut self) -> bool {
        self.closing.load(Ordering::SeqCst)
    }
    fn session(&mut self) -> Session {
        let identity = Identity::from_secret(&self.secret, SELF_ISSUER).expect("checked at connect");
        let mut session = Session::new(identity, &self.nickname, &self.host).with_pins(self.pins.clone().unwrap_or_default());
        if let Some(code) = &self.invite {
            session = session.with_invite(gryt_core::invites::normalize_code(code));
        }
        if let Some(note) = &self.note {
            session = session.with_note(note);
        }
        if let (Some(store), Some(seed)) = (self.store.clone(), self.seed)
            && gryt_session::account::waits_for_sign_in(&*store, &self.host)
            && gryt_session::account::take_over_blocking(store.clone(), seed).is_some()
        {
            push(&self.events, gryt_session::account::status(&*store));
        }
        match self.store.as_deref().map(|s| gryt_session::account::for_session(s)) {
            Some(Ok(Some((key, certificate, sub)))) if !self.store.as_deref().is_some_and(|s| gryt_session::account::stays_guest(s, &self.host)) => session = session.with_account(key, certificate, sub),
            Some(Err(_)) => session = session.with_account_unreadable(true),
            // An invite is the way in for somebody who'd rather be a guest here now.
            Some(Ok(None)) if self.invite.is_none() && self.store.as_deref().is_some_and(|s| gryt_session::account::waits_for_sign_in(s, &self.host)) => session = session.with_account_unreadable(true),
            _ => {}
        }
        match self.seed {
            Some(seed) if !self.scope_fixed => session.with_seed(seed).with_imported(self.imported.clone()),
            _ => session,
        }
    }
    fn dropped(&mut self, d: Dropped<'_>) {
        voice::offline(&self.call);
        push(&self.events, json!({ "type": "dropped", "error": d.error.to_string(), "misses": d.misses, "gave_up": d.gave_up }));
    }
    fn connecting(&mut self) {
        push(&self.events, json!({ "type": "connecting" }));
    }
}

fn start(mut phone: Phone, secure: Option<bool>, storage: Option<Arc<HostStorage>>) -> Link {
    let (commands, mut rx) = unbounded_channel();
    account::listen(commands.clone());
    let closing = phone.closing.clone();
    let nudge = Arc::new(Notify::new());
    let state = Arc::new(Mutex::new(ServerState::default()));
    let (n, st, events, host, tx, phone_host) = (nudge.clone(), state.clone(), phone.events.clone(), phone.host.clone(), commands.clone(), phone.host.clone());
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("tokio runtime");
    let files = sealed::Files::default();
    let opener = files.clone();
    let (links, listed, told, done) = (files.clone(), state.clone(), phone.events.clone(), closing.clone());
    // The list's picture links lapse 5 to 10 minutes after signing, so it's re-sent every 4.
    turn::spawn(move || {
        let mut waited = 0;
        while !done.load(Ordering::SeqCst) {
            std::thread::sleep(std::time::Duration::from_secs(1));
            waited = (waited + 1) % 240;
            let mut st = listed.lock().expect("state");
            let expired = st.expire_typing(now_ms()).then(|| typing_json(&st));
            let jump = history::expire(&mut st, now_ms());
            drop(st);
            expired.into_iter().chain(jump).for_each(|o| push(&told, o));
            let Some((host, secure, access)) = (waited == 0).then(|| sealed::access(&links)).flatten() else { continue };
            let st = listed.lock().expect("state");
            let out = (!st.members.is_empty()).then(|| members_json(&st, &|id, thumb| access.url(&host, secure, id, thumb, now_ms())));
            drop(st);
            out.into_iter().for_each(|o| push(&told, o));
        }
    });
    if let Some(store) = storage.as_deref() {
        contacts::restore(store, &phone.host);
    }
    let dm_seed = phone.seed;
    let upload = picture::Upload::default();
    let mut mls = phone.seed.zip(storage.clone()).map(|(seed, store)| dm::spawn(&rt, seed, phone.nickname.clone(), store, phone.host.clone(), state.clone(), commands.clone(), events.clone(), files.clone(), upload.clone()));
    let mls_inputs = mls.as_ref().map(|m| m.inputs.clone());
    let dm_reactions = mls.as_ref().map(|m| m.reactions.clone()).unwrap_or_default();
    let inputs = mls_inputs.clone();
    if let Some(mls) = &mls_inputs {
        pairing::register(&phone_host, mls);
    }
    let shared_pins = phone.pins.clone();
    let call = phone.call.clone();
    let in_call = call.clone();
    let senders = voice::senders(&call);
    let carrying = senders.clone();
    let redraw_side: Arc<dyn Fn() + Send + Sync> = {
        let (st, events, host, storage, senders) = (state.clone(), phone.events.clone(), phone.host.clone(), storage.clone(), senders.clone());
        Arc::new(move || {
            let carried = voice::carried(&senders);
            let st = st.lock().expect("state");
            push(&events, sidebar::json(&st, notify::hidden_rows(storage.as_deref().map(|s| s as &dyn Storage), &host, &st).as_ref(), &carried));
        })
    };
    let emojis = custom_emoji::List::default();
    let emoji_list = emojis.clone();
    let token = upload.clone();
    let mut known_pins = shared_pins.as_ref().map(|p| p.lock().expect("pins").clone()).unwrap_or_default();
    let (stop, guarded_state, told_failure) = (closing.clone(), state.clone(), events.clone());
    turn::spawn(move || guarded(&stop, &guarded_state, &told_failure, move || {
        let (_idle_tx, mut idle) = unbounded_channel();
        let secure = secure.unwrap_or_else(|| rt.block_on(lookup::pick_secure(&host, storage.as_deref().map(|s| s as &dyn Storage))));
        // shortcut: renewed once per connect, so a certificate that lapses mid-connection waits for the next one.
        if let (Some(store), Some(seed)) = (storage.as_deref(), dm_seed) {
            let old = gryt_session::account::has_old(store);
            if rt.block_on(gryt_session::account::fresh(store, &seed)).is_some() && old {
                push(&events, gryt_session::account::status(store));
            }
        }
        let (requests, pushes) = match mls.as_mut() {
            Some(m) => (&mut m.requests, Some(m.pushes.clone())),
            None => (&mut idle, None),
        };
        rt.block_on(connection::run(&host, secure, &mut rx, requests, pushes, &n, &mut phone, |s, mut event, at| {
            if matches!(event, Event::Closed) {
                return false;
            }
            if let Some(seed) = &dm_seed {
                open_sealed(&mut event, s, seed, &files, storage.as_deref().map(|st| st as &dyn Storage));
            }
            if let (Event::PinsChanged(pins), Some(storage), Some(shared)) = (&event, storage.as_deref(), &shared_pins) {
                match save_pin_changes(storage, &known_pins, pins) {
                    Ok(saved) => {
                        known_pins = saved;
                        *shared.lock().expect("pins") = known_pins.clone();
                    }
                    Err(message) => push(&events, json!({ "type": "error", "message": message })),
                }
            }
            if matches!(event, Event::Ready) {
                let place = dm_seed.zip(storage.clone()).map(|(seed, store)| let_in::Place { store, seed, scope: s.identity_scope() });
                let pins = storage.as_deref().and_then(|st| gryt_session::storage::load_peer_pins(st).ok()).unwrap_or_default();
                let_in::store().open(&host, &s.server_user_id().unwrap_or_default(), place, &pins, None);
            }
            if !let_in::store().comes_in(&host, &event, now_ms()) {
                contacts::push_lists(&events, storage.as_deref().map(|st| st as &dyn Storage), &host, &|id, thumb| s.file_access().url(&host, secure, id, thumb, now_ms()));
                return true;
            }
            picture::signed_in(&token, &host, secure, s.access_token());
            if matches!(event, Event::Ready | Event::EmojisUpdated) {
                custom_emoji::load(format!("{}://{host}", if secure { "https" } else { "http" }), emoji_list.clone(), events.clone());
            }
            sealed::signed_in(&files, &host, secure, s.file_access());
            dm_theme::signed_in(&host, secure, s.file_access(), &tx);
            if let Some(inputs) = &inputs {
                dm::forward(inputs, s, &event);
                pairing::signed_in(&host, secure, s.access_token());
            }
            if let (Event::ApproveAsked { ask_id, ticket }, Some(store)) = (&event, &storage) {
                account::asked(store.clone(), &events, ask_id.clone(), ticket.clone());
            }
            match &event {
                Event::VoiceGranted(g) => voice::granted(&in_call, &events, &st, &tx, g.clone(), redraw_side.clone()),
                Event::VoiceDropped { .. } => {
                    voice::dropped(&in_call);
                    voice::sound(&events, "disconnect");
                }
                Event::Ready => voice::reconnected(&in_call, &events, &st, &tx),
                Event::Refused(_, r) if r.voice_room => voice::refused(&in_call),
                _ => {}
            }
            let redraw = sidebar::changes(&event);
            let rights = matches!(event, Event::Ready | Event::InfoUpdated);
            let mut state = st.lock().expect("state");
            let before = matches!(event, Event::Roster(_) | Event::CallMembers { .. }).then(|| state.call_members.clone());
            let unread_before = matches!(event, Event::Message(_)).then(|| unread_json(&state));
            let notice = if let Event::Message(m) = &event { notify::notice(storage.as_deref().map(|s| s as &dyn Storage), &state, &host, m) } else { None };
            let kept = storage.as_deref().map(|s| s as &dyn Storage);
            let missed = if let (Event::Message(m), Some(n)) = (&event, &notice) { inbox::add(kept, inbox::from_message(&host, &state, m, n, &files)) } else { None };
            let last = if let Event::Message(m) = &event { group_line(&state, &host, m) } else { false };
            let friends = matches!(event, Event::Friends(_));
            let requests = matches!(event, Event::Ready | Event::Friends(_) | Event::DirectMessages { .. } | Event::DirectOpened(_) | Event::DirectLeft(_) | Event::MessageRequests(_));
            let channels = matches!(event, Event::Channels(_));
            let book = channels.then(|| state.open.as_deref().and_then(|id| state.book(id)).cloned());
            let pages = readme::changes(&event);
            let unsaved = match &event {
                Event::Ready => Some(Some(tr("The connection dropped. Save again."))),
                Event::Refused(..) => Some(None),
                _ => None,
            };
            let mut out = apply(&mut state, &host, secure, s, event, at, &tx);
            if channels {
                state.muted = notify::muted(storage.as_deref().map(|s| s as &dyn Storage), &host, &state);
            }
            if let (Some(n), Some(o)) = (notice, out.as_mut()) {
                o["notice"] = n;
            }
            if let Some(peer) = before.and_then(|b| voice::peer_sound(&state, &b)) {
                voice::sound(&events, peer);
            }
            let unread = unread_before.map(|b| (b, unread_json(&state))).and_then(|(b, now)| (b != now).then_some(now)).or_else(|| channels.then(|| unread_json(&state)));
            if let Some(was) = book {
                readme::changed(&state, was, &tx);
            }
            let unsaved = unsaved.and_then(|why| readme::save_failed(&mut state, why));
            let pages = pages.then(|| readme::view(&state, &|id, thumb| s.file_access().url(&host, secure, id, thumb, now_ms()))).flatten();
            let side = redraw.then(|| sidebar::json(&state, notify::hidden_rows(kept, &host, &state).as_ref(), &voice::carried(&carrying)));
            // The channel list can land before the info that says what we hold, so its may lists are redone here.
            let held = (rights && !state.channels.is_empty()).then(|| channels::json(&state));
            let rights = rights.then(|| admin::rights(&state));
            drop(state);
            let dms = last.then(|| dms_json(&host, &|id, thumb| sealed::link(&files, id, thumb).unwrap_or_default()));
            if friends {
                contacts::keep(kept, &host);
            }
            let asked = if friends { inbox::friend_requests(kept, &host) } else { None };
            for out in out.into_iter().chain(missed).chain(dms).chain(asked).chain(unread).chain(side).chain(rights).chain(held).chain(pages).chain(unsaved) {
                push(&events, out);
            }
            if requests {
                contacts::push_lists(&events, kept, &host, &|id, thumb| s.file_access().url(&host, secure, id, thumb, now_ms()));
            }
            !at.refused
        }));
    }));
    Link { commands, closing, nudge, state, mls: mls_inputs, host: phone_host, call, senders, upload, files: opener, emojis, dm_reactions }
}

// A panic on the connection thread ends the session with a crashed event, and the state stays usable for the app's commands.
fn guarded(closing: &AtomicBool, state: &Mutex<ServerState>, events: &Events, body: impl FnOnce()) {
    let Err(panic) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(body)) else { return };
    closing.store(true, Ordering::SeqCst);
    state.clear_poison();
    let why = panic.downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| panic.downcast_ref::<String>().cloned()).unwrap_or_default();
    push(events, json!({ "type": "crashed", "error": why }));
}

fn channels_json(st: &ServerState) -> Value {
    let may = |c: Option<&gryt_core::permissions::ChannelAnswers>| HOLD_MENU.iter().filter(|p| gryt_core::permissions::can_in(c, |p| st.can(p), p)).collect::<Vec<_>>();
    let poll_roles: Vec<Value> = st.roles.iter().filter(|r| r.id != "owner").map(|r| json!({ "id": r.id, "name": if r.name.is_empty() { &r.id } else { &r.name }, "color": r.color })).collect();
    json!({ "type": "channels", "open": st.open, "may": may(None), "polls": st.polls, "poll_roles": poll_roles, "channels": st.channels.iter().map(|c| json!({ "id": c.id, "name": c.name, "kind": c.kind, "forum": c.layout.as_deref() == Some("forum"), "readme": c.readme.is_some(), "tags": c.forum_tags, "description": c.description, "may": may(Some(&c.answers)) })).collect::<Vec<_>>() })
}

fn apply(st: &mut ServerState, host: &str, secure: bool, s: &Session, event: Event, at: &mut Attempt, tx: &UnboundedSender<Command>) -> Option<Value> {
    let send = |c: Option<Command>| {
        if let Some(c) = c {
            let _ = tx.send(c);
        }
    };
    let url = |id: &str, thumb: bool| s.file_access().url(host, secure, id, thumb, now_ms());
    match event {
        Event::Ready => {
            at.came_up = true;
            st.me = s.server_user_id().unwrap_or_default();
            let info = s.info()?;
            st.apply_info(info);
            send(Some(Command::GetServerSettings));
            Some(json!({ "type": "ready", "server": info.name, "me": s.server_user_id(), "secure": secure }))
        }
        Event::Channels(cs) => {
            st.apply_channels(cs);
            Some(channels::json(st))
        }
        Event::Scope(state) => {
            if state.channel_id.is_none() != st.scope.editing_folder { return None; }
            let want = st.scope.about.clone();
            st.apply_scope(state, want);
            Some(scope::view(st))
        }
        Event::Typing(who, typing) => {
            let shown = st.open.as_deref() == Some(who.conversation_id.as_str()) || (who.thread_id.is_some() && who.thread_id.as_deref() == st.thread_shown());
            st.apply_typing(who, typing, now_ms());
            shown.then(|| typing_json(st))
        }
        Event::Sidebar(items) => {
            st.apply_sidebar(items);
            None
        }
        Event::Roster(roster) => {
            st.apply_roster(&roster, &|_| false);
            let call = st.in_voice.clone().filter(|v| st.call_members.iter().any(|(c, _)| c == v));
            call.map(|c| call_members_json(st, &c))
        }
        Event::Members(ms) => {
            st.apply_members(ms);
            Some(members_json(st, &|id, thumb| s.file_access().url(host, secure, id, thumb, now_ms())))
        }
        Event::Message(m) => {
            let mut out = message_json(st, &m, &url);
            let here = st.open.as_deref() == Some(m.conversation_id.as_str()) && m.thread_id.is_none();
            send(st.apply_message_arrival(m, now_ms()).1);
            st.cap_cache(None);
            // Shown while history is open at an old message: it waits at the present, below the window.
            out["below"] = json!(here && st.present.is_some());
            Some(out)
        }
        Event::Edited(m) => {
            let mut out = message_json(st, &m, &url);
            out["type"] = json!("message_edited");
            st.apply_edited(m);
            Some(out)
        }
        Event::Deleted(d) => {
            st.apply_deleted(&d.message_id);
            Some(json!({ "type": "message_deleted", "conversation_id": d.conversation_id, "message_id": d.message_id }))
        }
        Event::MlsReports(taken) => Some(json!({ "type": "mls_reports", "taken": taken })),
        Event::MessageReported { new, .. } => Some(json!({ "type": "message_reported", "message": if new { tr("Report sent. Whoever runs this server can see it.") } else { tr("You have already reported this") } })),
        Event::EmojiQueue(q) => {
            st.apply_emoji_queue(q);
            None
        }
        Event::SearchResults(r) => {
            st.apply_search_results(r);
            let tab = |t: &gryt_session::state::SearchTab| {
                let hits: Vec<Value> = t.items.iter().map(|h| json!({ "conversation_id": h.conversation_id, "message_id": h.message_id, "snippet": h.snippet, "sender_id": h.sender_server_id, "name": h.sender_display_name, "created_at": h.created_at, "thread_id": h.thread_id })).collect();
                json!({ "hits": hits, "total": t.total, "loading": t.loading, "error": t.error, "has_more": t.has_more })
            };
            let [messages, files] = &st.search_answers.tabs;
            Some(json!({ "type": "search", "messages": tab(messages), "files": tab(files) }))
        }
        Event::Blocks(list) => Some(contacts::blocks_json(&list)),
        Event::Friends(list) => {
            friends::store().reconcile(host, list, now_ms());
            Some(contacts::friends_json(host))
        }
        Event::FriendRequest(p) => friends::store()
            .first_notice(host, &p.server_user_id)
            .then(|| json!({ "type": "friend_request", "id": p.server_user_id, "nickname": p.nickname })),
        Event::UserReplaced { target, owner_updated } => Some(json!({ "type": "user_replaced", "message": st.apply_user_replaced(&target, owner_updated) })),
        Event::UserReportSubmitted(id) => st.apply_user_report_answer(&id, false).map(|text| json!({ "type": "report_user", "id": id, "message": text })),
        Event::UserReportAlready(id) => st.apply_user_report_answer(&id, true).map(|text| json!({ "type": "report_user", "id": id, "message": text })),
        Event::ServerNotice(payload) => {
            st.apply_server_notice(host, &payload);
            Some(json!({ "type": "server_notice", "kind": st.server_notices.get(host).map(|n| n.kind()) }))
        }
        Event::Reachable(ids) => {
            st.apply_reachable(ids, true);
            Some(json!({ "type": "reachable", "ids": st.reachable }))
        }
        Event::VoiceGranted(g) => {
            let (status, joined) = st.apply_voice_granted(&g);
            send(Some(joined));
            Some(json!({ "type": "voice_granted", "room_id": g.room_id, "status": status }))
        }
        Event::VoiceDropped { reason, toast } => Some(json!({ "type": "voice_dropped", "reason": reason, "message": toast, "status": st.hang_up(reason) })),
        Event::CallIncoming(r) => Some(ring_json("call_incoming", &r)),
        Event::CallRinging(r) => Some(ring_json("call_ringing", &r)),
        Event::CallWithdrawn(w) => Some(json!({ "type": "call_withdrawn", "conversation_id": w.conversation_id, "reason": w.reason, "ended_by": w.ended_by, "message": w.said().filter(|_| w.ended_by.as_deref() != Some(st.me.as_str())) })),
        Event::CallError { error, message } => Some(json!({ "type": "call_error", "error": error, "message": message })),
        Event::CallMembers { conversation_id, server_user_ids, .. } => {
            st.call_members = gryt_core::call_members::remember_call_members(&st.call_members, &conversation_id, &server_user_ids);
            Some(call_members_json(st, &conversation_id))
        }
        Event::DeviceSwitch { message, new_device } => {
            st.apply_device_switch(message.clone(), new_device.clone());
            Some(json!({ "type": "device_switch", "message": message, "new_device": new_device }))
        }
        Event::Latency(ms) => {
            st.apply_latency(ms);
            None
        }
        Event::ServerClock(us) => {
            st.apply_server_clock(us);
            None
        }
        Event::DirectMessages { conversations, allow_dms } => {
            let_in::store().list(host, conversations, allow_dms);
            None
        }
        Event::MessageRequests(list) => {
            let_in::store().asked(host, list);
            None
        }
        Event::DirectOpened(c) => {
            let_in::store().opened(host, *c, now_ms());
            None
        }
        Event::DirectLeft(id) => {
            let_in::store().left(host, &id);
            None
        }
        Event::ThreadSummary { kind, payload } => {
            if let Some(id) = st.open.clone().filter(|id| kind != "history" && forum::is_forum(st, id)) {
                send(Some(Command::FetchTopics { conversation_id: id }));
            }
            Some(threads_json(st, kind, payload))
        }
        Event::ReadmePages { channel_id, messages } => {
            st.apply_readme(&channel_id, messages);
            None
        }
        Event::ReadmeSaved { page_id } => Some(readme::saved(st, tx, page_id)),
        Event::ReadmeDraft { event, data } => readme::draft_event(st, tx, &event, &data),
        Event::Topics(list) => {
            st.apply_topics(list);
            Some(forum::view(st))
        }
        Event::TopicCreated => {
            st.apply_topic_created();
            let mut out = forum::view(st);
            out["created"] = json!(true);
            Some(out)
        }
        Event::ForumError(said) => {
            st.apply_forum_error(said);
            Some(forum::view(st))
        }
        Event::ThreadHistory(h) => Some(json!({ "type": "thread_history", "conversation_id": h.conversation_id, "thread": thread_json(&h.thread), "root": h.root.map(|m| message_json(st, &m, &url)), "messages": h.items.iter().map(|m| message_json(st, m, &url)).collect::<Vec<_>>(), "has_more": h.has_more, "older": h.before.is_some() })),
        Event::ThreadError(said) => Some(json!({ "type": "thread_error", "message": said })),
        Event::History(ms, page) => {
            if page.conversation_id.as_str().is_some_and(|c| st.open.as_deref() != Some(c)) {
                st.cache_pages(ms);
                return None;
            }
            let asked = st.opening_at.as_ref().map(|(id, _)| id.clone());
            let gone = st.apply_history(ms, &page, history::PAGE as usize);
            let open_at = history::open_at(st, asked, &page, gone);
            let messages: Vec<Value> = st.messages.iter().map(|m| message_json(st, m, &url)).collect();
            Some(json!({ "type": "history", "conversation_id": page.conversation_id, "messages": messages, "has_older": !st.exhausted, "has_more": !st.exhausted, "detached": st.present.is_some(), "open_at": open_at }))
        }
        Event::Refused(why, refusal) => {
            let fatal = s.state() == State::Failed;
            let shown = st.apply_refused(&why, &refusal, false, fatal);
            send(shown.again);
            Some(json!({ "type": "refused", "message": refusal.message.unwrap_or(why), "error": refusal.error, "fatal": fatal, "voice": refusal.voice_room }))
        }
        Event::PollUpdated(u) => {
            let out = json!({ "type": "poll", "conversation_id": u.conversation_id, "message_id": u.message_id, "poll": poll::view(st, &u.conversation_id, &u.poll, now_ms()) });
            st.apply_poll_updated(u);
            Some(out)
        }
        Event::Pins(ps) => {
            let id = ps.conversation_id.clone();
            let items = match st.apply_pins(ps) {
                Some(other) => other.items,
                None => st.pins.clone(),
            };
            Some(json!({ "type": "pins", "conversation_id": id, "messages": items.iter().map(|m| message_json(st, m, &url)).collect::<Vec<_>>() }))
        }
        Event::AttachmentsSettled(a) => {
            st.apply_attachments(&a);
            let mut lists = std::iter::once(&st.messages).chain(st.cache.get(&a.conversation_id));
            lists.find_map(|l| l.iter().find(|m| m.message_id == a.message_id)).map(|m| message_json(st, m, &url))
        }
        Event::Pinned(ps) => {
            st.apply_pinned(&ps);
            Some(json!({ "type": "pinned", "conversation_id": ps.conversation_id, "message_id": ps.message_id, "pinned": ps.pinned_at.is_some() }))
        }
        Event::ReadList { counts, marked } => {
            st.apply_read_list(&counts, &marked);
            Some(unread_json(st))
        }
        Event::TipsSeen(seen) => Some(json!({ "type": "owner_tour", "seen": seen.iter().any(|t| t == gryt_core::tour::OWNER_TIP) })),
        Event::MentionCounts(counts, rows) => {
            st.apply_thread_mentions(&rows, false);
            send(st.apply_mention_counts(&counts, &rows, false));
            send(st.seen_thread());
            Some(unread_json(st))
        }
        Event::MentionNew(id, kind, thread) => {
            if let Some(thread) = &thread {
                st.add_thread_mention(&id, thread, kind.as_deref(), false);
            }
            send(st.apply_mention_new(&id, kind.as_deref(), false));
            send(st.seen_thread());
            Some(unread_json(st))
        }
        Event::ServerSettings(settings) => {
            let saved = st.apply_server_settings(&settings);
            Some(admin::settings(st, host, secure, saved))
        }
        Event::InfoUpdated => {
            st.apply_info(s.info()?);
            send(Some(Command::GetServerSettings));
            None
        }
        Event::Clients(clients) => {
            st.clients = clients;
            None
        }
        Event::MemberRoles(list) => {
            st.apply_member_roles(&list);
            Some(admin::member_roles(st))
        }
        Event::ModerationDone(text) => Some(json!({ "type": "moderation_done", "message": text })),
        Event::Unbanned => {
            send(Some(Command::ListBans));
            Some(json!({ "type": "moderation_done", "message": tr("Unbanned.") }))
        }
        Event::RoleSaved => {
            send(st.apply_role_saved());
            None
        }
        Event::StorageOverview(overview) if admin::can_view_storage(st) => Some(admin::storage_overview(&overview)),
        Event::StorageError(message) if admin::can_view_storage(st) => Some(json!({"type": "storage_error", "message": message})),
        Event::RoleDefinitions { roles, listed, permissions, defaults, identity_tiers } => {
            st.apply_role_definitions(roles, listed, permissions, defaults, identity_tiers);
            if st.scope.about.is_some() {
                return Some(scope::view(st));
            }
            let roles = definitions::roles(st);
            Some(json!({ "type": "roles", "roles": roles, "permissions": st.role_catalogue, "page": server_editors::roles(st)["page"] }))
        }
        Event::PermissionTemplates { permissions, templates } => {
            st.apply_permission_templates(permissions, templates);
            if st.scope.about.is_some() {
                return Some(scope::view(st));
            }
            Some(definitions::templates_view(st))
        }
        Event::MemberRoleUpdated(one) => {
            st.apply_member_role_updated(&one);
            Some(admin::member_roles(st))
        }
        Event::Invites(list) => {
            st.apply_invites(list);
            Some(admin::invites(st, host))
        }
        Event::InviteCreated(invite) => {
            st.apply_invite_created(invite);
            Some(admin::invites(st, host))
        }
        Event::InviteRevoked { code, revoked } => {
            st.apply_invite_revoked(&code, revoked);
            Some(admin::invites(st, host))
        }
        Event::Reports { reports, user_reports } => {
            st.apply_reports(reports, user_reports);
            Some(moderation_pages::reports(st, &url, None))
        }
        Event::ReportResolved { message_id, action, deleted_count } => {
            let toast = st.apply_report_resolved(&message_id, action, deleted_count);
            Some(moderation_pages::reports(st, &url, toast))
        }
        Event::UserReportResolved { reported, action } => {
            st.apply_user_report_resolved(&reported);
            Some(moderation_pages::reports(st, &url, action.map(|a| a.toast().to_string())))
        }
        Event::Bans(bans) => {
            st.apply_bans(bans);
            Some(admin::bans(st))
        }
        Event::Audit(items) => {
            st.apply_audit(items);
            Some(moderation_pages::audit(st))
        }
        Event::JoinRequestDecided { gryt_user_id, decision } => {
            st.join_requests.retain(|r| r.gryt_user_id != gryt_user_id);
            Some(moderation_pages::waiting(st, Some(decision.toast().into())))
        }
        Event::JoinRequests(requests) => {
            st.apply_join_requests(requests);
            Some(moderation_pages::waiting(st, None))
        }
        Event::Bots { bots, policy } => {
            st.apply_bots(bots, policy);
            Some(moderation_pages::bots(st, None))
        }
        Event::BotRegistered { nickname, claim_token } => {
            st.apply_bot_registered(nickname, claim_token);
            Some(moderation_pages::bots(st, None))
        }
        Event::OwnClient(me) => {
            st.apply_own_client(&me, host);
            Some(mute_json(st, None))
        }
        Event::ServerMuted { muted, until, reason } => {
            st.apply_server_muted(host, muted, until);
            Some(mute_json(st, reason))
        }
        Event::ServerDeafened(deafened) => {
            let text = st.apply_server_deafened(deafened);
            Some(mute_json(st, Some(text.to_string())))
        }
        Event::ChatError(error, _) => {
            let shown = st.apply_chat_error(&error, host, now_ms());
            Some(json!({ "type": "chat_error", "message": shown.toast.map(|t| t.1), "until": shown.countdown_until }))
        }
        Event::TokenError { message, terminal } => Some(trouble("token_error", st.apply_token_error(message, terminal, host, s), st)),
        Event::TokenRefreshed => {
            st.apply_token_refreshed(s);
            None
        }
        Event::TokenInvalid => Some(trouble("token_invalid", st.apply_token_invalid(host, s), st)),
        Event::Revoked { message, outcome } => st.apply_revoked(message, outcome, host, s).map(|(_, text)| trouble("revoked", text, st)),
        Event::SignedOutHere => {
            st.apply_signed_out_here();
            Some(trouble("signed_out_here", st.failure_message.clone().unwrap_or_default(), st))
        }
        Event::Kicked { reason, ban } => {
            let (text, why) = st.apply_kicked(reason, ban, host, s);
            let mut out = trouble("kicked", text, st);
            out["reason"] = why.into();
            Some(out)
        }
        Event::SessionReplaced(text) => {
            st.apply_session_replaced();
            Some(trouble("session_replaced", text, st))
        }
        Event::IdentityRefused { reason, message, .. } => {
            at.refused = true;
            Some(json!({ "type": "identity_refused", "reason": reason, "message": message }))
        }
        _ => None,
    }
}

fn profile(store: &dyn Storage) -> Value {
    match nickname(store) {
        Ok(nickname) => json!({ "type": "profile", "nickname": nickname }),
        Err(message) => json!({ "type": "error", "message": message }),
    }
}

fn call_members_json(st: &ServerState, conversation: &str) -> Value {
    let ids = st.call_members.iter().find(|(c, _)| c == conversation).map(|(_, ids)| ids.clone()).unwrap_or_default();
    let flag = |id: &str, key: &str| st.roster.iter().any(|(_, c)| c.get("serverUserId").and_then(Value::as_str) == Some(id) && c.get(key).and_then(Value::as_bool) == Some(true));
    let people: Vec<Value> = ids.iter().map(|id| json!({ "id": id, "muted": flag(id, "isMuted"), "deafened": flag(id, "isDeafened") })).collect();
    json!({ "type": "call_members", "conversation_id": conversation, "ids": ids, "people": people })
}

fn ring_json(kind: &str, r: &gryt_core::dm_call::Ring) -> Value {
    json!({ "type": kind, "conversation_id": r.conversation_id, "from": { "id": r.from_id, "nickname": r.from_nickname }, "expires_at": r.expires_at })
}

fn unread_json(st: &ServerState) -> Value {
    let loud = |id: &str| !st.muted.contains(id);
    let keep = |m: &HashMap<String, usize>| m.iter().filter(|(id, _)| loud(id)).map(|(id, n)| (id.clone(), *n)).collect::<HashMap<_, _>>();
    let threads: HashMap<&str, usize> = st.thread_unread.iter().filter(|(_, (c, _))| loud(c)).map(|(id, (_, n))| (id.as_str(), *n)).collect();
    let thread_unread: HashMap<&str, usize> = st.thread_unread_in().into_iter().filter(|(c, _)| loud(c)).collect();
    let thread_mentions: HashMap<&str, usize> = st.thread_mentions.iter().filter(|(_, (c, _))| loud(c)).map(|(id, (_, n))| (id.as_str(), *n)).collect();
    json!({ "type": "unread", "unread": keep(&st.unread), "mentions": keep(&st.mentions), "threads": threads, "thread_unread": thread_unread, "thread_mentions": thread_mentions })
}

fn mute_json(st: &ServerState, message: Option<String>) -> Value {
    json!({ "type": "server_mute", "muted": st.server_muted, "deafened": st.server_deafened, "message": message })
}

fn trouble(kind: &str, message: String, st: &ServerState) -> Value {
    json!({ "type": kind, "message": message, "failed": st.failed, "failure": st.failure })
}

// TS typingLabel, for the open conversation and the thread on screen.
fn typing_json(st: &ServerState) -> Value {
    let label = |typers: &[(String, String)]| match typers {
        [] => None,
        [(_, a)] => Some(trf!("{name} is typing…", name = a)),
        [(_, a), (_, b)] => Some(trf!("{names} are typing…", names = gryt_core::lang::list(&[a, b]))),
        [(_, a), (_, b), rest @ ..] => Some(trn!(rest.len(), "{names} and {count} more are typing…", "{names} and {count} more are typing…", names = format!("{a}, {b}"))),
    };
    json!({ "type": "typing", "conversation_id": st.open, "label": label(&st.typing), "thread_id": st.thread_shown(), "thread_label": label(&st.thread_typing) })
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

// A group's last line for the message list. True when this message is one.
fn group_line(st: &ServerState, host: &str, m: &Message) -> bool {
    let feeds = dm_feeds::store();
    let Some(entry) = feeds.all().into_iter().find(|e| e.host == host && e.conversation.conversation_id == m.conversation_id && e.conversation.is_group()) else { return false };
    let text = gryt_core::mentions::plain_text(m.body(), &|_, _| None);
    let line = gryt_core::dm_rows::preview_line(&entry, m.sender_id.as_deref().unwrap_or_default(), &text, !m.files().is_empty(), Some(&st.me));
    if let Some(at) = m.created_at_ms() {
        let_in::store().written(host, &m.conversation_id, &gryt_core::protocol::ms_to_iso(at));
    }
    if !line.is_empty() {
        feeds.set_preview(gryt_core::dm_rows::preview_key(host, &m.conversation_id), line);
    }
    true
}

fn dms_json(host: &str, url: FileUrl) -> Value {
    let feeds = dm_feeds::store();
    let conversations: Vec<Value> = feeds
        .for_host(host)
        .iter()
        .map(|c| {
            let person = |p: &gryt_core::dm::Participant| {
                let picture = art::avatar_url(&p.nickname, p.avatar_worn.as_deref(), p.avatar_file_id.as_ref().map(|id| url(id, false)).filter(|u| !u.is_empty()));
                json!({ "id": p.server_user_id, "nickname": p.nickname, "picture": picture })
            };
            json!({
                "id": c.conversation_id,
                "kind": c.kind,
                "title": gryt_core::dm::conversation_title(c),
                "name": c.name,
                "last_message_at": c.last_message_at,
                "request": contacts::standing_json(c),
                "preview": feeds.preview(&gryt_core::dm_rows::preview_key(host, &c.conversation_id)),
                "other": c.other.as_ref().map(person),
                "members": c.members.iter().map(person).collect::<Vec<_>>(),
                "themes": c.theme.is_some(),
                "theme": dm_theme::stored(c.theme.as_ref(), url),
            })
        })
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
    let events = Events::default();
    // SAFETY: NULL, or a GrytStorage the caller owns for the length of this call.
    let storage = match unsafe { storage.as_ref() }.copied() {
        None => None,
        Some(GrytStorage { ctx, get: Some(get), put: Some(put), delete_key: Some(delete), get_seed: Some(get_seed), put_seed: Some(put_seed) }) => {
            Some(Arc::new(HostStorage(Mutex::new(Some(Callbacks { ctx, get, put, delete, get_seed, put_seed })), events.clone())))
        }
        Some(_) => return std::ptr::null_mut(),
    };
    match parse(config_json) {
        Some(Value::Object(_)) => Box::into_raw(Box::new(GrytSession { events, link: Mutex::default(), storage, scan: Mutex::default(), pairing: Mutex::default(), old_messages: Mutex::default(), mic_test: Mutex::default(), video: video::Video::default(), turn: turn::current() })),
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
    // A panic can't unwind out of extern "C": uncaught, it would abort the whole app.
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| turn::during(session.turn, || session.handle(command)))).map_or(-1, |()| 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn gryt_session_poll_event_json(session: *mut GrytSession) -> *mut c_char {
    // SAFETY: as in gryt_session_send_json.
    let Some(session) = (unsafe { session.as_ref() }) else { return std::ptr::null_mut() };
    match session.events.lock().expect("event queue").queue.pop_front() {
        Some(event) => CString::new(event.to_string()).map_or(std::ptr::null_mut(), CString::into_raw),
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
pub extern "C" fn gryt_session_set_video_callback(session: *mut GrytSession, callback: Option<video::FrameCallback>, user_data: *mut c_void) {
    // SAFETY: as in gryt_session_send_json.
    let Some(session) = (unsafe { session.as_ref() }) else { return };
    video::set_sink(&session.video, callback, user_data);
}

#[unsafe(no_mangle)]
pub extern "C" fn gryt_session_send_video(session: *mut GrytSession, track: u8, keyframe: i32, data: *const u8, len: usize) -> i32 {
    // SAFETY: as in gryt_session_send_json.
    let Some(session) = (unsafe { session.as_ref() }) else { return -1 };
    if data.is_null() {
        return -1;
    }
    // SAFETY: gryt.h asks for len readable bytes at data.
    video::send(&session.video, track, keyframe != 0, unsafe { std::slice::from_raw_parts(data, len) })
}

fn lang_offers() -> Vec<Value> {
    use lang::download::{offers, size_text, State};
    offers().iter().map(|o| {
        let (state, percent) = match o.state {
            State::Away => ("away", None),
            State::Getting(percent) => ("getting", Some(percent)),
            State::Failed => ("failed", None),
            State::Here => ("here", None),
            State::Wanted => ("wanted", None),
        };
        json!({ "code": o.language.code, "name": o.language.name, "english": o.language.english, "hello": o.language.hello, "done": o.language.percent, "size": size_text(o.language), "state": state, "percent": percent })
    }).collect()
}

// Whoever hears that a language arrived, asks gryt_lang again.
static LANG_EVENTS: Mutex<Option<Events>> = Mutex::new(None);

#[unsafe(no_mangle)]
pub extern "C" fn gryt_lang(request_json: *const c_char) -> *mut c_char {
    let Some(ask) = parse(request_json) else { return std::ptr::null_mut() };
    let system: Vec<String> = ask["system"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect();
    let unfinished = ask["unfinished"].as_bool().unwrap_or(false);
    if let Some(dir) = ask["dir"].as_str() {
        gryt_core::packs::open_first(std::path::Path::new(dir));
    }
    for (key, act) in [("get", lang::download::get as fn(&str)), ("remove", lang::download::remove)] {
        if let Some(code) = ask[key].as_str() {
            act(code);
            return CString::new(json!({ "offers": lang_offers() }).to_string()).map_or(std::ptr::null_mut(), CString::into_raw);
        }
    }
    let code = lang::download::follow(ask["choice"].as_str().unwrap_or(lang::SYSTEM), &system, unfinished, |change| {
        if let Some(events) = LANG_EVENTS.lock().expect("language events").as_ref() {
            push(events, match change {
                lang::download::Change::Text => json!({ "type": "language" }),
                lang::download::Change::Offers => json!({ "type": "languages", "offers": lang_offers(), "settling": lang::download::settling() }),
            });
        }
    });
    let languages: Vec<Value> = lang::here(unfinished).iter().map(|(code, name)| json!({ "code": code, "name": name })).collect();
    let answer = json!({ "code": code, "spoken": lang::spoken(&system), "settling": lang::download::settling(), "languages": languages, "offers": lang_offers(), "lines": lang::lines() });
    CString::new(answer.to_string()).map_or(std::ptr::null_mut(), CString::into_raw)
}

#[unsafe(no_mangle)]
pub extern "C" fn gryt_accounts(request_json: *const c_char) -> *mut c_char {
    let Some(ask) = parse(request_json) else { return std::ptr::null_mut() };
    CString::new(accounts::answer(&ask).to_string()).map_or(std::ptr::null_mut(), CString::into_raw)
}

#[unsafe(no_mangle)]
pub extern "C" fn gryt_lang_form(n: u64) -> c_uint {
    lang::current_form(n) as c_uint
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

    #[test]
    fn a_command_that_panics_is_refused_rather_than_aborting() {
        let config = CString::new("{}").unwrap();
        let session = gryt_session_new(config.as_ptr(), std::ptr::null());
        // SAFETY: the session was just made and is freed below.
        let held = unsafe { &*session };
        let _ = std::thread::scope(|s| s.spawn(|| {
            let _link = held.link.lock().unwrap();
            panic!("poison the link");
        }).join());
        let ping = CString::new(r#"{"type":"ping"}"#).unwrap();
        assert_eq!(gryt_session_send_json(session, ping.as_ptr()), -1);
        gryt_session_free(session);
    }

    #[test]
    fn the_typing_line_reads_like_the_phone_app() {
        let label = |names: &[&str]| {
            let st = ServerState { open: Some("c".into()), typing: names.iter().map(|n| (n.to_string(), n.to_string())).collect(), ..Default::default() };
            typing_json(&st)["label"].clone()
        };
        assert_eq!(label(&[]), Value::Null);
        assert_eq!(label(&["Kari"]), "Kari is typing…");
        assert_eq!(label(&["Kari", "Per"]), "Kari and Per are typing…");
        assert_eq!(label(&["Kari", "Per", "Liv", "Nils"]), "Kari, Per and 2 more are typing…");
    }

    #[test]
    fn a_name_takes_its_role_colour_and_none_without_one() {
        let roles = serde_json::from_value(json!([{ "id": "mod", "name": "Mods", "color": "#3b82f6" }, { "id": "member", "name": "Member" }])).unwrap();
        let st = ServerState { roles, ..Default::default() };
        let (dark, light) = name_colors(&st, "mod");
        assert!(dark.is_some() && light.is_some() && dark != light);
        assert_eq!(name_colors(&st, "member"), (None, None));
    }

    #[test]
    fn thread_updates_go_out_merged_and_deletes_as_sent() {
        let mut st = ServerState { open: Some("c".into()), ..Default::default() };
        threads_json(&mut st, "history", json!([{ "thread_id": "t", "root_message_id": "m", "conversation_id": "c", "title": "Plan", "reply_count": 1 }]));
        let out = threads_json(&mut st, "updated", json!({ "thread_id": "t", "root_message_id": "m", "conversation_id": "c", "reply_count": 2 }));
        assert_eq!((out["threads"][0]["title"].as_str(), out["threads"][0]["reply_count"].as_u64()), (Some("Plan"), Some(2)));
        let gone = threads_json(&mut st, "deleted", json!({ "thread_id": "t", "root_message_id": "m", "conversation_id": "c" }));
        assert_eq!(gone["threads"][0]["thread_id"], "t");
        assert!(st.thread_summaries.get("m").is_none());
    }

    #[test]
    fn the_member_list_signs_every_picture_with_the_signer_it_is_given() {
        let mut st = ServerState::default();
        st.apply_members(serde_json::from_value(json!([{ "serverUserId": "u1", "nickname": "Kari", "avatarFileId": "a1", "bannerFileId": "b1", "bannerVideo": true }])).unwrap());
        let out = members_json(&st, &|id, thumb| format!("{id}:{thumb}"));
        let m = &out["members"][0];
        assert_eq!((m["picture"].as_str(), m["banner"].as_str(), m["banner_video"].as_str()), (Some("a1:false"), Some("b1:true"), Some("b1:false")));
        st.apply_members(serde_json::from_value(json!([{ "serverUserId": "u1", "nickname": "Kari N/å" }, { "serverUserId": "u2", "nickname": "Finch", "avatarFileId": "a1", "avatarWorn": "----aw----acabab" }])).unwrap());
        let out = members_json(&st, &|id, thumb| format!("{id}:{thumb}"));
        let urls: Vec<&str> = out["members"].as_array().unwrap().iter().filter_map(|m| m["picture"].as_str()).collect();
        assert!(urls.contains(&"gryt-owl:/Kari%20N%2F%C3%A5") && urls.contains(&"gryt-owl:/Finch/----aw----acabab"), "{urls:?}");
        assert!(urls.iter().all(|u| art::owl_png(u).is_some()));
    }

    #[test]
    fn files_say_how_to_draw_them_and_only_pictures_get_links() {
        let m: Message = serde_json::from_value(json!({ "conversation_id": "c", "message_id": "m", "text": "", "enriched_attachments": [
            { "file_id": "a", "mime": "image/png", "has_thumbnail": true, "width": 4, "height": 3 },
            { "file_id": "b", "mime": "application/pdf", "original_name": "plan.pdf", "size": 2048 },
            { "file_id": "c", "mime": "image/png", "processing": true },
            { "file_id": "d", "mime": "video/mp4" },
            { "file_id": "e", "mime": "image/png", "deleted": true, "has_thumbnail": true },
        ] })).unwrap();
        let files = files_json(&m, &|id, thumb| format!("{id}{}", if thumb { "?thumb" } else { "" }));
        assert_eq!((&files[0]["state"], &files[0]["url"], &files[0]["full"]), (&json!("image"), &json!("a?thumb"), &json!("a")));
        assert_eq!((&files[1]["state"], &files[1]["name"], &files[1]["url"]), (&json!("file"), &json!("plan.pdf"), &Value::Null));
        assert_eq!(files[2]["state"], "checking");
        assert_eq!((&files[3]["state"], &files[3]["url"], &files[3]["full"]), (&json!("video"), &Value::Null, &json!("d")));
        assert_eq!((&files[4]["state"], &files[4]["url"]), (&json!("image_deleted"), &Value::Null));
    }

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
    fn call_members_carry_each_persons_mute_and_deafen_from_the_roster() {
        let mut st = ServerState { call_members: vec![("dm_a".into(), vec!["u1".into(), "u2".into()])], ..Default::default() };
        st.roster = vec![("c1".into(), json!({ "serverUserId": "u1", "isMuted": true })), ("c2".into(), json!({ "serverUserId": "u2", "isDeafened": true }))];
        let out = call_members_json(&st, "dm_a");
        assert_eq!(out["people"], json!([{ "id": "u1", "muted": true, "deafened": false }, { "id": "u2", "muted": false, "deafened": true }]));
        assert_eq!(call_members_json(&st, "dm_b")["ids"], json!([]));
    }

    #[test]
    fn commands_that_start_threads_fit_on_a_small_stack() {
        std::thread::Builder::new()
            .stack_size(256 * 1024)
            .spawn(|| {
                let s = gryt_session_new(c"{}".as_ptr(), std::ptr::null());
                for command in [
                    c"{\"type\":\"link_start\",\"relay\":\"http://127.0.0.1:9\"}",
                    c"{\"type\":\"link_stop\"}",
                    c"{\"type\":\"approve_start\",\"relay\":\"http://127.0.0.1:9\",\"code\":\"ABCD\"}",
                    c"{\"type\":\"approve_stop\"}",
                    c"{\"type\":\"account\"}",
                    c"{\"type\":\"push_leave\"}",
                ] {
                    assert_eq!(gryt_session_send_json(s, command.as_ptr()), 0);
                }
                gryt_session_free(s);
            })
            .unwrap()
            .join()
            .unwrap();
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
        let (one, seed, _) = session.identity("one.example", None, None, None).unwrap();
        assert_eq!(session.identity("one.example", None, None, None).unwrap().0, one);
        assert_ne!(session.identity("two.example", None, None, None).unwrap().0, one);
        let pinned = Arc::new(Mutex::new(Pins::default()));
        pinned.lock().unwrap().save_pin("key-2", json!({}), "one.example", Some("lineage".into()), 0);
        let derived = |scope: &str| local_identity(&seed.unwrap(), scope).unwrap().secret_bytes().to_vec();
        assert_eq!(session.identity("one.example", None, Some(&pinned), None).unwrap().0, derived("srv:lineage"));
        assert_eq!(session.identity("one.example", None, Some(&pinned), Some("one.example".into())).unwrap().0, one);
        assert_eq!(SEED_PUTS.load(Ordering::SeqCst), 1);
        assert_eq!(SEED.lock().unwrap().as_deref(), seed.as_ref().map(|s| &s[..]));
        let mut missing = storage;
        missing.put_seed = None;
        assert!(gryt_session_new(c"{}".as_ptr(), &missing).is_null());
        gryt_session_free(s);
    }

    extern "C" fn unreachable_seed(_: *mut c_void, _: *mut GrytValue) -> c_int {
        SEED_UNREACHABLE
    }
    extern "C" fn no_new_seed(_: *mut c_void, _: *const u8, _: usize) -> c_int {
        panic!("a new seed over a backup that couldn't be read")
    }

    #[test]
    fn a_connect_with_an_unreachable_backup_says_so_and_makes_no_seed() {
        let storage = GrytStorage { ctx: std::ptr::null_mut(), get: Some(nothing), put: Some(put), delete_key: Some(delete), get_seed: Some(unreachable_seed), put_seed: Some(no_new_seed) };
        let s = gryt_session_new(c"{}".as_ptr(), &storage);
        assert_eq!(gryt_session_send_json(s, c"{\"type\":\"connect\",\"host\":\"127.0.0.1:1\"}".as_ptr()), 0);
        assert_eq!(poll(s), Some(json!({ "type": "backup_unreachable" })));
        assert_eq!(poll(s).unwrap()["message"], tr(BACKUP_UNREACHABLE));
        gryt_session_free(s);
    }

    static GETS_AFTER_FREE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

    extern "C" fn counted(_: *mut c_void, _: *const c_char, _: *mut GrytValue) -> c_int {
        GETS_AFTER_FREE.fetch_add(1, Ordering::SeqCst);
        0
    }

    #[test]
    fn a_key_with_a_nul_byte_is_an_error_not_a_panic() {
        let storage = GrytStorage { ctx: std::ptr::null_mut(), get: Some(nothing), put: Some(put), delete_key: Some(delete), get_seed: Some(get_seed), put_seed: Some(put_seed) };
        let s = gryt_session_new(c"{}".as_ptr(), &storage);
        let kept = unsafe { &*s }.storage.clone().unwrap();
        assert!(kept.get("a\0b").is_err());
        assert!(kept.put("a\0b", b"x").is_err());
        assert!(kept.delete("a\0b").is_err());
        assert!(kept.get("profile").is_ok());
        gryt_session_free(s);
    }

    #[test]
    fn a_panic_on_the_connection_thread_ends_the_session_and_leaves_state_usable() {
        let (closing, state, events) = (AtomicBool::new(false), Mutex::new(ServerState::default()), Events::default());
        guarded(&closing, &state, &events, || {
            let _st = state.lock().unwrap();
            panic!("boom");
        });
        assert!(closing.load(Ordering::SeqCst));
        assert!(state.lock().is_ok());
        let e = events.lock().unwrap().queue.pop_front().unwrap();
        assert_eq!(e, json!({ "type": "crashed", "error": "boom" }));
        guarded(&closing, &state, &events, || {});
        assert!(events.lock().unwrap().queue.is_empty());
    }

    #[test]
    fn a_freed_session_never_calls_the_storage_again() {
        let storage = GrytStorage { ctx: std::ptr::null_mut(), get: Some(counted), put: Some(put), delete_key: Some(delete), get_seed: Some(get_seed), put_seed: Some(put_seed) };
        let s = gryt_session_new(c"{}".as_ptr(), &storage);
        let kept = unsafe { &*s }.storage.clone().unwrap();
        assert!(kept.get("profile").is_ok());
        gryt_session_free(s);
        assert!(kept.get("profile").is_err());
        assert!(kept.put("profile", b"x").is_err());
        assert_eq!(GETS_AFTER_FREE.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn freeing_a_connected_session_closes_its_socket_and_stays_closed() {
        let tcp = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let connect = CString::new(json!({ "type": "connect", "host": tcp.local_addr().unwrap().to_string(), "secure": false }).to_string()).unwrap();
        let s = gryt_session_new(c"{}".as_ptr(), std::ptr::null());
        gryt_session_send_json(s, connect.as_ptr());
        let stream = tcp.accept().unwrap().0;
        stream.set_read_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
        let mut ws = tungstenite::accept(stream).unwrap();
        gryt_session_free(s);
        loop {
            match ws.read() {
                Ok(m) if m.is_close() => break,
                Ok(_) => {}
                Err(tungstenite::Error::ConnectionClosed) => break,
                Err(e) => panic!("the socket stayed open: {e}"),
            }
        }
        tcp.set_nonblocking(true).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(1500));
        assert!(tcp.accept().is_err(), "the freed session connected again");
    }
}
