use gryt_core::lang::tr;
use gryt_core::trf;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::{Arc, LazyLock, Mutex};

use gryt_core::dm::Conversation;
use gryt_core::dm_archive::{self, Archive, Content};
use gryt_core::member_keys::{self, PinnedPeople};
use gryt_core::mls_driver::{Decrypted, Driver, Flight, LogEntry, MlsEvents, SealingMode, WelcomeDelivery, Wire};
use gryt_core::peer_pins::Pins;
use gryt_core::protocol::{Member, Message};
use gryt_core::refile::{Later, Uploads};
use gryt_core::sealed_attachment::SealedAttachmentKey;
use gryt_core::session::{Command, Event, Session};
use gryt_core::transport::Push;
use gryt_session::key_wait::KeyWait;
use serde_json::json;
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};

use crate::{let_in, Shared};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Copy {
    Asking,
    Missing,
}

pub enum Job {
    Ready { scope: String, me: String },
    Push(Push),
    Members(Vec<Member>),
    Conversations(Vec<Conversation>, bool),
    Send { conversation_id: String, content: Content, attachment_ids: Vec<String>, local: BTreeMap<String, String> },
    Import { conversation_id: String, content: Content, attachment_ids: Vec<String>, done: std::sync::mpsc::Sender<Result<(), String>> },
    Ids { conversation_id: String, done: std::sync::mpsc::Sender<std::collections::HashSet<String>> },
    Opened { conversation_id: String },
    // Drops this device's copy of a message request that was deleted.
    Forget { conversation_id: String },
    AskOwn { conversation_id: String },
    Discard { conversation_id: String, id: String },
    AskCopy { conversation_id: String, name: String },
    Imported { conversation_id: String, sender: String, id: String, entries: Vec<dm_archive::ImportEntry>, at: i64 },
    Diagnose { conversation_id: String, path: String },
    MarkCompared { peer: String, name: String, thumbprint: String, dm_public_key: String },
    ShareHistory { conversation_id: String, to: String, name: String },
    RequestAdd { conversation_id: String },
    RetryArchive,
    ClearArchive,
    OwnDevices,
    RemoveOwnDevices(Vec<String>),
    CheckOwnDevices,
    HistoryRecords { done: tokio::sync::oneshot::Sender<Vec<gryt_core::history_chunks::Record>> },
    HistoryPut { records: Vec<gryt_core::history_chunks::Record>, done: std::sync::mpsc::Sender<Result<(), String>> },
    AddOwnDevice { device_id: String, order: Vec<String>, progress: Box<dyn FnMut(usize, usize) + Send>, done: tokio::sync::oneshot::Sender<Result<Vec<gryt_core::mls_driver::OwnDeviceAdd>, &'static str>> },
    GroupPositions { done: tokio::sync::oneshot::Sender<Vec<gryt_core::mls_driver::GroupPosition>> },
    SendHistory { conversation_id: String, content: Content, done: std::sync::mpsc::Sender<Result<(), String>> },
    Keep { conversation_id: String, entries: Vec<dm_archive::HistoryEntry>, done: std::sync::mpsc::Sender<Result<(), String>> },
    PeerSpoke { conversation_id: String, peer: String, done: std::sync::mpsc::Sender<bool> },
    Joined { conversation_id: String },
    Asked { conversation_id: String, heard: bool },
}

// Every answer is a full copy in the server's log, so a device whose copy never opens here isn't asked for ever.
const ASK_OWN_TIMES: u32 = 4;
const ASK_OWN_GAP: std::time::Duration = std::time::Duration::from_secs(10);
const ASK_OWN_AGAIN: std::time::Duration = std::time::Duration::from_secs(20);

fn dir() -> Option<std::path::PathBuf> {
    Some(std::path::PathBuf::from(crate::local_store::config_base()?).join("gryt-rs"))
}

fn file(scope: &str, kind: &str) -> Option<std::path::PathBuf> {
    let safe: String = scope.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect();
    Some(dir()?.join("mls").join(format!("{safe}.{kind}")))
}

// Each write gets its own temp file, so two files of one scope written at once can't swap contents.
pub(crate) fn write(path: &std::path::Path, bytes: &[u8]) {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let kind = path.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default();
    let tmp = path.with_extension(format!("{kind}.{}-{}.tmp", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    let written = crate::local_store::write_private(&tmp, bytes).and_then(|()| std::fs::rename(&tmp, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
}

// A pin file that exists but doesn't parse would reset every pin, so DMs stay off until it's fixed.
pub fn pins_unreadable() -> bool {
    let text = dir().and_then(|d| std::fs::read_to_string(d.join("peer-pins.json")).ok());
    text.is_some_and(|t| serde_json::from_str::<Pins>(&t).is_err())
}

static PEER_PINS: LazyLock<Arc<Mutex<Pins>>> = LazyLock::new(|| {
    let pins = dir().and_then(|d| std::fs::read_to_string(d.join("peer-pins.json")).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    Arc::new(Mutex::new(pins))
});

pub fn peer_pins() -> Pins {
    PEER_PINS.lock().expect("peer pins").clone()
}

pub fn pinned_dm_key(scope: &str, member: &str) -> Option<[u8; 32]> {
    let pins = PEER_PINS.lock().expect("peer pins");
    let pin = gryt_core::peer_pins::get(&pins, scope, member)?;
    gryt_core::server_pins::base64url_decode(&pin.dm_public_key)?.try_into().ok()
}

pub fn merge_peer_pins(from_link: Pins) {
    let mut pins = PEER_PINS.lock().expect("peer pins");
    for (key, pin) in from_link {
        pins.entry(key).or_insert(pin);
    }
    save_pins(&pins);
}

fn own_ids() -> member_keys::OwnIds {
    dir().and_then(|d| std::fs::read(d.join("own-ids.json")).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn save_own_ids(ids: &member_keys::OwnIds) {
    if let (Some(d), Ok(b)) = (dir(), serde_json::to_vec(ids)) {
        write(&d.join("own-ids.json"), &b);
    }
}

pub(crate) fn forget_own_ids() {
    save_own_ids(&member_keys::OwnIds::new());
}

pub(crate) fn note_account_sign_in() {
    let mut ids = own_ids();
    member_keys::note_account_sign_in(&mut ids, now_ms());
    save_own_ids(&ids);
}

fn save_pins(pins: &Pins) {
    if pins_unreadable() {
        return;
    }
    if let (Some(d), Ok(text)) = (dir(), serde_json::to_string(pins)) {
        write(&d.join("peer-pins.json"), text.as_bytes());
    }
}

pub fn device_name() -> String {
    #[cfg(target_os = "macos")]
    let name = std::process::Command::new("scutil").args(["--get", "ComputerName"]).output().ok().and_then(|o| String::from_utf8(o.stdout).ok());
    #[cfg(not(target_os = "macos"))]
    let name = std::env::var("COMPUTERNAME").ok().or_else(|| std::fs::read_to_string("/etc/hostname").ok());
    let name = name.map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).unwrap_or_else(|| "Gryt".into());
    let mut cut = name.len().min(gryt_core::device_certificate::MAX_DEVICE_NAME_BYTES);
    while !name.is_char_boundary(cut) {
        cut -= 1;
    }
    name[..cut].to_string()
}

pub fn observe(jobs: &UnboundedSender<Job>, session: &Session, event: &Event) {
    let job = match event {
        Event::Ready => {
            let scope = session.identity_scope();
            if session.sent_claim_link() {
                let mut ids = own_ids();
                member_keys::note_guest_claim(&mut ids, &scope);
                save_own_ids(&ids);
            }
            Job::Ready { scope, me: session.server_user_id().unwrap_or_default() }
        }
        Event::Members(list) => Job::Members(list.clone()),
        Event::DirectMessages { conversations, .. } => Job::Conversations(conversations.clone(), true),
        Event::MessageRequests(list) => Job::Conversations(list.clone(), false),
        Event::DirectOpened(c) => {
            let _ = jobs.send(Job::Conversations(vec![(**c).clone()], false));
            Job::Opened { conversation_id: c.conversation_id.clone() }
        }
        _ => return,
    };
    let _ = jobs.send(job);
}

fn removed_here(scope: &str) -> bool {
    file(scope, "removed").is_some_and(|p| p.exists())
}

pub fn clear_removed_everywhere() {
    let Some(d) = dir().map(|d| d.join("mls")) else { return };
    for entry in std::fs::read_dir(d).into_iter().flatten().flatten() {
        if entry.path().extension().is_some_and(|e| e == "removed") {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

struct Files;

pub fn files() -> Arc<dyn gryt_session::storage::Storage> {
    Arc::new(Files)
}

impl gryt_session::storage::Storage for Files {
    fn get(&self, key: &str) -> Result<Option<Vec<u8>>, String> {
        match std::fs::read(dir().ok_or(tr("No folder for Gryt's files."))?.join(key)) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }

    fn put(&self, key: &str, value: &[u8]) -> Result<(), String> {
        let path = dir().ok_or(tr("No folder for Gryt's files."))?.join(key);
        crate::local_store::write_private(&path, value).map_err(|e| e.to_string())
    }

    fn delete(&self, key: &str) -> Result<(), String> {
        match std::fs::remove_file(dir().ok_or(tr("No folder for Gryt's files."))?.join(key)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        }
    }

    fn seed(&self) -> Result<Option<[u8; 32]>, String> {
        gryt_session::storage::Storage::seed(&crate::seed_store::Store)
    }

    fn put_seed(&self, seed: &[u8; 32]) -> Result<(), String> {
        crate::seed_store::replace(seed)
    }
}

// Only the next start forgets the old state: this run's drivers still hold the old seed and would save it again.
pub fn new_seed(seed: &[u8; 32], scopes: impl IntoIterator<Item = String>) -> Result<(), String> {
    let kinds = ["state", "archive", "seen", "removed"];
    let here = std::fs::read_dir(dir().map(|d| d.join("mls")).unwrap_or_default()).into_iter().flatten().flatten().map(|e| e.path());
    let here = here.filter(|p| p.extension().is_some_and(|e| kinds.iter().any(|k| e == *k))).filter_map(|p| Some(p.file_stem()?.to_string_lossy().into_owned()));
    let scopes: std::collections::BTreeSet<String> = here.chain(scopes).collect();
    gryt_session::mls_dm::change_seed(&Files, seed, &scopes.into_iter().collect::<Vec<_>>())
}

pub fn finish_reset() {
    gryt_session::mls_dm::finish_reset(&Files);
}

// For a run that joins with the new seed: a marker still here would delete those joins on the next start.
pub fn reset_now() -> Result<(), String> {
    finish_reset();
    match gryt_session::storage::Storage::get(&Files, gryt_session::mls_dm::RESET) {
        Ok(None) => Ok(()),
        _ => Err("the old seed's files are still waiting to be cleared".into()),
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

pub fn message(text: String, reply_to: Option<String>) -> Content {
    Content::Message { id: new_id(), text, reply_to, attachments: None }
}

pub(crate) fn new_id() -> String {
    let mut b: [u8; 16] = gryt_core::seed::generate_seed()[..16].try_into().expect("16 bytes");
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..])
}

type Held = (String, Content, i64, Vec<String>, BTreeMap<String, String>);

struct Store {
    archive: Archive,
    held: Vec<Held>,
    failed_sends: Vec<(String, Content, i64, String)>,
    resume: Vec<Held>,
    unjoined: Vec<(Flight, Content)>,
    joined: Vec<String>,
    unsaved: Vec<(String, String, Option<String>, Content, i64)>,
    // Log entries that came as a push, so a catch-up after a reconnect counts without notifying.
    pushed: std::collections::HashSet<(String, u64)>,
    failed: bool,
    seed: [u8; 32],
    scope: String,
    shared: Arc<Mutex<Shared>>,
}

impl Store {
    // As Gryt's useMlsConversation: the row says why, and its text goes back to the message box.
    fn fail(&mut self, conversation_id: &str, content: Content, code: &str) {
        let Content::Message { text, .. } = &content else { return };
        self.shared.lock().expect("ui state").returned_uploads.push(crate::attach_upload::Draft { dm: true, conversation_id: conversation_id.into(), thread_id: None, text: text.clone(), files: Vec::new(), reply_to: None, edit: None });
        let at = self.held.iter().find(|(_, h, ..)| h.id() == content.id()).map_or_else(now_ms, |h| h.2);
        self.failed_sends.push((conversation_id.into(), content, at, gryt_core::mls_notice::send_failure(code)));
        self.show(conversation_id);
    }

    fn let_in(&mut self) -> Vec<(Flight, Content)> {
        let joined = std::mem::take(&mut self.joined);
        let (due, rest) = std::mem::take(&mut self.unjoined).into_iter().partition(|(f, _)| joined.contains(&f.conversation_id));
        self.unjoined = rest;
        due
    }

    fn take_held(&mut self, conversation_id: &str) -> Vec<(Flight, Content)> {
        let (due, rest) = std::mem::take(&mut self.unjoined).into_iter().partition(|(f, _)| f.conversation_id == conversation_id);
        self.unjoined = rest;
        due
    }

    fn holds(&self, conversation_id: &str) -> bool {
        self.unjoined.iter().any(|(f, _)| f.conversation_id == conversation_id)
    }

    // A delete of a message that never went takes it back here, so the friend sees neither.
    fn take_back(&mut self, waiting: &mut Vec<(Flight, Content)>, conversation_id: &str, content: &Content) -> bool {
        let Content::Delete { id } = content else { return false };
        let this = |c: &str, m: &Content| c == conversation_id && m.id() == id;
        let message = |c: &str, m: &Content| this(c, m) && matches!(m, Content::Message { .. });
        let unsent = waiting.iter().chain(&self.unjoined).any(|(f, m)| message(&f.conversation_id, m)) || self.resume.iter().any(|(c, m, ..)| message(c, m));
        if unsent {
            let gone = |c: &str, m: &Content, local: &BTreeMap<String, String>| this(c, m) && { forget_recordings(local, m); true };
            waiting.retain(|(f, m)| !gone(&f.conversation_id, m, f.local()));
            self.unjoined.retain(|(f, m)| !gone(&f.conversation_id, m, f.local()));
            self.resume.retain(|(c, m, _, _, local)| !gone(c, m, local));
        }
        unsent
    }

    fn take_failed(&mut self, conversation_id: &str, id: &str) -> Option<Content> {
        let i = self.failed_sends.iter().position(|(c, content, ..)| c == conversation_id && content.id() == id)?;
        let (_, content, ..) = self.failed_sends.remove(i);
        self.show(conversation_id);
        Some(content)
    }

    fn wipe(&mut self) {
        if let Some(p) = file(&self.scope, "removed") {
            write(&p, crate::now_ms().to_string().as_bytes());
        }
        for kind in ["archive", "state"] {
            if let Some(p) = file(&self.scope, kind) {
                let _ = std::fs::remove_file(p);
            }
        }
        self.archive = Archive::default();
        let host = self.shared.lock().expect("ui state").host.clone();
        crate::inbox::forget(&host);
        crate::history_asks::forget_host(&host);
        let ids: Vec<String> = self.shared.lock().expect("ui state").dm_messages.keys().cloned().collect();
        for id in ids {
            self.show(&id);
        }
    }

    fn apply(&mut self, conversation_id: &str, sender: &str, device: Option<&str>, content: Content, at: i64) {
        if self.failed {
            self.unsaved.push((conversation_id.into(), sender.into(), device.map(String::from), content.clone(), at));
        }
        self.archive.apply(conversation_id, sender, device, content, at);
        self.save();
    }

    fn save(&self) {
        if self.failed || removed_here(&self.scope) {
            return;
        }
        if let Some(p) = file(&self.scope, "archive") {
            write(&p, &self.archive.seal(&self.seed, &self.scope));
        }
    }

    fn show(&self, conversation_id: &str) {
        let mut st = self.shared.lock().expect("ui state");
        let name = |id: &str| st.members.iter().find(|m| m.id == id).map(|m| m.name.clone()).unwrap_or_default();
        let lines: Vec<Message> = self
            .archive
            .messages(conversation_id)
            .iter()
            .filter_map(|m| {
                let files: Vec<serde_json::Value> = m.attachments.iter().flatten().filter(|(id, _)| crate::sealed_files::valid_id(id)).filter_map(|(id, key)| {
                    let key: SealedAttachmentKey = serde_json::from_value(key.clone()).ok()?;
                    let row = json!({ "file_id": id, "mime": key.mime, "size": key.size, "original_name": key.name, "width": key.width, "height": key.height, "voice": key.voice, "open_sealed": true });
                    crate::sealed_files::register(id, conversation_id, key, self.shared.clone());
                    Some(row)
                }).collect();
                serde_json::from_value(json!({
                    "attachments": files.iter().map(|f| f["file_id"].clone()).collect::<Vec<_>>(), "enriched_attachments": files,
                    "conversationId": conversation_id, "messageId": m.message_id, "senderServerUserId": m.sender_id,
                    "senderNickname": name(&m.sender_id), "text": m.text, "createdAt": m.sent_at, "replyToMessageId": m.reply_to, "editedAt": m.edited_at, "reactions": m.reactions, "imported_from": m.imported_from,
                    "shared_by": m.shared_by.as_ref().filter(|s| **s != st.me).map(|s| Some(name(s)).filter(|n| !n.is_empty()).unwrap_or_else(|| "them".into())),
                }))
                .ok()
            })
            .chain(self.held.iter().filter(|(c, ..)| c == conversation_id).filter_map(|(_, content, at, ..)| {
                let Content::Message { id, text, reply_to, .. } = content else { return None };
                serde_json::from_value(json!({
                    "conversationId": conversation_id, "messageId": id, "senderServerUserId": st.me, "senderNickname": name(&st.me),
                    "text": text, "createdAt": at, "replyToMessageId": reply_to, "waiting": true,
                }))
                .ok()
            }))
            .chain(self.failed_sends.iter().filter(|(c, ..)| c == conversation_id).filter_map(|(_, content, at, failure)| {
                let Content::Message { id, text, reply_to, .. } = content else { return None };
                serde_json::from_value(json!({
                    "conversationId": conversation_id, "messageId": id, "senderServerUserId": st.me, "senderNickname": name(&st.me),
                    "text": text, "createdAt": at, "replyToMessageId": reply_to, "failed": true, "failure": failure,
                }))
                .ok()
            }))
            .collect();
        if let Some(last) = self.archive.messages(conversation_id).last() {
            let has_files = last.attachments.as_ref().is_some_and(|a| !a.is_empty());
            let voice = last.text.trim().is_empty() && last.attachments.iter().flatten().any(|(_, f)| f["voice"].is_object());
            let text = if voice { tr(gryt_core::voice_note::LINE) } else { &last.text };
            let mut line = gryt_core::dm_rows::one_to_one_preview(&last.sender_id, text, has_files, Some(&st.me));
            if let Some(by) = last.shared_by.as_ref().filter(|by| **by != st.me && !line.is_empty()) {
                let by = Some(name(by)).filter(|n| !n.is_empty()).unwrap_or_else(|| tr("them").into());
                line = format!("{line} ({})", trf!("shared by {name}", name = by));
            }
            crate::dm_feeds::store().set_preview(gryt_core::dm_rows::preview_key(&st.host, conversation_id), line);
        }
        st.dm_messages.insert(conversation_id.into(), lines);
        if st.dm_open.as_deref() == Some(conversation_id) && st.panel == crate::Panel::Messages {
            st.unread.remove(conversation_id);
        }
        drop(st);
        crate::wake();
    }
}

fn notify_dm(shared: &Arc<Mutex<Shared>>, conversation_id: &str, sender: &str, text: &str, files: usize) {
    let st = shared.lock().expect("ui state");
    let level = crate::notify_prefs::prefs().conversation_level(&st.host, conversation_id, Some(&crate::notify_prefs::placement(&st, conversation_id)));
    let notify = gryt_core::notification_prefs::should_notify(level, &gryt_core::notification_prefs::Arrival {
        sender: Some(sender),
        me: (!st.me.is_empty()).then_some(st.me.as_str()),
        in_thread: false,
        viewing_this_server: crate::shown_host() == st.host,
        window_focused: crate::away::focused(),
        mentions_me: false,
    });
    if !notify {
        return;
    }
    crate::sounds::message_arrived();
    let name = st.members.iter().find(|m| m.id == sender).map(|m| m.name.clone()).filter(|n| !n.is_empty());
    crate::os_notify::arrived(crate::os_notify::Note {
        title: name.clone().unwrap_or_else(|| tr("New message").into()),
        body: gryt_core::notification_prefs::notification_body(&gryt_core::mentions::plain_text(text, &|_, _| None), files),
        to: None,
        face: gryt_core::owl_avatar::face(st.avatar_url(sender), name.as_deref().unwrap_or_default(), st.worn_of(sender)),
    });
}

struct Events(Arc<Mutex<Store>>);

impl MlsEvents for Events {
    fn on_message(&mut self, m: Decrypted) {
        let live = self.0.lock().expect("archive").pushed.remove(&(m.conversation_id.clone(), m.seq));
        let dm_archive::Read::Content(content) = dm_archive::read(&m.plaintext) else { return };
        let (host, me) = {
            let shared = self.0.lock().expect("archive").shared.clone();
            let st = shared.lock().expect("ui state");
            (st.host.clone(), st.me.clone())
        };
        if !let_in::store().message(&host, &m.conversation_id, &m.sender_server_user_id, now_ms()) {
            if !gryt_core::message_requests::kept(&content) {
                return;
            }
            let at = gryt_core::protocol::iso_to_ms(&m.created_at).unwrap_or_else(now_ms);
            let mut s = self.0.lock().expect("archive");
            s.apply(&m.conversation_id, &m.sender_server_user_id, Some(&m.sender_device_id), content, at);
            return s.show(&m.conversation_id);
        }
        // Only your own devices hold the key this was signed with.
        if m.sender_server_user_id == me && gryt_core::message_requests::kept(&content) {
            let_in::store().wrote(&host, &m.conversation_id);
        }
        if let Content::ImportBundle { id, attachments } = content {
            self.open_bundle(m, id, attachments);
            return;
        }
        let content = if matches!(content, Content::History { .. }) {
            self.problem(Some(&m.conversation_id), |p| p.undecryptable = 0);
            crate::history_asks::forget(&host, &m.conversation_id);
            set_copy(&self.0.lock().expect("archive").shared, &m.conversation_id, None);
            let listed = crate::dm_feeds::store().for_host(&host).into_iter().find(|c| c.conversation_id == m.conversation_id);
            let members = listed.map_or_else(|| vec![me.clone(), m.sender_server_user_id.clone()], |c| c.members.iter().map(|u| u.server_user_id.clone()).collect());
            let s = self.0.lock().expect("archive");
            crate::history_asks::admit(&host, &m.conversation_id, &members, |id| s.archive.messages(&m.conversation_id).iter().any(|x| x.message_id == id), content, now_ms())
        } else {
            content
        };
        let at = gryt_core::protocol::iso_to_ms(&m.created_at).unwrap_or_else(now_ms);
        let arrived = match &content {
            Content::Message { text, attachments, .. } => Some((text.clone(), attachments.as_ref().map_or(0, |a| a.len()))),
            _ => None,
        };
        let id = content.id().to_string();
        let mut s = self.0.lock().expect("archive");
        {
            let mut st = s.shared.lock().expect("ui state");
            let open = st.dm_open.as_deref() == Some(m.conversation_id.as_str()) && st.panel == crate::Panel::Messages && st.chat_under_call().is_none();
            st.apply_dm_arrival(&m.conversation_id, &m.sender_server_user_id, &content, open);
            crate::inbox::direct(&st, &m.conversation_id, &m.sender_server_user_id, at, &content);
        }
        s.apply(&m.conversation_id, &m.sender_server_user_id, Some(&m.sender_device_id), content, at);
        note_archived(&s, &m.conversation_id, &id, m.seq, m.epoch as i64);
        s.show(&m.conversation_id);
        let shared = s.shared.clone();
        drop(s);
        if let Some((text, files)) = arrived.filter(|_| live) {
            notify_dm(&shared, &m.conversation_id, &m.sender_server_user_id, &text, files);
        }
    }

    fn on_device_removed(&mut self) {
        self.0.lock().expect("archive").wipe();
        self.problem(None, |_| {});
    }

    fn on_undecryptable(&mut self, conversation_id: &str, _seq: u64, _reason: &str) {
        self.problem(Some(conversation_id), |p| p.undecryptable += 1);
    }

    fn on_group_lost(&mut self, conversation_id: &str, reason: &str) {
        let lost = gryt_core::mls_notice::Lost::from_reason(reason);
        self.problem(Some(conversation_id), |p| p.lost = Some(lost));
    }

    fn on_joined(&mut self, conversation_id: &str, _group_id: &str) {
        self.0.lock().expect("archive").joined.push(conversation_id.into());
        self.problem(Some(conversation_id), |p| p.lost = None);
        let mls = self.0.lock().expect("archive").shared.lock().expect("ui state").mls.clone();
        if let Some(mls) = mls {
            let _ = mls.send(Job::Joined { conversation_id: conversation_id.into() });
        }
    }

    fn on_held(&mut self, conversation_id: &str, count: usize) {
        self.problem(Some(conversation_id), |p| p.held = count as u32);
    }
}

impl Events {
    fn open_bundle(&self, m: Decrypted, id: String, attachments: serde_json::Map<String, serde_json::Value>) {
        let shared = self.0.lock().expect("archive").shared.clone();
        let Some((file_id, key)) = attachments.into_iter().next() else { return };
        let Ok(key) = serde_json::from_value::<gryt_core::sealed_attachment::SealedAttachmentKey>(key) else { return };
        let at = gryt_core::protocol::iso_to_ms(&m.created_at).unwrap_or_else(now_ms);
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
            for _ in 0..5 {
                let url = shared.lock().expect("ui state").server_file_url(&file_id, false);
                let opened = url.and_then(|u| rt.block_on(gryt_core::http::get(&u, 64 * 1024 * 1024)).ok()).filter(|r| r.status == 200)
                    .and_then(|r| gryt_core::sealed_attachment::open(&r.body, &m.conversation_id, &key).ok())
                    .and_then(|b| dm_archive::read_import_bundle(&b))
                    .filter(|e| !e.is_empty());
                if let Some(entries) = opened {
                    if let Some(mls) = shared.lock().expect("ui state").mls.clone() {
                        let _ = mls.send(Job::Imported { conversation_id: m.conversation_id.clone(), sender: m.sender_server_user_id.clone(), id, entries, at });
                    }
                    return;
                }
                std::thread::sleep(std::time::Duration::from_secs(2));
            }
            eprintln!("mls      an import's file didn't open in {}", m.conversation_id);
            shared.lock().expect("ui state").dm_problems.entry(m.conversation_id).or_default().undecryptable += 1;
            crate::wake();
        });
    }

    fn problem(&self, conversation_id: Option<&str>, change: impl FnOnce(&mut gryt_core::mls_notice::Problems)) {
        let shared = self.0.lock().expect("archive").shared.clone();
        shared.lock().expect("ui state").state.apply_dm_problem(conversation_id, change);
        crate::wake();
    }
}

fn set_copy(shared: &Arc<Mutex<Shared>>, conversation_id: &str, to: Option<Copy>) {
    let mut st = shared.lock().expect("ui state");
    match to {
        Some(c) => st.dm_copy.insert(conversation_id.into(), c),
        None => st.dm_copy.remove(conversation_id),
    };
    st.revision += 1;
    drop(st);
    crate::wake();
}

fn open_dm(shared: &Arc<Mutex<Shared>>) -> Option<String> {
    let st = shared.lock().expect("ui state");
    st.dm_open.clone().filter(|_| st.panel == crate::Panel::Messages)
}

fn send_toast(shared: &Arc<Mutex<Shared>>, news: Option<(&str, crate::toasts::Tone)>) {
    let mut st = shared.lock().expect("ui state");
    match news {
        Some((text, tone)) => crate::toasts::push(&mut st, crate::toasts::line("dm-send", text, tone, crate::now_ms())),
        None => st.toasts.retain(|t| !(t.id == "dm-send" && t.tone == crate::toasts::Tone::Plain)),
    }
    drop(st);
    crate::wake();
}

async fn publish_keys_again(wire: &Wire, seed: &[u8; 32], shared: &Arc<Mutex<Shared>>, again: &UnboundedSender<Job>, due: KeyWait) -> Option<KeyWait> {
    if removed_here(&due.scope) {
        return None;
    }
    let imported = crate::seed_store::imported_keys().ok().and_then(|keys| keys.into_iter().find(|k| k.scope == due.scope)).map(|k| k.identity);
    let mut ids = own_ids();
    let p = match member_keys::publish_own(wire, seed, &due.scope, &due.me, imported, &mut ids, &device_name(), now_ms() / 1000).await {
        Ok(p) => p,
        Err(e) => {
            status(shared, trf!("Encrypted messages: {why}", why = e));
            return None;
        }
    };
    save_own_ids(&ids);
    if let Some(next) = KeyWait::after(&p.result, &due.scope, &due.me, Some(&due)) {
        return Some(next);
    }
    let mut st = shared.lock().expect("ui state");
    if let (Some(identity), Ok(dm)) = (&p.identity, gryt_core::seed::dm_key_pair(seed, &due.scope)) {
        st.own_compare = Some((identity.public_jwk().thumbprint(), gryt_core::identity::b64url(&dm.public_key)));
    }
    if st.awaiting_link && !p.unlinked {
        let _ = again.send(Job::Ready { scope: due.scope, me: due.me });
    }
    drop(st);
    crate::wake();
    None
}

fn status(shared: &Arc<Mutex<Shared>>, text: String) {
    shared.lock().expect("ui state").status = text;
    crate::wake();
}

fn open_archive(seed: &[u8; 32], scope: &str) -> (Archive, bool) {
    match file(scope, "archive").and_then(|p| std::fs::read(p).ok()) {
        None => (Archive::default(), false),
        Some(b) => match Archive::open(seed, scope, &b) {
            Ok(a) => (a, false),
            Err(_) => (Archive::default(), true),
        },
    }
}

async fn check_own_devices(d: &mut Driver, shared: &Arc<Mutex<Shared>>, scope: &str) {
    if crate::linked_devices::HELD.load(std::sync::atomic::Ordering::Relaxed) > 0 {
        return;
    }
    let Ok(list) = d.own_devices().await else { return };
    let host = shared.lock().expect("ui state").host.clone();
    for n in crate::linked_devices::note(&host, scope, &list) {
        let servers = crate::linked_devices::servers_for(&n.device_id);
        crate::pairing::linked_toast(&mut shared.lock().expect("ui state"), &n.device_id, n.name.as_deref(), servers, crate::now_ms());
    }
    crate::wake();
}

fn ask_due(wire: &Wire, again: &UnboundedSender<Job>, host: &str, members: &[Member]) {
    for conversation_id in crate::history_asks::due(host, |id| members.iter().any(|m| m.server_user_id == id && m.status != "offline"), now_ms()) {
        let (wire, again) = (wire.clone(), again.clone());
        tokio::spawn(async move {
            let heard = wire.call("dm:history:ask", json!({ "conversationId": conversation_id }), vec![]).await.is_ok();
            let _ = again.send(Job::Asked { conversation_id, heard });
        });
    }
}

async fn share_next(driver: &mut Option<Driver>, sharing: &mut VecDeque<(String, String, Content)>) {
    let Some((conversation_id, peer, batch)) = sharing.pop_front() else { return };
    let Some(d) = driver.as_mut() else { return sharing.clear() };
    if let Err(e) = d.send(&conversation_id, &peer, &dm_archive::encode(&batch), &[]).await {
        eprintln!("mls      history not sent: {}", e.message);
        sharing.retain(|(c, ..)| *c != conversation_id);
    }
}

async fn share_history(d: &mut Driver, store: &Arc<Mutex<Store>>, conversation_id: &str, peer: &str) -> usize {
    let entries = store.lock().expect("archive").archive.history(conversation_id);
    let mut sent = 0;
    for batch in gryt_core::history_ask::share(entries) {
        let n = if let Content::History { entries, .. } = &batch { entries.len() } else { 0 };
        match d.send(conversation_id, peer, &dm_archive::encode(&batch), &[]).await {
            Ok(_) => sent += n,
            Err(e) => {
                eprintln!("mls      history not sent: {}", e.message);
                break;
            }
        }
    }
    sent
}

async fn resume(d: &mut Driver, me: &str, name: Option<&str>, s: &Arc<Mutex<Store>>, shared: &Arc<Mutex<Shared>>, conversations: &HashMap<String, Vec<String>>, uploads: &dyn Uploads) -> Vec<(Flight, Content)> {
    let due: Vec<(String, Content, Vec<String>, BTreeMap<String, String>)> = {
        let mut st = s.lock().expect("archive");
        let (due, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut st.resume).into_iter().partition(|(c, ..)| conversations.contains_key(c));
        st.resume = rest;
        due.into_iter().filter(|(c, content, ..)| !matches!(content, Content::Message { id, .. } if st.archive.messages(c).iter().any(|m| &m.message_id == id))).map(|(c, content, _, files, local)| (c, content, files, local)).collect()
    };
    let mut out = Vec::new();
    for (c, mut content, files, local) in due {
        let Some(peer) = conversations[&c].iter().find(|u| *u != me).cloned() else { continue };
        let mut f = Flight::for_content(&c, &peer, &content, name, &files).with_local(local);
        if !s.lock().expect("archive").holds(&c) {
            f.refile(uploads, &mut content).await;
        }
        out.extend(send(d, me, s, shared, f, content).await);
    }
    out
}

// Behind whatever of its conversation is still held, so it keeps its place and costs no welcome wait.
async fn send(d: &mut Driver, me: &str, store: &Arc<Mutex<Store>>, shared: &Arc<Mutex<Shared>>, f: Flight, content: Content) -> Option<(Flight, Content)> {
    let free = {
        let mut s = store.lock().expect("archive");
        if s.holds(&f.conversation_id) {
            s.unjoined.push((f, content));
            None
        } else {
            Some((f, content))
        }
    };
    let (f, content) = free?;
    deliver(d, me, store, shared, f, content).await
}

async fn send_held(d: &mut Driver, me: &str, store: &Arc<Mutex<Store>>, shared: &Arc<Mutex<Shared>>, due: Vec<(Flight, Content)>, uploads: &dyn Uploads) -> Vec<(Flight, Content)> {
    let mut offline = Vec::new();
    for (mut f, mut content) in due {
        f.renew();
        if !store.lock().expect("archive").holds(&f.conversation_id) {
            f.refile(uploads, &mut content).await;
        }
        offline.extend(send(d, me, store, shared, f, content).await);
    }
    offline
}

fn own_name<'a>(members: &'a [Member], me: &str) -> Option<&'a str> {
    members.iter().find(|m| m.server_user_id == me).map(|m| m.nickname.as_str())
}

fn sync_held(store: &Option<Arc<Mutex<Store>>>, waiting: &[(Flight, Content)]) {
    let Some(store) = store else { return };
    let mut s = store.lock().expect("archive");
    let now = now_ms();
    let same = |a: &Content, b: &Content| a == b || matches!((a, b), (Content::Message { id: x, .. }, Content::Message { id: y, .. }) if x == y);
    let next: Vec<Held> = waiting
        .iter()
        .chain(&s.unjoined)
        .map(|(f, c)| {
            let at = s.held.iter().find(|(_, h, ..)| same(h, c)).map_or(now, |h| h.2);
            (f.conversation_id.clone(), c.clone(), at, f.attachment_ids().to_vec(), f.local().clone())
        })
        .collect();
    let next: Vec<Held> = next.into_iter().chain(s.resume.iter().cloned()).collect();
    let mut touched: Vec<String> = s.held.iter().chain(next.iter()).map(|(c, ..)| c.clone()).collect();
    touched.dedup();
    let outbox: Vec<dm_archive::Outboxed> = next.iter().map(|(c, content, at, files, local)| dm_archive::Outboxed { local: local.clone(), ..dm_archive::Outboxed::new(c, content, files, *at) }).collect();
    if s.archive.outbox != outbox {
        s.archive.outbox = outbox;
        s.save();
    }
    s.held = next;
    for c in touched {
        s.show(&c);
    }
}

fn note_archived(s: &Store, conversation_id: &str, id: &str, seq: u64, epoch: i64) {
    if !crate::pairing_run::noting() {
        return;
    }
    let Some(m) = s.archive.messages(conversation_id).iter().find(|m| m.message_id == id) else { return };
    let host = s.shared.lock().expect("ui state").host.clone();
    let record = gryt_core::pairing_history::to_record(&s.scope, conversation_id, m);
    crate::pairing_run::note(gryt_core::pairing_history::Noted { host, conversation_id: conversation_id.into(), seq, epoch, record });
}

// A voice message is recorded for this send only, so its file goes once the send is done either way.
fn forget_recordings(local: &BTreeMap<String, String>, content: &Content) {
    let (Content::Message { attachments: Some(files), .. } | Content::Edit { attachments: Some(files), .. }) = content else { return };
    for (id, path) in local {
        if files.get(id).is_some_and(|k| k.get("voice").is_some_and(|v| !v.is_null())) {
            let _ = std::fs::remove_file(path);
        }
    }
}

struct Served(Arc<Mutex<Shared>>);

impl Uploads for Served {
    fn gone<'a>(&'a self, id: &'a str) -> Later<'a, bool> {
        let url = self.0.lock().expect("ui state").server_file_url(id, false);
        Box::pin(async move { if let Some(url) = url { gryt_core::refile::gone_at(&url).await } else { false } })
    }

    fn upload(&self, sealed: Vec<u8>) -> Later<'_, Result<String, String>> {
        let (base, token) = {
            let st = self.0.lock().expect("ui state");
            (st.http_base(), st.token.clone())
        };
        Box::pin(async move { crate::attach_upload::upload_sealed_bytes(&base, &token, &sealed).await })
    }
}

async fn deliver(d: &mut Driver, me: &str, store: &Arc<Mutex<Store>>, shared: &Arc<Mutex<Shared>>, mut f: Flight, content: Content) -> Option<(Flight, Content)> {
    match d.fly(&mut f).await {
        Ok(seq) => {
            forget_recordings(f.local(), &content);
            let mut s = store.lock().expect("archive");
            let device = d.device_id().to_string();
            let id = content.id().to_string();
            s.apply(&f.conversation_id, me, Some(&device), content, now_ms());
            note_archived(&s, &f.conversation_id, &id, seq, -1);
            s.show(&f.conversation_id);
            drop(s);
            send_toast(shared, None);
            None
        }
        Err(e) if e.code == "offline" => {
            send_toast(shared, Some((tr("Offline. Your message goes when the connection is back."), crate::toasts::Tone::Plain)));
            Some((f, content))
        }
        Err(e) if e.not_let_in() => {
            send_toast(shared, None);
            store.lock().expect("archive").unjoined.push((f, content));
            None
        }
        Err(e) => {
            send_toast(shared, None);
            forget_recordings(f.local(), &content);
            store.lock().expect("archive").fail(&f.conversation_id, content, e.code);
            None
        }
    }
}

pub fn start(seed: [u8; 32], wire: Wire, shared: Arc<Mutex<Shared>>, session: UnboundedSender<Command>) -> (UnboundedSender<Job>, UnboundedSender<Push>) {
    let uploads = Arc::new(Served(shared.clone()));
    start_with(seed, wire, shared, session, uploads)
}

fn start_with(seed: [u8; 32], wire: Wire, shared: Arc<Mutex<Shared>>, session: UnboundedSender<Command>, uploads: Arc<dyn Uploads>) -> (UnboundedSender<Job>, UnboundedSender<Push>) {
    let (jobs, mut rx) = unbounded_channel::<Job>();
    let (pushes, mut pushed) = unbounded_channel::<Push>();
    let forward = jobs.clone();
    let again = jobs.clone();
    tokio::spawn(async move {
        while let Some(p) = pushed.recv().await {
            let _ = forward.send(Job::Push(p));
        }
    });
    tokio::spawn(async move {
        let mut driver: Option<Driver> = None;
        let mut people: Option<Arc<PinnedPeople>> = None;
        let mut store: Option<Arc<Mutex<Store>>> = None;
        let mut members: Vec<Member> = Vec::new();
        let mut conversations: HashMap<String, Vec<String>> = HashMap::new();
        // A Welcome for a DM not listed yet: its members are needed to check anyone in it.
        let mut held: Vec<WelcomeDelivery> = Vec::new();
        let mut waiting: Vec<(Flight, Content)> = Vec::new();
        let mut sharing: VecDeque<(String, String, Content)> = VecDeque::new();
        let mut asked_own: HashMap<String, u32> = HashMap::new();
        let mut tried_own: HashMap<String, std::time::Instant> = HashMap::new();
        let mut key_states: std::collections::BTreeMap<String, member_keys::MemberKeyState> = Default::default();
        let mut unopened: Option<(String, String)> = None;
        let mut listed = false;
        let listed_now = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let mut before_list: Option<(String, String)> = None;
        let mut keys_again: Option<KeyWait> = None;
        loop {
            if let (Some(d), Some(p), Some(s)) = (driver.as_mut(), &people, &store) {
                let due = s.lock().expect("archive").let_in();
                if !due.is_empty() {
                    waiting.extend(send_held(d, &p.me, s, &shared, due, &*uploads).await);
                    sync_held(&store, &waiting);
                }
            }
            let host = shared.lock().expect("ui state").host.clone();
            let ask_at = crate::history_asks::next_due(&host).map(|at| std::time::Instant::now() + std::time::Duration::from_millis(at.saturating_sub(now_ms()).max(0) as u64));
            let next = match waiting.iter().map(|(f, _)| f.give_up).chain(driver.as_ref().and_then(Driver::next_due)).chain(keys_again.as_ref().map(|k| k.at)).chain(ask_at).min() {
                _ if !sharing.is_empty() => match rx.try_recv() {
                    Ok(job) => Some(job),
                    Err(tokio::sync::mpsc::error::TryRecvError::Empty) => {
                        share_next(&mut driver, &mut sharing).await;
                        continue;
                    }
                    Err(_) => None,
                },
                None => rx.recv().await,
                Some(at) => match tokio::time::timeout_at(at.into(), rx.recv()).await {
                    Ok(job) => job,
                    Err(_) => {
                        if let Some(due) = keys_again.take_if(|k| k.at <= std::time::Instant::now()) {
                            keys_again = publish_keys_again(&wire, &seed, &shared, &again, due).await;
                        }
                        if let Some(d) = driver.as_mut() {
                            d.run_due().await;
                        }
                        ask_due(&wire, &again, &host, &members);
                        let now = std::time::Instant::now();
                        let (gone, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut waiting).into_iter().partition(|(f, _)| f.give_up <= now);
                        waiting = kept;
                        if gone.is_empty() {
                            continue;
                        }
                        if let Some(s) = &store {
                            for (f, content) in gone {
                                forget_recordings(f.local(), &content);
                                s.lock().expect("archive").fail(&f.conversation_id, content, "offline");
                            }
                        }
                        sync_held(&store, &waiting);
                        send_toast(&shared, None);
                        continue;
                    }
                },
            };
            let Some(job) = next else { break };
            match job {
                Job::Ready { scope, me } => {
                    if !listed {
                        if before_list.replace((scope, me)).is_none() {
                            let (session, listed_now) = (session.clone(), listed_now.clone());
                            tokio::spawn(async move {
                                let mut wait = 2;
                                while !listed_now.load(std::sync::atomic::Ordering::SeqCst) && session.send(Command::ListDirectMessages).is_ok() {
                                    tokio::time::sleep(std::time::Duration::from_secs(wait)).await;
                                    wait = (wait * 2).min(60);
                                }
                            });
                        }
                        continue;
                    }
                    if removed_here(&scope) {
                        for kind in ["archive", "state"] {
                            if let Some(p) = file(&scope, kind) {
                                let _ = std::fs::remove_file(p);
                            }
                        }
                        shared.lock().expect("ui state").dm_device_removed = true;
                        keys_again = None;
                        crate::wake();
                        continue;
                    }
                    if let Ok(dm) = gryt_core::seed::dm_key_pair(&seed, &scope) {
                        crate::group_dm::set_keys(&shared, &scope, &me, dm);
                    }
                    let registered = file(&scope, "state").is_some_and(|p| p.exists());
                    if driver.is_none() {
                        let sealed = file(&scope, "state").and_then(|p| std::fs::read(p).ok());
                        let (archive, failed) = open_archive(&seed, &scope);
                        shared.lock().expect("ui state").dm_archive_failed = failed;
                        let resume: Vec<Held> = archive.outbox.iter().map(|o| (o.conversation_id.clone(), o.content(), o.at, o.files.clone(), o.local.clone())).collect();
                        let s = Arc::new(Mutex::new(Store { archive, held: resume.clone(), failed_sends: Vec::new(), resume, unjoined: Vec::new(), joined: Vec::new(), unsaved: Vec::new(), pushed: Default::default(), failed, seed, scope: scope.clone(), shared: shared.clone() }));
                        let p = Arc::new(PinnedPeople {
                            pins: PEER_PINS.clone(),
                            scope: scope.clone(),
                            me: me.clone(),
                            own_person_key: match gryt_core::person_key::derive(&seed, &scope) {
                                Ok(k) => k.public_key,
                                Err(_) => continue,
                            },
                            require_proof: false,
                            members: Mutex::new(conversations.clone()),
                            seen: Mutex::new(file(&scope, "seen").and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()),
                            save_seen: Some(Box::new({
                                let path = file(&scope, "seen");
                                move |seen| {
                                    if let (Some(p), Ok(b)) = (&path, serde_json::to_vec(seen)) {
                                        write(p, &b);
                                    }
                                }
                            })),
                        });
                        let save_to = file(&scope, "state");
                        let save_scope = scope.clone();
                        let save = Box::new(move |b: Vec<u8>| {
                            if let Some(path) = &save_to && !removed_here(&save_scope) {
                                write(path, &b);
                            }
                        });
                        match Driver::open(sealed.as_deref(), seed, &scope, &device_name(), &me, wire.clone(), p.clone(), Box::new(Events(s.clone())), save) {
                            Ok(d) => {
                                driver = Some(d);
                                people = Some(p);
                                store = Some(s);
                            }
                            Err(e) => {
                                status(&shared, trf!("Encrypted messages: {why}", why = e));
                                shared.lock().expect("ui state").dm_archive_failed = true;
                                unopened = Some((scope.clone(), me.clone()));
                                crate::wake();
                                continue;
                            }
                        }
                    }
                    let mut unlinked = false;
                    let imported = crate::seed_store::imported_keys().ok().and_then(|keys| keys.into_iter().find(|k| k.scope == scope)).map(|k| k.identity);
                    let mut ids = own_ids();
                    let last = keys_again.take();
                    let signer = match member_keys::publish_own(&wire, &seed, &scope, &me, imported, &mut ids, &device_name(), now_ms() / 1000).await {
                        Err(e) => {
                            status(&shared, trf!("Encrypted messages: {why}", why = e));
                            gryt_core::seed::local_identity(&seed, &scope).ok()
                        }
                        Ok(p) => {
                            save_own_ids(&ids);
                            keys_again = KeyWait::after(&p.result, &scope, &me, last.as_ref());
                            match &p.result {
                                // Another key is the account's here: a device that never registered waits to be linked (GRYT-1868).
                                Err(_) if p.unlinked => unlinked = !registered,
                                Err(e) => eprintln!("mls      keys not published: {e}"),
                                Ok(()) => {}
                            }
                            p.identity
                        }
                    };
                    if let (Some(identity), Ok(dm)) = (signer, gryt_core::seed::dm_key_pair(&seed, &scope)) {
                        shared.lock().expect("ui state").own_compare = Some((identity.public_jwk().thumbprint(), gryt_core::identity::b64url(&dm.public_key)));
                    }
                    shared.lock().expect("ui state").awaiting_link = unlinked;
                    crate::wake();
                    {
                        let mut pins = PEER_PINS.lock().expect("peer pins");
                        member_keys::evaluate(&mut pins, &scope, None, None, &members, Some(&me), now_ms());
                        save_pins(&pins);
                    }
                    crate::group_dm::settle(&shared);
                    if let Some(d) = driver.as_mut().filter(|_| !unlinked) {
                        d.note_held();
                        d.retry_unattributed();
                        let started = d.start().await;
                        if let Err(e) = &started {
                            eprintln!("mls      start: {e}");
                        }
                        let ok = started.is_ok();
                        let full = started.is_err_and(|e| e.error == "too_many_devices");
                        shared.lock().expect("ui state").state.dm_too_many_devices = full;
                        check_own_devices(d, &shared, &scope).await;
                        let host = shared.lock().expect("ui state").host.clone();
                        crate::pairing_run::note_device(&host, d.device_id());
                        if ok || full {
                            crate::handover_import::note(&host, d.device_id(), full, again.clone());
                        }
                        if let (Some(p), Some(s)) = (&people, &store) {
                            for (f, content) in std::mem::take(&mut waiting) {
                                waiting.extend(send(d, &p.me, s, &shared, f, content).await);
                            }
                            waiting.extend(resume(d, &p.me, own_name(&members, &p.me), s, &shared, &conversations, &*uploads).await);
                            sync_held(&store, &waiting);
                        }
                        if let Some(conversation_id) = open_dm(&shared) {
                            let _ = again.send(Job::Opened { conversation_id });
                        }
                    }
                    if let Some(s) = &store {
                        let s = s.lock().expect("archive");
                        let ids: Vec<String> = s.archive.conversations.keys().cloned().collect();
                        for id in ids {
                            s.show(&id);
                        }
                    }
                }
                Job::Members(list) => {
                    if let Some(p) = &people {
                        let mut pins = PEER_PINS.lock().expect("peer pins");
                        key_states = member_keys::evaluate(&mut pins, &p.scope, None, None, &list, Some(&p.me), now_ms());
                        save_pins(&pins);
                        drop(pins);
                        let_in::store().set_keys(&shared.lock().expect("ui state").host.clone(), &key_states);
                        shared.lock().expect("ui state").key_states = key_states.clone();
                        crate::group_dm::flush(&shared);
                        crate::group_dm::settle(&shared);
                    }
                    if let Some(d) = driver.as_mut() {
                        d.retry_unattributed();
                    }
                    let host = shared.lock().expect("ui state").host.clone();
                    ask_due(&wire, &again, &host, &list);
                    members = list;
                }
                Job::Conversations(list, full) => {
                    for c in list {
                        conversations.insert(c.conversation_id.clone(), c.members.iter().map(|m| m.server_user_id.clone()).collect());
                    }
                    if let Some(p) = &people {
                        *p.members.lock().expect("members") = conversations.clone();
                    }
                    if let Some(d) = driver.as_mut() {
                        d.retry_unattributed();
                    }
                    if full && !std::mem::replace(&mut listed, true) && let Some((scope, me)) = before_list.take() {
                        listed_now.store(true, std::sync::atomic::Ordering::SeqCst);
                        let _ = again.send(Job::Ready { scope, me });
                    }
                    if let (Some(d), Some(p), Some(s)) = (driver.as_mut(), &people, &store) {
                        waiting.extend(resume(d, &p.me, own_name(&members, &p.me), s, &shared, &conversations, &*uploads).await);
                        sync_held(&store, &waiting);
                    }
                    let (ready, waiting): (Vec<_>, Vec<_>) = held.drain(..).partition(|w| w.conversation_id.as_ref().is_some_and(|c| conversations.contains_key(c)));
                    held = waiting;
                    if let Some(d) = driver.as_mut() {
                        for w in ready {
                            if let Err(e) = d.handle_welcome(w).await {
                                eprintln!("mls      held welcome: {e}");
                            }
                        }
                    }
                }
                Job::Push(p) => {
                    let Some(d) = driver.as_mut() else { continue };
                    let v = p.data.first().cloned().unwrap_or_default();
                    let r = match p.name.as_str() {
                        "mls:message" => match LogEntry::read(&v, &p.binary) {
                            Some(e) => {
                                if let (true, Some(s)) = (e.kind == "application", &store) {
                                    s.lock().expect("archive").pushed.insert((e.conversation_id.clone(), e.seq));
                                }
                                d.handle_message(e).await.map_err(|e| e.to_string())
                            }
                            None => Ok(()),
                        },
                        "mls:welcome" => match WelcomeDelivery::read(&v, &p.binary) {
                            Some(w) if w.conversation_id.as_ref().is_some_and(|c| !conversations.contains_key(c)) => {
                                held.push(w);
                                let _ = session.send(Command::ListDirectMessages);
                                Ok(())
                            }
                            Some(w) => {
                                let joined = w.conversation_id.clone();
                                let r = d.handle_welcome(w).await.map_err(|e| e.to_string());
                                if let Some(conversation_id) = open_dm(&shared).filter(|c| Some(c) == joined.as_ref()) {
                                    let _ = again.send(Job::Opened { conversation_id });
                                }
                                r
                            }
                            None => Ok(()),
                        },
                        "dm:history:asked" => {
                            let s = |k: &str| v[k].as_str().unwrap_or_default().to_string();
                            let (conversation_id, from) = (s("conversationId"), s("from"));
                            let in_chat = conversations.get(&conversation_id).cloned().unwrap_or_default();
                            // Our copy goes out as a message from us, which would answer a request that's still waiting.
                            let waiting = crate::dm_feeds::store().requests().iter().any(|e| e.conversation.conversation_id == conversation_id);
                            let decision = key_states.get(&from).map(|k| &k.decision);
                            if let (Some(p), Some(st)) = (&people, &store)
                                && let Some(peer) = crate::history_asks::answer(&host, &conversation_id, &in_chat, &p.me, &from, decision, waiting, now_ms())
                            {
                                let entries = st.lock().expect("archive").archive.history(&conversation_id);
                                sharing.extend(gryt_core::history_ask::share(entries).into_iter().map(|b| (conversation_id.clone(), peer.clone(), b)));
                            }
                            Ok(())
                        }
                        "mls:devices:changed" => {
                            let who = v["serverUserId"].as_str().unwrap_or_default();
                            if people.as_ref().is_some_and(|p| p.me == who) {
                                shared.lock().expect("ui state").own_devices = None;
                                crate::wake();
                            }
                            let r = d.handle_devices_changed(who).await.map_err(|e| e.message);
                            if let Some(p) = people.as_ref().filter(|p| p.me == who) {
                                check_own_devices(d, &shared, &p.scope).await;
                            }
                            r
                        }
                        "mls:add:requested" => {
                            let s = |k: &str| v[k].as_str().unwrap_or_default().to_string();
                            d.handle_add_request(&s("conversationId"), &s("serverUserId"), &s("deviceId")).await.map_err(|e| e.message)
                        }
                        _ => Ok(()),
                    };
                    if let Err(e) = r {
                        eprintln!("mls      {}: {e}", p.name);
                    }
                }
                Job::OwnDevices | Job::RemoveOwnDevices(_) => {
                    let Some(d) = driver.as_mut() else {
                        shared.lock().expect("ui state").own_devices = Some(Err("not ready".into()));
                        crate::wake();
                        continue;
                    };
                    if let Job::RemoveOwnDevices(ids) = &job {
                        let mut failed = Vec::new();
                        for id in ids {
                            if let Err(e) = d.remove_own_device(id).await {
                                failed.push(e.message);
                            }
                        }
                        let (text, tone) = gryt_core::own_devices::removed_text(ids.len(), &failed);
                        let tone = if tone { crate::toasts::Tone::Good } else { crate::toasts::Tone::Bad };
                        let mut st = shared.lock().expect("ui state");
                        crate::toasts::push(&mut st, crate::toasts::line("own-device", text, tone, crate::now_ms()));
                    }
                    let listed = d.own_devices().await.map_err(|e| e.message);
                    shared.lock().expect("ui state").own_devices = Some(listed);
                    crate::wake();
                }
                Job::RetryArchive | Job::ClearArchive if store.is_none() && unopened.is_some() => {
                    let (scope, me) = unopened.take().expect("checked");
                    if matches!(job, Job::ClearArchive) {
                        for kind in ["archive", "state"] {
                            if let Some(p) = file(&scope, kind) {
                                let _ = std::fs::remove_file(p);
                            }
                        }
                    }
                    {
                        let mut st = shared.lock().expect("ui state");
                        st.dm_archive_failed = false;
                        if st.status.starts_with("Encrypted messages:") {
                            st.status = "joined".into();
                        }
                    }
                    if let Some(tx) = shared.lock().expect("ui state").mls.clone() {
                        let _ = tx.send(Job::Ready { scope, me });
                    }
                }
                Job::RetryArchive | Job::ClearArchive => {
                    let Some(s) = &store else { continue };
                    let mut s = s.lock().expect("archive");
                    if matches!(job, Job::ClearArchive) {
                        if let Some(p) = file(&s.scope, "archive") {
                            let _ = std::fs::remove_file(p);
                        }
                    }
                    let (archive, failed) = open_archive(&s.seed, &s.scope);
                    (s.archive, s.failed) = (archive, failed);
                    if !failed {
                        for (c, sender, device, content, at) in std::mem::take(&mut s.unsaved) {
                            s.archive.apply(&c, &sender, device.as_deref(), content, at);
                        }
                        s.save();
                    }
                    s.shared.lock().expect("ui state").dm_archive_failed = failed;
                    let ids: Vec<String> = s.archive.conversations.keys().cloned().collect();
                    for id in ids {
                        s.show(&id);
                    }
                    crate::wake();
                }
                Job::Ids { conversation_id, done } => {
                    let ids = store.as_ref().map(|s| s.lock().expect("archive").archive.messages(&conversation_id).iter().map(|m| m.message_id.clone()).collect()).unwrap_or_default();
                    let _ = done.send(ids);
                }
                Job::Import { conversation_id, content, attachment_ids, done } => {
                    let (Some(d), Some(p), Some(s)) = (driver.as_mut(), &people, &store) else {
                        let _ = done.send(Err(tr("Encrypted messages aren't ready on this server yet.").into()));
                        continue;
                    };
                    let peer = conversations.get(&conversation_id).and_then(|m| m.iter().find(|u| **u != p.me).cloned());
                    let (Some(peer), false) = (peer, s.lock().expect("archive").failed) else {
                        let _ = done.send(Err(tr("This conversation isn't ready to send to.").into()));
                        continue;
                    };
                    let mut f = Flight::for_content(&conversation_id, &peer, &content, None, &attachment_ids);
                    let sent = match d.fly(&mut f).await {
                        Ok(_) => {
                            let mut s = s.lock().expect("archive");
                            s.apply(&conversation_id, &p.me, Some(d.device_id()), content, now_ms());
                            s.show(&conversation_id);
                            Ok(())
                        }
                        Err(e) => Err(gryt_core::mls_notice::import_failure(e.code)),
                    };
                    let _ = done.send(sent);
                }
                Job::SendHistory { conversation_id, content, done } => {
                    let (Some(d), Some(p)) = (driver.as_mut(), &people) else {
                        let _ = done.send(Err("not ready".into()));
                        continue;
                    };
                    let Some(peer) = conversations.get(&conversation_id).and_then(|m| m.iter().find(|u| **u != p.me).cloned()) else {
                        let _ = done.send(Err("no peer".into()));
                        continue;
                    };
                    let _ = done.send(d.send(&conversation_id, &peer, &dm_archive::encode(&content), &[]).await.map(drop).map_err(|e| e.message));
                }
                Job::Keep { conversation_id, entries, done } => {
                    let (Some(p), Some(s)) = (&people, &store) else {
                        let _ = done.send(Err("not ready".into()));
                        continue;
                    };
                    let mut s = s.lock().expect("archive");
                    if s.failed {
                        let _ = done.send(Err("archive unreadable".into()));
                        continue;
                    }
                    for e in entries {
                        let reactions = e.reactions.into_iter().map(|(src, users)| dm_archive::Reaction { src, amount: users.len(), users }).collect();
                        let m = dm_archive::Archived { message_id: e.id, sent_at: e.sent_at, sender_id: p.me.clone(), sender_device_id: None, text: e.text, reply_to: e.reply_to, attachments: None, reactions, edited_at: None, shared_by: Some(p.me.clone()), imported_from: None };
                        s.archive.adopt(&conversation_id, m);
                    }
                    s.save();
                    s.show(&conversation_id);
                    let _ = done.send(Ok(()));
                }
                Job::PeerSpoke { conversation_id, peer, done } => {
                    let spoke = store.as_ref().is_some_and(|s| {
                        s.lock().expect("archive").archive.messages(&conversation_id).iter().any(|m| m.sender_id == peer && m.shared_by.is_none() && m.imported_from.is_none())
                    });
                    let _ = done.send(spoke);
                }
                Job::AskOwn { conversation_id } => {
                    asked_own.remove(&conversation_id);
                    tried_own.remove(&conversation_id);
                    let _ = again.send(Job::Opened { conversation_id });
                }
                Job::Forget { conversation_id } => if let Some(s) = &store {
                    let mut st = s.lock().expect("archive");
                    st.archive.conversations.remove(&conversation_id);
                    let gone = |c: &str, m: &Content, local: &BTreeMap<String, String>| c == conversation_id && { forget_recordings(local, m); true };
                    st.unjoined.retain(|(f, m)| !gone(&f.conversation_id, m, f.local()));
                    st.resume.retain(|(c, m, _, _, local)| !gone(c, m, local));
                    st.save();
                    drop(st);
                    waiting.retain(|(f, m)| !gone(&f.conversation_id, m, f.local()));
                    sync_held(&store, &waiting);
                },
                Job::Opened { conversation_id } => {
                    let (mls, host) = { let st = shared.lock().expect("ui state"); (st.mls_capable, st.host.clone()) };
                    let listed = crate::dm_feeds::store().for_host(&host).into_iter().find(|c| c.conversation_id == conversation_id);
                    let mut on_mls = false;
                    if let (Some(d), Some(p)) = (driver.as_mut(), &people)
                        && let Some(peer) = listed.as_ref().filter(|c| !c.is_group()).and_then(|_| conversations.get(&conversation_id)?.iter().find(|u| **u != p.me))
                        && let Ok(mode) = d.mode_for(&conversation_id, peer, mls).await
                    {
                        on_mls = matches!(mode, SealingMode::Mls);
                        let mut st = shared.lock().expect("ui state");
                        let sealed_v1 = matches!(mode, SealingMode::SealedV1(_));
                        if crate::group_dm::set_sealed_v1(&st.host, &conversation_id, sealed_v1) {
                            st.revision += 1;
                            if sealed_v1 {
                                let _ = session.send(Command::FetchHistory { conversation_id: conversation_id.clone(), limit: crate::PAGE });
                            }
                            crate::wake();
                        }
                    }
                    let empty = store.as_ref().is_some_and(|s| s.lock().expect("archive").archive.messages(&conversation_id).is_empty());
                    let unreadable = shared.lock().expect("ui state").dm_problems.get(&conversation_id).is_some_and(|p| p.undecryptable > 0);
                    let older = listed.is_some_and(|c| c.last_message_at.is_some());
                    let just_tried = tried_own.get(&conversation_id).is_some_and(|t| t.elapsed() < ASK_OWN_GAP);
                    if let Some(d) = driver.as_mut().filter(|_| on_mls && ((empty && older) || unreadable) && !just_tried && asked_own.get(&conversation_id).is_none_or(|n| *n < ASK_OWN_TIMES)) {
                        tried_own.insert(conversation_id.clone(), std::time::Instant::now());
                        if !shared.lock().expect("ui state").dm_copy.contains_key(&conversation_id) {
                            set_copy(&shared, &conversation_id, Some(Copy::Asking));
                        }
                        // A copy sent before this device is in the group can't be opened here.
                        let delivered = d.join_if_outside(&conversation_id).await
                            && match wire.call("dm:history:ask", json!({ "conversationId": conversation_id, "own": true }), vec![]).await {
                                Ok(_) => true,
                                Err(e) => {
                                    // No error code means none of our other devices is online.
                                    let why = if e.error.is_empty() { "none of our other devices is online".to_string() } else { e.to_string() };
                                    eprintln!("mls      no copy of {conversation_id} yet: {why}");
                                    false
                                }
                            };
                        if delivered {
                            eprintln!("mls      asked our other devices for {conversation_id}");
                            *asked_own.entry(conversation_id.clone()).or_default() += 1;
                        }
                        set_copy(&shared, &conversation_id, Some(if delivered { Copy::Asking } else { Copy::Missing }));
                        let (shared, again) = (shared.clone(), again.clone());
                        tokio::spawn(async move {
                            tokio::time::sleep(ASK_OWN_AGAIN).await;
                            let copy = || shared.lock().expect("ui state").dm_copy.get(&conversation_id).copied();
                            if delivered && copy() == Some(Copy::Asking) {
                                set_copy(&shared, &conversation_id, Some(Copy::Missing));
                                tokio::time::sleep(ASK_OWN_AGAIN).await;
                            }
                            if copy() == Some(Copy::Missing) && open_dm(&shared).as_ref() == Some(&conversation_id) {
                                let _ = again.send(Job::Opened { conversation_id });
                            }
                        });
                    }
                }
                Job::AskCopy { conversation_id, name } => {
                    let peer = people.as_ref().and_then(|p| conversations.get(&conversation_id).and_then(|m| m.iter().find(|u| **u != p.me).cloned()));
                    let Some(peer) = peer else { continue };
                    let host = shared.lock().expect("ui state").host.clone();
                    let asked = wire.call("dm:history:ask", json!({ "conversationId": conversation_id }), vec![]).await;
                    crate::history_asks::asked_by_hand(&host, &conversation_id, &peer, asked.is_ok(), now_ms());
                    let (text, tone) = match asked {
                        Ok(_) => (gryt_core::mls_notice::asked_text(&name), crate::toasts::Tone::Good),
                        Err(e) => (trf!("Couldn't ask: {why}", why = e.message), crate::toasts::Tone::Bad),
                    };
                    send_toast(&shared, Some((&text, tone)));
                }
                Job::Joined { conversation_id } => {
                    let have = store.as_ref().is_some_and(|s| !s.lock().expect("archive").archive.messages(&conversation_id).is_empty());
                    let peer = people.as_ref().and_then(|p| conversations.get(&conversation_id)?.iter().find(|u| **u != p.me).cloned());
                    if let Some(peer) = peer.filter(|_| have) {
                        let host = shared.lock().expect("ui state").host.clone();
                        crate::history_asks::want(&host, &conversation_id, &peer, now_ms());
                        ask_due(&wire, &again, &host, &members);
                    }
                }
                Job::Asked { conversation_id, heard } => {
                    let host = shared.lock().expect("ui state").host.clone();
                    crate::history_asks::sent(&host, &conversation_id, heard, now_ms());
                }
                Job::ShareHistory { conversation_id, to, name } => {
                    let (Some(d), Some(s)) = (driver.as_mut(), &store) else { continue };
                    let sent = share_history(d, s, &conversation_id, &to).await;
                    send_toast(&shared, Some((&gryt_core::mls_notice::sent_copy_text(&name, sent), crate::toasts::Tone::Good)));
                }
                Job::MarkCompared { peer, name, thumbprint, dm_public_key } => {
                    let Some(p) = &people else { continue };
                    let decision = key_states.get(&peer).map(|k| k.decision.clone());
                    let mut pins = PEER_PINS.lock().expect("peer pins");
                    let (changed, marked) = gryt_core::peer_pins::codes_match(&mut pins, &p.scope, &peer, decision.as_ref(), (&thumbprint, &dm_public_key), now_ms());
                    key_states = member_keys::evaluate(&mut pins, &p.scope, None, None, &members, Some(&p.me), now_ms());
                    save_pins(&pins);
                    drop(pins);
                    if let Some(d) = driver.as_mut() {
                        d.retry_unattributed();
                    }
                    let mut st = shared.lock().expect("ui state");
                    st.key_states = key_states.clone();
                    let text = gryt_core::peer_pins::codes_match_text(&name, (changed, marked));
                    let tone = if changed || marked { crate::toasts::Tone::Good } else { crate::toasts::Tone::Bad };
                    crate::toasts::push(&mut st, crate::toasts::line("compare", text, tone, crate::now_ms()));
                    match (changed, st.compare.as_mut()) {
                        (true, Some(c)) => c.offer = true,
                        (false, _) if marked => st.compare = None,
                        _ => {}
                    }
                    drop(st);
                    crate::wake();
                }
                Job::Imported { conversation_id, sender, id, entries, at } => {
                    let Some(s) = &store else { continue };
                    let mut s = s.lock().expect("archive");
                    s.apply(&conversation_id, &sender, None, Content::Import { id, entries }, at);
                    s.show(&conversation_id);
                }
                Job::Diagnose { conversation_id, path } => {
                    let report = match driver.as_mut() {
                        Some(d) => d.diagnose(&conversation_id).await,
                        None => json!(null),
                    };
                    let _ = std::fs::write(&path, serde_json::to_vec_pretty(&report).unwrap_or_default());
                    eprintln!("mls      diagnose {conversation_id} -> {path}");
                }
                Job::HistoryRecords { done } => {
                    let records = match (&store, &people) {
                        (Some(s), Some(p)) => {
                            let s = s.lock().expect("archive");
                            s.archive.conversations.iter().flat_map(|(c, ms)| ms.iter().map(|m| gryt_core::pairing_history::to_record(&p.scope, c, m))).collect()
                        }
                        _ => Vec::new(),
                    };
                    let _ = done.send(records);
                }
                Job::HistoryPut { records, done } => {
                    let r = match &store {
                        Some(s) => {
                            let mut s = s.lock().expect("archive");
                            if s.failed {
                                Err(tr("This device's message archive isn't open.").to_string())
                            } else {
                                for r in &records {
                                    if let Some(m) = gryt_core::pairing_history::from_record(r) {
                                        s.archive.adopt_missing(&r.conversation_id, m);
                                    }
                                }
                                s.save();
                                let_in::store().wrote_all(&s.shared.lock().expect("ui state").host.clone(), &s.archive);
                                let touched: std::collections::BTreeSet<&str> = records.iter().map(|r| r.conversation_id.as_str()).collect();
                                for c in touched {
                                    s.show(c);
                                }
                                Ok(())
                            }
                        }
                        None => Err("not_ready".to_string()),
                    };
                    let _ = done.send(r);
                }
                Job::CheckOwnDevices => {
                    if let (Some(d), Some(p)) = (driver.as_mut(), &people) {
                        check_own_devices(d, &shared, &p.scope.clone()).await;
                    }
                }
                Job::GroupPositions { done } => {
                    let _ = done.send(driver.as_mut().map(|d| d.group_positions()).unwrap_or_default());
                }
                Job::AddOwnDevice { device_id, order, progress, done } => {
                    let r = match (driver.as_mut(), &people) {
                        (Some(d), Some(p)) => {
                            crate::linked_devices::expect(&p.scope, &device_id);
                            d.add_own_device(&device_id, &order, progress).await.map_err(|e| e.code)
                        }
                        _ => Err("not_ready"),
                    };
                    let _ = done.send(r);
                }
                Job::RequestAdd { conversation_id } => {
                    if let Some(d) = driver.as_mut() && let Err(e) = d.request_add(&conversation_id).await {
                        send_toast(&shared, Some((&trf!("Couldn't ask to be added: {why}", why = e.message), crate::toasts::Tone::Bad)));
                    }
                }
                Job::Discard { conversation_id, id } => {
                    if let Some(s) = &store {
                        s.lock().expect("archive").take_failed(&conversation_id, &id);
                    }
                }
                Job::Send { conversation_id, content, attachment_ids, local } => {
                    let (Some(d), Some(p), Some(s)) = (driver.as_mut(), &people, &store) else {
                        forget_recordings(&local, &content);
                        status(&shared, tr("Encrypted messages aren't ready on this server yet.").into());
                        continue;
                    };
                    if s.lock().expect("archive").failed {
                        forget_recordings(&local, &content);
                        send_toast(&shared, Some((tr("Not sent. Your local history won't open, so nothing is sent until it does."), crate::toasts::Tone::Bad)));
                        continue;
                    }
                    if s.lock().expect("archive").take_back(&mut waiting, &conversation_id, &content) {
                        sync_held(&store, &waiting);
                        continue;
                    }
                    let Some(peer) = conversations.get(&conversation_id).and_then(|m| m.iter().find(|u| **u != p.me).cloned()) else {
                        forget_recordings(&local, &content);
                        status(&shared, tr("Couldn't tell who this conversation is with.").into());
                        continue;
                    };
                    let_in::store().wrote(&shared.lock().expect("ui state").host.clone(), &conversation_id);
                    let f = Flight::for_content(&conversation_id, &peer, &content, own_name(&members, &p.me), &attachment_ids).with_local(local);
                    let held = s.lock().expect("archive").take_held(&conversation_id);
                    waiting.extend(send_held(d, &p.me, s, &shared, held, &*uploads).await);
                    waiting.extend(send(d, &p.me, s, &shared, f, content).await);
                    sync_held(&store, &waiting);
                }
            }
        }
    });
    (jobs, pushes)
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use std::sync::{Arc, Mutex};

    #[test]
    fn files_of_one_scope_written_together_keep_their_own_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let writers: Vec<_> = (0..8)
            .map(|i| {
                let path = dir.path().join(format!("scope.{}", ["state", "archive", "seen", "pins"][i % 4]));
                std::thread::spawn(move || (0..50).for_each(|_| super::write(&path, path.extension().unwrap().as_encoded_bytes())))
            })
            .collect();
        writers.into_iter().for_each(|w| w.join().unwrap());
        for kind in ["state", "archive", "seen", "pins"] {
            assert_eq!(std::fs::read(dir.path().join(format!("scope.{kind}"))).unwrap(), kind.as_bytes());
        }
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 4, "no temp file is left behind");
    }

    #[test]
    fn a_restore_clears_every_removed_marker_and_nothing_else() {
        let base = crate::local_store::config_base().unwrap();
        let mls = base.join("gryt-rs").join("mls");
        std::fs::create_dir_all(&mls).unwrap();
        for f in ["srv_a.removed", "srv_b.removed", "srv_a.state", "srv_a.archive"] {
            std::fs::write(mls.join(f), b"x").unwrap();
        }
        super::clear_removed_everywhere();
        let mut left: Vec<String> = std::fs::read_dir(&mls).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(left, ["srv_a.archive", "srv_a.state"]);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn a_new_seed_forgets_this_computers_mls_state_on_the_next_start() {
        let base = crate::local_store::config_base().unwrap();
        let mls = base.join("gryt-rs").join("mls");
        std::fs::create_dir_all(&mls).unwrap();
        let (old, new) = (gryt_core::seed::generate_seed(), gryt_core::seed::generate_seed());
        crate::seed_store::replace(&old).unwrap();
        let files = ["srv_a.state", "srv_a.archive", "srv_a.seen", "srv_a.removed", "srv_b.state", "linked.archive"];
        for f in &files[..5] {
            std::fs::write(mls.join(f), b"sealed by the old seed").unwrap();
        }
        let left = || std::fs::read_dir(&mls).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).filter(|f| files.contains(&f.as_str())).count();

        super::new_seed(&new, ["linked".to_string()]).unwrap();
        std::fs::write(mls.join("linked.archive"), b"saved by this run, still on the old seed").unwrap();
        assert_eq!(gryt_session::storage::Storage::seed(&crate::seed_store::Store).unwrap(), Some(new));
        assert_eq!(crate::seed_store::seed().unwrap(), new, "signing in after a link uses the linked seed");
        assert_eq!(left(), 6, "nothing goes while this run still holds the old seed");
        super::finish_reset();
        assert_eq!(left(), 0);
        assert!(!mls.join("reset-pending").exists());
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn a_removed_device_forgets_its_history_asks() {
        let shared = std::sync::Arc::new(std::sync::Mutex::new(crate::Shared::default()));
        shared.lock().unwrap().host = "wipe.test".into();
        let mut s = super::Store { archive: Default::default(), held: vec![], failed_sends: vec![], resume: vec![], unjoined: vec![], joined: vec![], unsaved: vec![], pushed: Default::default(), failed: false, seed: [0; 32], scope: "w".into(), shared };
        crate::history_asks::want("wipe.test", "dm_1", "friend", 0);
        assert!(crate::history_asks::next_due("wipe.test").is_some());
        s.wipe();
        assert_eq!(crate::history_asks::next_due("wipe.test"), None);
    }

    #[test]
    fn only_a_friends_copy_is_marked_as_shared() {
        let shared = std::sync::Arc::new(std::sync::Mutex::new(crate::Shared::default()));
        let mut st = shared.lock().unwrap();
        (st.host, st.me) = ("marks.test".into(), "me".into());
        drop(st);
        let mut s = super::Store { archive: Default::default(), held: vec![], failed_sends: vec![], resume: vec![], unjoined: vec![], joined: vec![], unsaved: vec![], pushed: Default::default(), failed: false, seed: [0; 32], scope: "m".into(), shared: shared.clone() };
        let line = |id: &str, at: i64, by: &str| gryt_core::dm_archive::Archived { message_id: id.into(), sent_at: at, sender_id: by.into(), sender_device_id: None, text: id.into(), reply_to: None, attachments: None, reactions: Default::default(), edited_at: None, shared_by: Some(by.into()), imported_from: None };
        s.archive.adopt("dm_1", line("friends", 1, "friend"));
        s.archive.adopt("dm_1", line("mine", 2, "me"));
        s.show("dm_1");
        let marks: Vec<_> = shared.lock().unwrap().dm_messages["dm_1"].iter().map(|m| m.shared_by.clone()).collect();
        assert_eq!(marks, [Some("them".into()), None]);
        let preview = gryt_session::dm_feeds::store().preview(&gryt_core::dm_rows::preview_key("marks.test", "dm_1")).unwrap();
        assert!(!preview.contains("shared by"), "{preview}");
    }

    #[test]
    fn a_send_that_gave_up_says_why_and_gives_its_text_back() {
        let shared = std::sync::Arc::new(std::sync::Mutex::new(crate::Shared::default()));
        let mut s = super::Store { archive: Default::default(), held: vec![], failed_sends: vec![], resume: vec![], unjoined: vec![], joined: vec![], unsaved: vec![], pushed: Default::default(), failed: false, seed: [0; 32], scope: "t".into(), shared: shared.clone() };
        let c = super::message("hei".into(), None);
        let id = c.id().to_string();
        s.fail("dm_1", c.clone(), "offline");
        let rows = || shared.lock().unwrap().dm_messages.get("dm_1").map(|r| r.iter().map(|m| (m.message_id.clone(), m.failed, m.failure.clone())).collect::<Vec<_>>()).unwrap_or_default();
        let why = "Not sent. The server didn't answer in time. It's back in the message box. Press Send to try again.";
        assert_eq!(rows(), [(id.clone(), true, Some(why.into()))]);
        assert!(matches!(&shared.lock().unwrap().returned_uploads[..], [d] if d.dm && d.conversation_id == "dm_1" && d.text == "hei"));
        assert!(s.take_failed("dm_1", "other").is_none());
        assert_eq!(s.take_failed("dm_1", &id), Some(c));
        assert!(rows().is_empty());
        s.fail("dm_1", super::Content::Delete { id }, "offline");
        assert!(s.failed_sends.is_empty(), "only a message stays");
    }

    const C1: &str = "dm_fd60a157a464884446eb4fbb84592e65";

    #[derive(Default)]
    struct Lobby {
        device: String,
        key_packages: Vec<Vec<u8>>,
        welcome: Option<(serde_json::Value, Vec<u8>)>,
        acked: bool,
        offline: bool,
        open: Option<Box<dyn FnMut(&[u8]) -> Option<Vec<u8>> + Send>>,
        heard: Vec<(super::Content, Vec<String>)>,
        sent: Vec<String>,
    }

    fn friend_seed() -> [u8; 32] {
        std::array::from_fn(|i| i as u8 * 3 + 7)
    }

    fn lobby_wire(lobby: Arc<Mutex<Lobby>>) -> super::Wire {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<gryt_core::transport::Request>();
        tokio::spawn(async move {
            while let Some(r) = rx.recv().await {
                let mut l = lobby.lock().unwrap();
                let refused = |error: &str| json!({ "ok": false, "error": error, "message": "No." });
                let (body, binary) = match r.name.as_str() {
                    "mls:keypackages:publish" => {
                        l.device = r.payload["deviceId"].as_str().unwrap_or_default().into();
                        l.key_packages.extend(r.attachments);
                        (json!({ "ok": true }), vec![])
                    }
                    "mls:sync" => {
                        let full = !l.key_packages.is_empty();
                        let counts = json!({ "unclaimed": if full { 2 } else { 0 }, "target": 2, "lastResort": full });
                        let (welcomes, binary) = l.welcome.clone().map_or((vec![], vec![]), |(w, b)| (vec![w], vec![b]));
                        (json!({ "ok": true, "registered": full, "keyPackages": counts, "welcomes": welcomes }), binary)
                    }
                    "mls:group:create" => (refused("group_exists"), vec![]),
                    "mls:groupinfo:get" => (refused("no_group_info"), vec![]),
                    "mls:devices" => (json!({ "ok": true, "devices": [] }), vec![]),
                    "mls:log:fetch" => (json!({ "ok": true, "entries": [] }), vec![]),
                    "mls:welcome:ack" => {
                        l.acked = true;
                        (json!({ "ok": true }), vec![])
                    }
                    "mls:send" if l.offline => (refused("offline"), vec![]),
                    "mls:send" => {
                        l.sent.push(r.payload["conversationId"].as_str().unwrap_or_default().into());
                        let files = r.payload["attachmentIds"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).collect();
                        let plain = r.attachments.first().and_then(|m| l.open.as_mut().and_then(|open| open(m)));
                        if let Some(gryt_core::dm_archive::Read::Content(c)) = plain.map(|p| gryt_core::dm_archive::read(&p)) {
                            l.heard.push((c, files));
                        }
                        (json!({ "ok": true, "seq": 1 }), vec![])
                    }
                    _ => (json!({ "ok": true }), vec![]),
                };
                drop(l);
                let _ = r.reply.send(gryt_core::transport::Reply { data: vec![body], binary });
            }
        });
        super::Wire::new(tx)
    }

    fn friend_adds(lobby: &Mutex<Lobby>, scope: &str) -> (serde_json::Value, Vec<u8>) {
        let now = (super::now_ms() / 1000) as u64;
        let friend = gryt_core::mls::Mls::new(gryt_core::mls::MlsDevice::create(&friend_seed(), scope, "friend", now).unwrap(), scope, |_| true);
        let mut group = friend.create_group(None).unwrap();
        let mut l = lobby.lock().unwrap();
        let data = friend.add(&mut group, &l.key_packages[..1], now).unwrap().welcome.unwrap();
        friend.merge(&mut group).unwrap();
        let group_id: String = group.group_id().as_slice().iter().map(|b| format!("{b:02x}")).collect();
        let w = json!({ "welcomeId": "w1", "conversationId": C1, "groupId": group_id, "deviceId": l.device, "data": gryt_core::socketio::placeholder(0) });
        l.welcome = Some((w.clone(), data.clone()));
        l.open = Some(Box::new(move |m| match friend.process(&mut group, m) {
            Ok(gryt_core::mls::Processed::Application(plain, _)) => Some(plain),
            _ => None,
        }));
        (w, data)
    }

    fn open_lobby(seed: [u8; 32], scope: &str, lobby: Arc<Mutex<Lobby>>, shared: Arc<Mutex<crate::Shared>>) -> (super::UnboundedSender<super::Job>, super::UnboundedSender<super::Push>, tokio::sync::mpsc::UnboundedReceiver<super::Command>) {
        let uploads = Arc::new(super::Served(shared.clone()));
        open_lobby_with(seed, scope, lobby, shared, uploads)
    }

    fn open_lobby_with(seed: [u8; 32], scope: &str, lobby: Arc<Mutex<Lobby>>, shared: Arc<Mutex<crate::Shared>>, uploads: Arc<dyn super::Uploads>) -> (super::UnboundedSender<super::Job>, super::UnboundedSender<super::Push>, tokio::sync::mpsc::UnboundedReceiver<super::Command>) {
        let friend = gryt_core::identity::b64url(&gryt_core::person_key::derive(&friend_seed(), scope).unwrap().public_key);
        let pin = json!({ "thumbprint": "t", "dmPublicKey": "k", "personPublicKey": friend, "lastSeenAt": 0 });
        super::PEER_PINS.lock().unwrap().insert(format!("{scope} them"), serde_json::from_value(pin).unwrap());
        let (session, commands) = tokio::sync::mpsc::unbounded_channel();
        let (jobs, pushes) = super::start_with(seed, lobby_wire(lobby), shared, session, uploads);
        let c1 = serde_json::from_value(json!({ "conversation_id": C1, "members": [{ "server_user_id": "me", "nickname": "Me" }, { "server_user_id": "them", "nickname": "Them" }] })).unwrap();
        jobs.send(super::Job::Conversations(vec![c1], true)).unwrap();
        jobs.send(super::Job::Ready { scope: scope.into(), me: "me".into() }).unwrap();
        (jobs, pushes, commands)
    }

    async fn eventually(what: &str, mut check: impl FnMut() -> bool) {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(40);
        while !check() {
            assert!(std::time::Instant::now() < until, "{what}");
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
    }

    fn waiting(shared: &Mutex<crate::Shared>, id: &str) -> bool {
        let st = shared.lock().unwrap();
        let rows = st.dm_messages.get(C1).map(Vec::as_slice).unwrap_or_default();
        assert!(!rows.iter().any(|m| m.message_id == id && m.failed), "failed");
        rows.iter().any(|m| m.message_id == id && m.waiting)
    }

    fn runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap()
    }

    #[test]
    fn a_message_waiting_to_be_let_in_goes_once_the_welcome_comes() {
        let (seed, scope, lobby) = (std::array::from_fn(|i| i as u8 + 91), "srv:desk-letin", Arc::new(Mutex::new(Lobby::default())));
        let shared = Arc::new(Mutex::new(crate::Shared::default()));
        runtime().block_on(async {
            let (jobs, pushes, _commands) = open_lobby(seed, scope, lobby.clone(), shared.clone());
            let c = super::message("hei".into(), None);
            let id = c.id().to_string();
            jobs.send(super::Job::Send { conversation_id: C1.into(), content: c, attachment_ids: vec![], local: super::BTreeMap::new() }).unwrap();
            eventually("waiting", || waiting(&shared, &id)).await;
            let (w, data) = friend_adds(&lobby, scope);
            pushes.send(super::Push { name: "mls:welcome".into(), data: vec![w], binary: vec![data] }).unwrap();
            eventually("sent", || lobby.lock().unwrap().sent == [C1]).await;
        });
    }

    #[test]
    fn a_message_waiting_to_be_let_in_is_kept_over_a_restart_and_goes_once_let_in() {
        let (seed, scope, lobby) = (std::array::from_fn(|i| i as u8 + 95), "srv:desk-kept", Arc::new(Mutex::new(Lobby::default())));
        let shared = Arc::new(Mutex::new(crate::Shared::default()));
        let c = super::message("hei".into(), None);
        let id = c.id().to_string();
        runtime().block_on(async {
            let (jobs, _pushes, _commands) = open_lobby(seed, scope, lobby.clone(), shared.clone());
            jobs.send(super::Job::Send { conversation_id: C1.into(), content: c, attachment_ids: vec![], local: super::BTreeMap::new() }).unwrap();
            eventually("waiting", || waiting(&shared, &id)).await;
        });
        let outbox: Vec<String> = super::open_archive(&seed, scope).0.outbox.into_iter().map(|o| o.id).collect();
        assert_eq!(outbox, [id]);
        friend_adds(&lobby, scope);
        runtime().block_on(async {
            let _running = open_lobby(seed, scope, lobby.clone(), Arc::new(Mutex::new(crate::Shared::default())));
            eventually("sent", || lobby.lock().unwrap().sent == [C1]).await;
        });
    }

    #[test]
    fn a_held_message_goes_before_a_later_one() {
        let (seed, scope, lobby) = (std::array::from_fn(|i| i as u8 + 131), "srv:desk-order", Arc::new(Mutex::new(Lobby::default())));
        let shared = Arc::new(Mutex::new(crate::Shared::default()));
        let (first, second) = (super::message("one".into(), None), super::message("two".into(), None));
        let ids = [first.id().to_string(), second.id().to_string()];
        runtime().block_on(async {
            let (jobs, _pushes, _commands) = open_lobby(seed, scope, lobby.clone(), shared.clone());
            jobs.send(super::Job::Send { conversation_id: C1.into(), content: first, attachment_ids: vec![], local: super::BTreeMap::new() }).unwrap();
            eventually("waiting", || waiting(&shared, &ids[0])).await;
            friend_adds(&lobby, scope);
            jobs.send(super::Job::Send { conversation_id: C1.into(), content: second, attachment_ids: vec![], local: super::BTreeMap::new() }).unwrap();
            eventually("sent", || lobby.lock().unwrap().sent.len() == 2).await;
        });
        let sent: Vec<String> = super::open_archive(&seed, scope).0.messages(C1).iter().map(|m| m.message_id.clone()).collect();
        assert_eq!(sent, ids);
    }

    #[test]
    fn held_messages_after_a_restart_wait_for_one_welcome_between_them() {
        let (seed, scope, lobby) = (std::array::from_fn(|i| i as u8 + 135), "srv:desk-stall", Arc::new(Mutex::new(Lobby::default())));
        let shared = Arc::new(Mutex::new(crate::Shared::default()));
        let ids = ["m1", "m2", "m3"];
        let mut archive = super::Archive::default();
        archive.outbox = ids.map(|id| super::dm_archive::Outboxed { conversation_id: C1.into(), id: id.into(), text: "hei".into(), at: 1, ..Default::default() }).to_vec();
        let path = super::file(scope, "archive").unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        super::write(&path, &archive.seal(&seed, scope));
        let started = std::time::Instant::now();
        runtime().block_on(async {
            let (jobs, _pushes, _commands) = open_lobby(seed, scope, lobby.clone(), shared.clone());
            jobs.send(super::Job::Send { conversation_id: C1.into(), content: super::Content::Delete { id: "m3".into() }, attachment_ids: vec![], local: super::BTreeMap::new() }).unwrap();
            eventually("the next job", || super::open_archive(&seed, scope).0.outbox.len() == 2).await;
        });
        assert!(started.elapsed() < std::time::Duration::from_secs(20), "{:?}", started.elapsed());
        assert!(lobby.lock().unwrap().sent.is_empty());
    }

    #[test]
    fn deleting_a_held_message_takes_it_back_and_sends_nothing() {
        let (seed, scope, lobby) = (std::array::from_fn(|i| i as u8 + 139), "srv:desk-unsend", Arc::new(Mutex::new(Lobby::default())));
        let shared = Arc::new(Mutex::new(crate::Shared::default()));
        let c = super::message("oops".into(), None);
        let id = c.id().to_string();
        runtime().block_on(async {
            let (jobs, pushes, _commands) = open_lobby(seed, scope, lobby.clone(), shared.clone());
            jobs.send(super::Job::Send { conversation_id: C1.into(), content: c, attachment_ids: vec![], local: super::BTreeMap::new() }).unwrap();
            eventually("waiting", || waiting(&shared, &id)).await;
            jobs.send(super::Job::Send { conversation_id: C1.into(), content: super::Content::Delete { id: id.clone() }, attachment_ids: vec![], local: super::BTreeMap::new() }).unwrap();
            eventually("taken back", || super::open_archive(&seed, scope).0.outbox.is_empty()).await;
            let (w, data) = friend_adds(&lobby, scope);
            pushes.send(super::Push { name: "mls:welcome".into(), data: vec![w], binary: vec![data] }).unwrap();
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        });
        assert!(lobby.lock().unwrap().sent.is_empty());
        assert!(!waiting(&shared, &id));
    }

    fn a_file(id: &str) -> serde_json::Map<String, serde_json::Value> {
        let key = json!({ "id": "a1", "key": gryt_core::pairing_relay::b64(&[1; 32]), "iv": gryt_core::pairing_relay::b64(&[2; 12]), "mime": "image/png" });
        serde_json::Map::from_iter([(id.to_string(), key)])
    }

    #[test]
    fn every_kind_of_send_held_offline_is_kept_over_a_restart_and_sent_whole() {
        let (seed, scope, lobby) = (std::array::from_fn(|i| i as u8 + 99), "srv:desk-kinds", Arc::new(Mutex::new(Lobby::default())));
        let sends = [
            (super::Content::Message { id: "m3".into(), text: "look".into(), reply_to: None, attachments: Some(a_file("outbox-f1")) }, vec!["outbox-f1".to_string()]),
            (super::Content::Edit { id: "m3".into(), text: "look again".into(), attachments: Some(a_file("f2")) }, vec!["f2".to_string()]),
            (super::Content::Reaction { id: "m3".into(), emoji: "👍".into(), add: true }, vec![]),
            (super::Content::Delete { id: "m0".into() }, vec![]),
        ];
        runtime().block_on(async {
            let (jobs, pushes, _commands) = open_lobby(seed, scope, lobby.clone(), Arc::new(Mutex::new(crate::Shared::default())));
            eventually("registered", || !lobby.lock().unwrap().key_packages.is_empty()).await;
            let (w, data) = friend_adds(&lobby, scope);
            pushes.send(super::Push { name: "mls:welcome".into(), data: vec![w], binary: vec![data] }).unwrap();
            eventually("joined", || lobby.lock().unwrap().acked).await;
            lobby.lock().unwrap().offline = true;
            for (content, attachment_ids) in sends.clone() {
                jobs.send(super::Job::Send { conversation_id: C1.into(), content, attachment_ids, local: super::BTreeMap::new() }).unwrap();
            }
            eventually("held", || super::open_archive(&seed, scope).0.outbox.len() == 4).await;
        });
        let saved: Vec<_> = super::open_archive(&seed, scope).0.outbox.into_iter().map(|o| (o.content(), o.files)).collect();
        assert_eq!(saved, sends);
        lobby.lock().unwrap().offline = false;
        runtime().block_on(async {
            let _running = open_lobby(seed, scope, lobby.clone(), Arc::new(Mutex::new(crate::Shared::default())));
            eventually("sent", || lobby.lock().unwrap().heard.len() == 4).await;
        });
        assert_eq!(lobby.lock().unwrap().heard, sends);
    }

    #[derive(Default)]
    struct Swept(Mutex<Vec<Vec<u8>>>);

    impl super::Uploads for Swept {
        fn gone<'a>(&'a self, id: &'a str) -> super::Later<'a, bool> {
            Box::pin(async move { id == "f1" })
        }
        fn upload(&self, sealed: Vec<u8>) -> super::Later<'_, Result<String, String>> {
            self.0.lock().unwrap().push(sealed);
            Box::pin(async { Ok("f2".to_string()) })
        }
    }

    #[test]
    fn a_held_voice_message_the_server_swept_is_uploaded_again_after_a_restart_and_its_file_goes_once_sent() {
        let (seed, scope, lobby) = (std::array::from_fn(|i| i as u8 + 103), "srv:desk-swept", Arc::new(Mutex::new(Lobby::default())));
        let path = std::env::temp_dir().join(format!("gryt-desk-swept-{}.m4a", std::process::id()));
        std::fs::write(&path, b"a voice message").unwrap();
        let mut files = a_file("f1");
        files["f1"]["voice"] = json!({ "seconds": 2, "wave": "0v" });
        let content = super::Content::Message { id: "m5".into(), text: String::new(), reply_to: None, attachments: Some(files) };
        let local = super::BTreeMap::from([("f1".to_string(), path.to_string_lossy().into_owned())]);
        runtime().block_on(async {
            let (jobs, pushes, _commands) = open_lobby(seed, scope, lobby.clone(), Arc::new(Mutex::new(crate::Shared::default())));
            eventually("registered", || !lobby.lock().unwrap().key_packages.is_empty()).await;
            let (w, data) = friend_adds(&lobby, scope);
            pushes.send(super::Push { name: "mls:welcome".into(), data: vec![w], binary: vec![data] }).unwrap();
            eventually("joined", || lobby.lock().unwrap().acked).await;
            lobby.lock().unwrap().offline = true;
            jobs.send(super::Job::Send { conversation_id: C1.into(), content, attachment_ids: vec!["f1".into()], local: local.clone() }).unwrap();
            eventually("held", || super::open_archive(&seed, scope).0.outbox.len() == 1).await;
        });
        assert_eq!(super::open_archive(&seed, scope).0.outbox[0].local, local);
        assert!(path.exists(), "kept while the send waits");
        lobby.lock().unwrap().offline = false;
        let server = Arc::new(Swept::default());
        runtime().block_on(async {
            let _running = open_lobby_with(seed, scope, lobby.clone(), Arc::new(Mutex::new(crate::Shared::default())), server.clone());
            eventually("sent", || lobby.lock().unwrap().heard.len() == 1).await;
            eventually("recording dropped", || !path.exists()).await;
        });
        let (content, ids) = lobby.lock().unwrap().heard[0].clone();
        let super::Content::Message { attachments: Some(files), .. } = content else { panic!("{content:?}") };
        assert_eq!((files.keys().map(String::as_str).collect::<Vec<_>>(), ids), (vec!["f2"], vec!["f2".to_string()]));
        let key: super::SealedAttachmentKey = serde_json::from_value(files["f2"].clone()).unwrap();
        assert_eq!(key.voice, Some(gryt_core::voice_note::VoiceNote::new(2.0, &[0.0, 1.0])));
        assert_eq!(gryt_core::sealed_attachment::open(&server.0.lock().unwrap()[0], C1, &key).unwrap(), b"a voice message");
    }
}

pub fn with_server_lines(archive: &[Message], server: &[Message]) -> Vec<Message> {
    let mut lines = archive.to_vec();
    for line in server.iter().filter(|m| m.is_system_line() && m.mls_placeholder.is_none() && !archive.iter().any(|a| a.message_id == m.message_id)) {
        let at = lines.iter().position(|m| m.created_at_ms() > line.created_at_ms()).unwrap_or(lines.len());
        lines.insert(at, line.clone());
    }
    lines
}

#[cfg(test)]
mod server_lines_tests {
    use gryt_core::protocol::Message;

    fn row(id: &str, from: &str, at: &str) -> Message {
        serde_json::from_value(serde_json::json!({ "messageId": id, "senderServerUserId": from, "text": id, "createdAt": at })).unwrap()
    }

    #[test]
    fn server_lines_slot_in_by_time_once() {
        let archive = [row("a", "u1", "2026-12-21T10:00:00Z"), row("b", "u2", "2026-12-21T12:00:00Z")];
        let server = [row("x", "u1", "2026-12-21T10:00:00Z"), row("t", "system", "2026-12-21T11:00:00Z"), row("t", "system", "2026-12-21T11:00:00Z")];
        let ids: Vec<String> = super::with_server_lines(&archive, &server[..2]).into_iter().map(|m| m.message_id).collect();
        assert_eq!(ids, ["a", "t", "b"]);
        let again = super::with_server_lines(&super::with_server_lines(&archive, &server[1..2]), &server[2..]);
        assert_eq!(again.len(), 3);
    }

    #[test]
    fn the_line_for_apps_that_cannot_read_a_message_stays_out() {
        let mut line = row("p", "system", "2026-12-21T11:00:00Z");
        line.mls_placeholder = Some(serde_json::json!({ "seq": 1, "sender_server_id": "u2" }));
        assert!(super::with_server_lines(&[], &[line]).is_empty());
    }
}
