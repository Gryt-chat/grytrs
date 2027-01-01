use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gryt_core::dm_archive::{self, Content};
use gryt_core::history_chunks::Record;
use gryt_core::identity::Identity;
use gryt_core::member_keys::{self, OwnMemberId, PinnedPeople};
use gryt_core::mls_driver::{Decrypted, Driver, Flight, LogEntry, MlsEvents, OwnDevice, OwnDeviceAdd, OwnDeviceOutcome, WelcomeDelivery, Wire};
use gryt_core::pairing_envelope::{self, Envelope};
use gryt_core::session::{Command, Event, Session};
use gryt_core::transport::{self, MlsChannels, Push};
use serde_json::{json, Map, Value};
use tokio::sync::{mpsc, oneshot};

pub fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("gryt-handover-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64
}

pub async fn eventually<T>(what: &str, within: Duration, mut check: impl FnMut() -> Option<T>) -> T {
    let until = tokio::time::Instant::now() + within;
    loop {
        if let Some(v) = check() {
            return v;
        }
        assert!(tokio::time::Instant::now() < until, "waited {within:?} for {what}");
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

pub struct Server {
    pub host: String,
    pub data: PathBuf,
}

impl Server {
    pub async fn start(dir: &Path, name: &str) -> Server {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let host = listener.local_addr().unwrap().to_string();
        let data = dir.join(name);
        let secret: String = gryt_core::seed::generate_seed().iter().map(|b| format!("{b:02x}")).collect();
        let env: HashMap<String, String> = [
            ("DATA_DIR", data.to_string_lossy().into_owned()),
            ("SERVER_NAME", name.to_string()),
            ("JWT_SECRET", secret),
            ("GRYT_IDENTITY_TIERS", "local".into()),
            ("METRICS_PORT", "0".into()),
            ("GRYT_MDNS", "false".into()),
            ("GRYT_LAN_JOIN", "false".into()),
            ("SERVER_DISCOVERABLE", "false".into()),
            ("DISABLE_STUN", "true".into()),
            ("GRYT_DISABLE_RATE_LIMITS", "true".into()),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect();
        let db = gryt_server::db::open(&data).unwrap();
        tokio::spawn(gryt_server::serve(listener, gryt_server::Config::from_map(&env), Some(db)));
        Server { host, data }
    }

    // A port nothing listens on: a server that was there when Electron joined it and is gone now.
    pub async fn gone() -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        listener.local_addr().unwrap().to_string()
    }

    pub fn invite(&self, code: &str) {
        let db = gryt_server::db::open(&self.data).unwrap();
        db.execute("INSERT INTO invites (code, created_by_server_user_id, max_uses, uses_remaining, created_at) VALUES (?, 'harness', 50, 50, '')", [code]).unwrap();
    }

    pub fn devices(&self, server_user_id: &str) -> BTreeSet<String> {
        let db = gryt_server::db::open(&self.data).unwrap();
        let mut q = db.prepare("SELECT device_id FROM mls_devices WHERE server_user_id = ?").unwrap();
        q.query_map([server_user_id], |r| r.get::<_, String>(0)).unwrap().map(Result::unwrap).collect()
    }

    pub fn owner_of(&self, device_id: &str) -> Option<String> {
        let db = gryt_server::db::open(&self.data).unwrap();
        db.query_row("SELECT server_user_id FROM mls_devices WHERE device_id = ?", [device_id], |r| r.get::<_, String>(0)).ok()
    }

    pub fn removed(&self, server_user_id: &str) -> BTreeSet<String> {
        let db = gryt_server::db::open(&self.data).unwrap();
        let mut q = db.prepare("SELECT device_id FROM mls_removed_devices WHERE server_user_id = ?").unwrap();
        q.query_map([server_user_id], |r| r.get::<_, String>(0)).unwrap().map(Result::unwrap).collect()
    }

    pub fn members(&self) -> usize {
        let db = gryt_server::db::open(&self.data).unwrap();
        db.query_row("SELECT COUNT(*) FROM users", [], |r| r.get::<_, i64>(0)).unwrap() as usize
    }

    // Fills this person's devices up to the server's cap with devices that never come back.
    pub fn fill_devices(&self, server_user_id: &str, cap: usize) {
        let db = gryt_server::db::open(&self.data).unwrap();
        for n in self.devices(server_user_id).len()..cap {
            db.execute("INSERT INTO mls_devices (server_user_id, device_id, created_at, last_seen_at) VALUES (?, ?, '', '')", [server_user_id, &format!("filler-{n}")]).unwrap();
        }
    }
}

struct Inbox(mpsc::UnboundedSender<Decrypted>);

impl MlsEvents for Inbox {
    fn on_message(&mut self, m: Decrypted) {
        let _ = self.0.send(m);
    }
}

enum Ask {
    OpenDm(String, oneshot::Sender<String>),
    Send(String, String, String, oneshot::Sender<Result<u64, String>>),
    AddOwn(String, oneshot::Sender<Result<Vec<OwnDeviceAdd>, String>>),
    Devices(oneshot::Sender<Result<Vec<OwnDevice>, String>>),
    Remove(String, oneshot::Sender<Result<(), String>>),
}

#[derive(Debug, Clone)]
pub struct Got {
    pub conversation_id: String,
    pub sender: String,
    pub text: String,
}

// One device of one person on one server, with a DM session, built from the same pieces the apps use.
pub struct Client {
    pub host: String,
    pub scope: String,
    pub me: String,
    pub device_id: String,
    pub server_pins: Arc<Mutex<gryt_core::server_pins::Pins>>,
    pub peer_pins: Arc<Mutex<gryt_core::peer_pins::Pins>>,
    pub records: Arc<Mutex<Vec<Record>>>,
    pub got: Arc<Mutex<Vec<Got>>>,
    asks: mpsc::UnboundedSender<Ask>,
}

async fn held_welcomes(driver: &mut Driver, held: &mut Vec<WelcomeDelivery>, people: &PinnedPeople) {
    let known = |w: &WelcomeDelivery| w.conversation_id.as_ref().is_some_and(|c| people.members.lock().unwrap().contains_key(c));
    let (ready, waiting): (Vec<_>, Vec<_>) = std::mem::take(held).into_iter().partition(known);
    *held = waiting;
    for w in ready {
        let _ = driver.handle_welcome(w).await;
    }
}

fn record(scope: &str, conversation_id: &str, id: &str, sender: &str, device: &str, text: &str) -> Record {
    let message = json!({ "senderId": sender, "senderDeviceId": device, "text": text, "attachments": {} });
    Record { scope: scope.into(), conversation_id: conversation_id.into(), message_id: id.into(), sent_at: now_ms(), message }
}

impl Client {
    pub async fn join(host: &str, seed: [u8; 32], nickname: &str, invite: Option<&str>, device_name: &str) -> Client {
        let server_pins = Arc::new(Mutex::new(gryt_core::server_pins::Pins::default()));
        let mut session = Session::new(Identity::generate(), nickname, host).with_seed(seed).with_pins(server_pins.clone());
        if let Some(code) = invite {
            session = session.with_invite(code);
        }
        let everyone = gryt_core::contact_prefs::Prefs { messages: gryt_core::contact_prefs::Rule::Everyone, calls: gryt_core::contact_prefs::Rule::Everyone };
        let _ = session.apply(Command::SetContactPrefs(everyone));
        let (commands_tx, mut commands) = mpsc::unbounded_channel();
        let (requests_tx, mut requests) = mpsc::unbounded_channel();
        let (pushes, mut pushed) = mpsc::unbounded_channel::<Push>();
        let (events_tx, mut events) = mpsc::unbounded_channel::<(Event, Option<(String, String)>)>();
        let (asks, mut asked) = mpsc::unbounded_channel::<Ask>();
        let (ready_tx, ready) = oneshot::channel::<(String, String, String)>();
        let peer_pins = Arc::new(Mutex::new(gryt_core::peer_pins::Pins::new()));
        let records = Arc::new(Mutex::new(Vec::new()));
        let got = Arc::new(Mutex::new(Vec::new()));
        let wire = Wire::new(requests_tx);
        let host_owned = host.to_string();
        tokio::spawn(async move {
            let _ = transport::run_with_mls(&host_owned, false, &mut session, &mut commands, Some(MlsChannels { requests: &mut requests, pushes }), |s, e| {
                let who = (e == Event::Ready).then(|| (s.identity_scope(), s.server_user_id().unwrap_or_default()));
                events_tx.send((e, who)).is_ok()
            })
            .await;
        });
        let (pins, kept, heard, name, device_name) = (peer_pins.clone(), records.clone(), got.clone(), nickname.to_string(), device_name.to_string());
        tokio::spawn(async move {
            let (scope, me) = loop {
                match events.recv().await {
                    Some((_, Some(who))) => break who,
                    Some(_) => {}
                    None => return,
                }
            };
            let identity = gryt_core::seed::local_identity(&seed, &scope).unwrap();
            member_keys::publish(&wire, &identity, &seed, &scope, &OwnMemberId { id: me.clone(), prev: None }, &device_name, now_ms() / 1000).await.unwrap();
            let people = Arc::new(PinnedPeople {
                pins: pins.clone(),
                scope: scope.clone(),
                me: me.clone(),
                own_person_key: gryt_core::person_key::derive(&seed, &scope).unwrap().public_key,
                require_proof: false,
                members: Mutex::new(HashMap::new()),
                seen: Mutex::new(Default::default()),
                save_seen: None,
            });
            let (inbox_tx, mut inbox) = mpsc::unbounded_channel();
            let mut driver = Driver::open(None, seed, &scope, &device_name, &me, wire, people.clone(), Box::new(Inbox(inbox_tx)), Box::new(|_| {})).unwrap();
            let _ = commands_tx.send(Command::FetchMembers);
            driver.start().await.unwrap();
            let _ = commands_tx.send(Command::ListDirectMessages);
            let _ = ready_tx.send((scope.clone(), me.clone(), driver.device_id().to_string()));
            let mut held: Vec<WelcomeDelivery> = Vec::new();
            let mut opening: HashMap<String, oneshot::Sender<String>> = HashMap::new();
            let mut unpinned: Vec<(String, oneshot::Sender<String>)> = Vec::new();
            let know = |c: &gryt_core::dm::Conversation| {
                people.members.lock().unwrap().insert(c.conversation_id.clone(), c.members.iter().map(|m| m.server_user_id.clone()).collect());
            };
            loop {
                let due = driver.next_due().map_or_else(|| tokio::time::Instant::now() + Duration::from_secs(3600), Into::into);
                tokio::select! {
                    e = events.recv() => match e {
                        None => return,
                        Some((Event::Members(list), _)) => {
                            member_keys::evaluate(&mut pins.lock().unwrap(), &scope, None, None, &list, Some(&me), now_ms());
                            let pinned = |peer: &str| pins.lock().unwrap().contains_key(&format!("{scope} {peer}"));
                            let (ready, waiting): (Vec<_>, Vec<_>) = std::mem::take(&mut unpinned).into_iter().partition(|(peer, _)| pinned(peer));
                            unpinned = waiting;
                            for (peer, done) in ready {
                                opening.insert(peer.clone(), done);
                                let _ = commands_tx.send(Command::OpenDirectMessage { target_server_user_id: peer });
                            }
                        }
                        Some((Event::DirectMessages { conversations, .. }, _)) => {
                            conversations.iter().for_each(know);
                            held_welcomes(&mut driver, &mut held, &people).await;
                        }
                        Some((Event::MessageRequests(list), _)) => {
                            for c in list {
                                know(&c);
                                let _ = commands_tx.send(Command::AnswerMessageRequest { conversation_id: c.conversation_id, accept: true });
                            }
                            held_welcomes(&mut driver, &mut held, &people).await;
                        }
                        Some((Event::DirectOpened(c), _)) => {
                            know(&c);
                            if let Some(done) = c.other.as_ref().and_then(|o| opening.remove(&o.server_user_id)) {
                                let _ = done.send(c.conversation_id.clone());
                            }
                            held_welcomes(&mut driver, &mut held, &people).await;
                        }
                        Some(_) => {}
                    },
                    Some(p) = pushed.recv() => {
                        let v = p.data.first().cloned().unwrap_or_default();
                        match p.name.as_str() {
                            "mls:welcome" => {
                                let Some(w) = WelcomeDelivery::read(&v, &p.binary) else { continue };
                                if w.conversation_id.as_ref().is_some_and(|c| !people.members.lock().unwrap().contains_key(c)) {
                                    held.push(w);
                                    let _ = commands_tx.send(Command::ListDirectMessages);
                                } else {
                                    let _ = driver.handle_welcome(w).await;
                                }
                            }
                            "mls:message" => {
                                if let Some(entry) = LogEntry::read(&v, &p.binary) {
                                    let _ = driver.handle_message(entry).await;
                                }
                            }
                            "mls:add:requested" => {
                                let s = |k: &str| v[k].as_str().unwrap_or_default().to_string();
                                let _ = driver.handle_add_request(&s("conversationId"), &s("serverUserId"), &s("deviceId")).await;
                            }
                            "mls:devices:changed" => {
                                let _ = driver.handle_devices_changed(v["serverUserId"].as_str().unwrap_or_default()).await;
                            }
                            _ => {}
                        }
                    }
                    _ = tokio::time::sleep_until(due) => driver.run_due().await,
                    Some(m) = inbox.recv() => {
                        if let dm_archive::Read::Content(Content::Message { id, text, .. }) = dm_archive::read(&m.plaintext) {
                            kept.lock().unwrap().push(record(&scope, &m.conversation_id, &id, &m.sender_server_user_id, &m.sender_device_id, &text));
                            heard.lock().unwrap().push(Got { conversation_id: m.conversation_id, sender: m.sender_server_user_id, text });
                        }
                    }
                    Some(ask) = asked.recv() => match ask {
                        Ask::OpenDm(peer, done) => {
                            unpinned.push((peer, done));
                            let _ = commands_tx.send(Command::FetchMembers);
                        }
                        Ask::Send(conversation_id, peer, text, done) => {
                            let id = format!("m-{}-{}", now_ms(), kept.lock().unwrap().len());
                            let content = Content::Message { id: id.clone(), text: text.clone(), reply_to: None, attachments: None };
                            let sent = driver.fly(&mut Flight::for_content(&conversation_id, &peer, &content, Some(&name), &[])).await.map_err(|e| e.message);
                            if sent.is_ok() {
                                kept.lock().unwrap().push(record(&scope, &conversation_id, &id, &me, driver.device_id(), &text));
                            }
                            let _ = done.send(sent);
                        }
                        Ask::AddOwn(device, done) => {
                            let _ = done.send(driver.add_own_device(&device, &[], |_, _| {}).await.map_err(|e| e.message));
                        }
                        Ask::Devices(done) => {
                            let _ = done.send(driver.own_devices().await.map_err(|e| e.message));
                        }
                        Ask::Remove(device, done) => {
                            let _ = done.send(driver.remove_own_device(&device).await.map_err(|e| e.message));
                        }
                    },
                }
            }
        });
        let (scope, me, device_id) = tokio::time::timeout(Duration::from_secs(60), ready).await.expect("joined within a minute").expect("joined");
        Client { host: host.into(), scope, me, device_id, server_pins, peer_pins, records, got, asks }
    }

    async fn ask<T>(&self, make: impl FnOnce(oneshot::Sender<T>) -> Ask) -> T {
        let (tx, rx) = oneshot::channel();
        let _ = self.asks.send(make(tx));
        tokio::time::timeout(Duration::from_secs(120), rx).await.expect("an answer within two minutes").expect("the client is running")
    }

    pub async fn open_dm(&self, peer: &str) -> String {
        self.ask(|tx| Ask::OpenDm(peer.into(), tx)).await
    }

    pub async fn send(&self, conversation_id: &str, peer: &str, text: &str) {
        let sent = self.ask(|tx| Ask::Send(conversation_id.into(), peer.into(), text.into(), tx)).await;
        sent.unwrap_or_else(|e| panic!("send on {}: {e}", self.host));
    }

    pub async fn add_own_device(&self, device_id: &str) -> Result<Vec<OwnDeviceAdd>, String> {
        self.ask(|tx| Ask::AddOwn(device_id.into(), tx)).await
    }

    pub async fn own_devices(&self) -> Result<Vec<OwnDevice>, String> {
        self.ask(Ask::Devices).await
    }

    pub async fn remove_own_device(&self, device_id: &str) -> Result<(), String> {
        self.ask(|tx| Ask::Remove(device_id.into(), tx)).await
    }

    pub async fn heard(&self, text: &str) -> bool {
        self.got.lock().unwrap().iter().any(|g| g.text == text)
    }
}

// What Electron's main process starts, and where its files and keys would be, all inside one folder.
pub struct Profile {
    pub dir: PathBuf,
}

impl Profile {
    pub fn new(dir: &Path) -> Profile {
        std::fs::create_dir_all(dir).unwrap();
        Profile { dir: dir.to_path_buf() }
    }

    pub fn exe() -> PathBuf {
        PathBuf::from(std::env::var_os("GRYT_DESKTOP_EXE").expect("GRYT_DESKTOP_EXE names a debug build of gryt-desktop"))
    }

    fn command(&self, args: &[&str]) -> std::process::Command {
        let mut c = std::process::Command::new(Self::exe());
        let root = self.dir.join("appdata");
        let closed = "http://127.0.0.1:9/";
        c.args(args)
            .env("APPDATA", &root)
            .env("LOCALAPPDATA", self.dir.join("local"))
            .env("XDG_CONFIG_HOME", &root)
            .env("XDG_DATA_HOME", self.dir.join("data"))
            .env("XDG_CACHE_HOME", self.dir.join("cache"))
            .env("GRYT_RS_SEED_FILE", self.dir.join("seed"))
            .env("GRYT_PRESENCE_DIR", self.dir.join("presence"))
            .env("GRYT_RS_UPDATE_FEED", closed)
            .env("GRYT_RS_CHANGELOG", closed)
            .env("GRYT_RS_STATUS_PAGE", closed)
            .env("GRYT_RS_PAIRING_RELAY", closed)
            .env("GRYT_THEMES_URL", closed)
            .env("GRYT_LANGUAGES_URL", closed)
            .env("GRYT_MODELS_URL", closed)
            .env("GRYT_REPORTS_URL", closed)
            .env("GRYT_RS_REDUCE_MOTION", "1");
        let log = std::fs::OpenOptions::new().create(true).append(true).open(self.dir.join("grytrs.log")).unwrap();
        c.stderr(log);
        c
    }

    pub fn status(&self) -> Value {
        let out = self.command(&[gryt_core::handover::STATUS_FLAG]).stdin(Stdio::null()).output().unwrap();
        let text = String::from_utf8_lossy(&out.stdout).to_string();
        serde_json::from_str(text.trim()).unwrap_or_else(|_| panic!("--handover-status printed {text:?}"))
    }

    pub fn import(&self) -> GrytRs {
        let mut child = self.command(&[gryt_core::handover::IMPORT_FLAG]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let stdin = child.stdin.take();
        let stdout = child.stdout.take().unwrap();
        let (tx, lines) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for line in std::io::BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        GrytRs { child, electron: None, stdin, lines, seen: Vec::new(), junk: Vec::new() }
    }

    pub fn run(&self) -> Child {
        self.command(&[]).stdin(Stdio::null()).stdout(Stdio::null()).spawn().unwrap()
    }

    pub fn root(&self) -> PathBuf {
        self.dir.join("appdata")
    }

    pub fn accounts(&self) -> Value {
        read_json(&self.root().join("gryt-rs").join("accounts.json")).unwrap_or(Value::Null)
    }

    pub fn account_ids(&self) -> Vec<String> {
        self.accounts()["entries"].as_array().into_iter().flatten().filter_map(|e| e["id"].as_str().map(String::from)).collect()
    }

    pub fn files(&self, account: &str) -> PathBuf {
        let base = if account == FIRST { self.root() } else { self.root().join("gryt-rs").join("accounts").join(account) };
        base.join("gryt-rs")
    }

    pub fn user_store(&self, account: &str) -> Value {
        read_json(&self.files(account).join("user-store.json")).unwrap_or(Value::Null)
    }

    pub fn local_storage(&self, account: &str) -> Value {
        read_json(&self.files(account).join("local-storage.json")).unwrap_or(Value::Null)
    }

    pub fn servers(&self, account: &str) -> BTreeSet<String> {
        self.user_store(account)["servers"].as_object().map(|m| m.keys().cloned().collect()).unwrap_or_default()
    }

    pub fn seed_file(&self, account: &str) -> PathBuf {
        let file = self.dir.join("seed");
        if account == FIRST { file } else { self.dir.join(format!("seed.{account}")) }
    }

    pub fn put_seed(&self, seed: &[u8; 32]) {
        std::fs::write(self.seed_file(FIRST), seed.iter().map(|b| format!("{b:02x}")).collect::<String>()).unwrap();
    }

    pub fn put_servers(&self, hosts: &[&str]) {
        let servers: Map<String, Value> = hosts.iter().map(|h| (h.to_string(), json!({ "host": h, "name": h }))).collect();
        let dir = self.files(FIRST);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("user-store.json"), json!({ "servers": servers }).to_string()).unwrap();
    }

    pub fn archive(&self, account: &str, seed: &[u8; 32], scope: &str) -> Option<dm_archive::Archive> {
        let safe: String = scope.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect();
        let bytes = std::fs::read(self.files(account).join("mls").join(format!("{safe}.archive"))).ok()?;
        dm_archive::Archive::open(seed, scope, &bytes).ok()
    }

    pub fn archived(&self, account: &str, seed: &[u8; 32], scope: &str, conversation_id: &str) -> Vec<(String, String)> {
        let Some(a) = self.archive(account, seed, scope) else { return Vec::new() };
        a.messages(conversation_id).iter().map(|m| (m.message_id.clone(), m.text.clone())).collect()
    }

    pub fn log(&self) -> String {
        std::fs::read_to_string(self.dir.join("grytrs.log")).unwrap_or_default()
    }
}

pub use gryt_core::accounts::FIRST;

fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

pub struct GrytRs {
    pub child: Child,
    pub electron: Option<StandIn>,
    stdin: Option<ChildStdin>,
    lines: std::sync::mpsc::Receiver<String>,
    pub seen: Vec<Value>,
    pub junk: Vec<String>,
}

pub enum Line {
    Message(Value),
    Exit,
    Timeout,
}

impl GrytRs {
    pub fn send(&mut self, v: &Value) -> bool {
        let Some(stdin) = self.stdin.as_mut() else { return false };
        stdin.write_all(format!("{v}\n").as_bytes()).and_then(|()| stdin.flush()).is_ok()
    }

    pub fn close(&mut self) {
        self.stdin = None;
    }

    pub async fn next(&mut self, within: Duration) -> Line {
        let until = tokio::time::Instant::now() + within;
        loop {
            match self.lines.try_recv() {
                Ok(line) => match serde_json::from_str::<Value>(&line) {
                    Ok(v) if v["t"].is_string() => {
                        self.seen.push(v.clone());
                        return Line::Message(v);
                    }
                    _ => self.junk.push(line),
                },
                Err(std::sync::mpsc::TryRecvError::Disconnected) => return Line::Exit,
                Err(std::sync::mpsc::TryRecvError::Empty) if tokio::time::Instant::now() > until => return Line::Timeout,
                Err(std::sync::mpsc::TryRecvError::Empty) => tokio::time::sleep(Duration::from_millis(50)).await,
            }
        }
    }

    pub fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    pub fn running(&mut self) -> bool {
        self.child.try_wait().ok().flatten().is_none()
    }
}

impl Drop for GrytRs {
    fn drop(&mut self) {
        self.kill();
    }
}

// The process GrytRS waits for before it cleans up after Electron.
pub struct StandIn(Child);

impl StandIn {
    pub fn start() -> StandIn {
        #[cfg(windows)]
        let child = std::process::Command::new("powershell").args(["-NoProfile", "-Command", "Start-Sleep -Seconds 3600"]).stdin(Stdio::null()).stdout(Stdio::null()).spawn();
        #[cfg(not(windows))]
        let child = std::process::Command::new("sleep").arg("3600").stdin(Stdio::null()).stdout(Stdio::null()).spawn();
        StandIn(child.unwrap())
    }

    pub fn pid(&self) -> u32 {
        self.0.id()
    }

    pub fn quit(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Drop for StandIn {
    fn drop(&mut self) {
        self.quit();
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Moved {
    Moved,
    NeedsSecondAccount,
    NotSignedIn,
    NotInDms(Vec<String>),
    Failed(String),
}

// What the test does to the stream when GrytRS sends a line.
pub enum Cut {
    Go,
    CloseStream,
    KillGrytRs,
}

pub struct Electron {
    pub seed: [u8; 32],
    pub clients: Vec<Client>,
    pub global: Map<String, Value>,
    pub user: Map<String, Value>,
    pub extra_hosts: Vec<String>,
}

fn string_map(v: Value) -> Map<String, Value> {
    v.as_object().cloned().unwrap_or_default()
}

impl Electron {
    pub fn new(seed: [u8; 32], clients: Vec<Client>) -> Electron {
        let mut global = string_map(json!({
            "theme.accent": "violet",
            "theme.radius": "full",
            "gryt.hasSeenWelcome": "true",
            "gryt_notification_prefs": "{\"sound\":false}",
            "gryt_electron_window": "{\"x\":1}",
        }));
        for c in &clients {
            global.insert(format!("accessToken_{}", c.host), json!("electron-access"));
            global.insert(format!("refreshToken_{}", c.host), json!("electron-refresh"));
        }
        let user = string_map(json!({ "micVolume": 70, "noiseGate": 30, "micID": "chromium-mic", "outputDeviceID": "chromium-out", "nickname": "Wren", "servers": {}, "sessionSecret": "x" }));
        Electron { seed, clients, global, user, extra_hosts: Vec::new() }
    }

    pub fn fingerprint(&self) -> String {
        gryt_core::handover::fingerprint(&self.seed).unwrap()
    }

    pub fn hosts(&self) -> Vec<String> {
        self.clients.iter().map(|c| c.host.clone()).chain(self.extra_hosts.iter().cloned()).collect()
    }

    fn server_pins(&self) -> Map<String, Value> {
        let mut all = gryt_core::server_pins::Pins::default();
        for c in &self.clients {
            let p = c.server_pins.lock().unwrap().clone();
            all.pins.extend(p.pins);
            all.host_index.extend(p.host_index);
        }
        let v = serde_json::to_value(&all).unwrap();
        v.as_object().unwrap().iter().map(|(k, v)| (k.clone(), json!(v.to_string()))).collect()
    }

    pub fn envelope(&self) -> Value {
        let mut servers: Vec<pairing_envelope::Server> = self
            .clients
            .iter()
            .map(|c| pairing_envelope::Server { host: c.host.clone(), name: format!("Server {}", c.host), scope: c.scope.clone(), nickname: None, scheme: Some("http".into()) })
            .collect();
        servers.extend(self.extra_hosts.iter().map(|h| pairing_envelope::Server { host: h.clone(), name: "Gone".into(), scope: h.clone(), nickname: None, scheme: Some("http".into()) }));
        let mut pins: BTreeMap<String, BTreeMap<String, Value>> = BTreeMap::new();
        for c in &self.clients {
            for (key, pin) in c.peer_pins.lock().unwrap().iter() {
                if let Some((scope, member)) = key.split_once(' ') {
                    pins.entry(scope.into()).or_default().insert(member.into(), serde_json::to_value(pin).unwrap());
                }
            }
        }
        let e = Envelope { seed: self.seed, keys: Vec::new(), account: None, servers, pins, history: None, from: "Gryt desktop app".into() };
        serde_json::from_slice(&pairing_envelope::encode(&e).unwrap()).unwrap()
    }

    // globalForGrytRS and userForGrytRS in Gryt-chat/client#1444.
    pub fn global_for_grytrs(&self) -> Map<String, Value> {
        let mut all = self.global.clone();
        all.extend(self.server_pins());
        all.into_iter()
            .filter(|(k, v)| v.is_string() && !(k.starts_with("accessToken_") || k.starts_with("refreshToken_") || k.starts_with("fileToken_") || k == "gryt_electron_tokens"))
            .collect()
    }

    pub fn user_for_grytrs(&self) -> Map<String, Value> {
        self.user.iter().filter(|(k, _)| *k != "servers" && !["token", "secret", "password"].iter().any(|w| k.to_lowercase().contains(w))).map(|(k, v)| (k.clone(), v.clone())).collect()
    }

    pub fn records(&self) -> Vec<Record> {
        self.clients.iter().flat_map(|c| c.records.lock().unwrap().clone()).collect()
    }

    fn client(&self, host: &str) -> Option<&Client> {
        self.clients.iter().find(|c| c.host == host)
    }

    // moveToGrytRS in Gryt-chat/client#1444, line for line where it touches the protocol.
    pub async fn hand_over(&self, profile: &Profile, second_account: bool, mut cut: impl FnMut(&Value) -> Cut) -> (Moved, Option<GrytRs>) {
        let status = profile.status();
        let mine = self.fingerprint();
        let same_found = status["personKeyFingerprint"] == json!(mine) || status["otherAccounts"].as_array().is_some_and(|a| a.contains(&json!(mine)));
        let case = if same_found { "same" } else if status["hasIdentity"] == json!(true) { "other" } else { "fresh" };
        if case == "other" && !second_account {
            return (Moved::NeedsSecondAccount, None);
        }
        let stand_in = StandIn::start();
        let pid = stand_in.pid();
        let mut g = profile.import();
        g.electron = Some(stand_in);
        let (moved, g) = self.drive(g, case, pid, &mut cut).await;
        (moved, Some(g))
    }

    async fn drive(&self, mut g: GrytRs, case: &str, pid: u32, cut: &mut impl FnMut(&Value) -> Cut) -> (Moved, GrytRs) {
        match g.next(Duration::from_secs(60)).await {
            Line::Message(v) if v["t"] == "hello" => {}
            _ => return (Moved::Failed("no_hello".into()), g),
        }
        g.send(&json!({ "t": "hello", "protocol": 1, "app": "1.17.0", "newAccount": case == "other", "pid": pid }));
        g.send(&json!({ "t": "envelope", "envelope": self.envelope(), "global": self.global_for_grytrs(), "user": self.user_for_grytrs() }));
        let mut same = false;
        let added: Arc<Mutex<BTreeSet<String>>> = Arc::default();
        let mut adding = Vec::new();
        loop {
            let m = match g.next(Duration::from_secs(600)).await {
                Line::Message(m) => m,
                Line::Exit => return (Moved::Failed("closed".into()), g),
                Line::Timeout => return (Moved::Failed("timeout".into()), g),
            };
            match cut(&m) {
                Cut::Go => {}
                Cut::CloseStream => {
                    g.close();
                    return (Moved::Failed("cut".into()), g);
                }
                Cut::KillGrytRs => {
                    g.kill();
                    return (Moved::Failed("cut".into()), g);
                }
            }
            match m["t"].as_str().unwrap_or_default() {
                "saved" => {
                    same = m["case"] == "same";
                    if !same {
                        for batch in self.records().chunks(1000) {
                            let records: Vec<Value> = batch.iter().map(|r| json!({ "scope": r.scope, "conversationId": r.conversation_id, "messageId": r.message_id, "sentAt": r.sent_at, "message": r.message })).collect();
                            g.send(&json!({ "t": "history", "records": records }));
                        }
                    }
                    g.send(&json!({ "t": "historyEnd" }));
                }
                "device" => {
                    let (host, device) = (m["host"].as_str().unwrap_or_default().to_string(), m["deviceId"].as_str().unwrap_or_default().to_string());
                    let Some(c) = self.client(&host) else { continue };
                    let asks = c.asks.clone();
                    let added = added.clone();
                    adding.push(tokio::spawn(async move {
                        let (tx, rx) = oneshot::channel();
                        let _ = asks.send(Ask::AddOwn(device, tx));
                        if let Ok(Ok(Ok(results))) = tokio::time::timeout(Duration::from_secs(120), rx).await {
                            if results.iter().all(|r| r.outcome != OwnDeviceOutcome::Failed) {
                                added.lock().unwrap().insert(host);
                            }
                        }
                    }));
                }
                "confirmed" => {
                    for a in adding.drain(..) {
                        let _ = a.await;
                    }
                    let servers = m["servers"].as_array().cloned().unwrap_or_default();
                    if servers.len() != self.hosts().len() || !servers.iter().all(|s| s["signedIn"] == true) {
                        g.close();
                        return (Moved::NotSignedIn, g);
                    }
                    let hosts: Vec<String> = servers.iter().filter_map(|s| s["host"].as_str().map(String::from)).collect();
                    let added = added.lock().unwrap().clone();
                    let missing: Vec<String> = if same { Vec::new() } else { hosts.iter().filter(|h| !added.contains(*h)).cloned().collect() };
                    if !missing.is_empty() {
                        g.close();
                        return (Moved::NotInDms(missing), g);
                    }
                    for host in &hosts {
                        if let Some(c) = self.client(host) {
                            if let Ok(devices) = c.own_devices().await {
                                if let Some(me) = devices.iter().find(|d| d.this_device) {
                                    let _ = c.remove_own_device(&me.device_id).await;
                                }
                            }
                        }
                        g.send(&json!({ "t": "retired", "host": host }));
                    }
                    g.send(&json!({ "t": "done" }));
                    g.close();
                    tokio::time::sleep(Duration::from_millis(500)).await;
                    if let Some(e) = g.electron.as_mut() {
                        e.quit();
                    }
                    return (Moved::Moved, g);
                }
                "failed" => return (Moved::Failed(m["reason"].as_str().unwrap_or("other").into()), g),
                _ => {}
            }
        }
    }
}

// Electron and a friend, with a DM on every server and a few messages each way.
pub struct World {
    pub dir: PathBuf,
    pub servers: Vec<Server>,
    pub electron: Electron,
    pub friends: Vec<Client>,
    pub dms: Vec<String>,
}

impl World {
    pub async fn new(name: &str, count: usize) -> World {
        let dir = scratch(name);
        let seed = gryt_core::seed::generate_seed();
        let friend_seed = gryt_core::seed::generate_seed();
        let mut servers = Vec::new();
        let (mut clients, mut friends, mut dms) = (Vec::new(), Vec::new(), Vec::new());
        for n in 0..count {
            let server = Server::start(&dir, &format!("server-{n}")).await;
            let electron = Client::join(&server.host, seed, "Wren", None, "Gryt desktop app").await;
            server.invite("friend");
            let friend = Client::join(&server.host, friend_seed, "Kari", Some("friend"), "Kari's phone").await;
            let dm = electron.open_dm(&friend.me).await;
            electron.send(&dm, &friend.me, &format!("hello from Wren on {n}")).await;
            eventually("the friend to get the first message", Duration::from_secs(60), || friend.got.lock().unwrap().iter().any(|g| g.conversation_id == dm).then_some(())).await;
            friend.send(&dm, &electron.me, &format!("hi Wren, Kari here on {n}")).await;
            eventually("Wren to get the answer", Duration::from_secs(60), || electron.got.lock().unwrap().iter().any(|g| g.conversation_id == dm).then_some(())).await;
            servers.push(server);
            clients.push(electron);
            friends.push(friend);
            dms.push(dm);
        }
        World { dir, servers, electron: Electron::new(seed, clients), friends, dms }
    }

    pub fn profile(&self, name: &str) -> Profile {
        Profile::new(&self.dir.join(name))
    }
}
