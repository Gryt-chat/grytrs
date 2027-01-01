use std::collections::{BTreeSet, HashMap};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gryt_core::dm_archive::{self, Content};
use gryt_core::identity::Identity;
use gryt_core::member_keys::{self, OwnMemberId, PinnedPeople};
use gryt_core::mls_driver::{Decrypted, Driver, Flight, LogEntry, MlsEvents, OwnDevice, OwnDeviceAdd, OwnDeviceOutcome, WelcomeDelivery, Wire};
use gryt_core::protocol::Member;
use gryt_core::session::{Command, Event, Session};
use gryt_core::transport::{self, MlsChannels, Push};
use serde_json::{json, Map, Value};
use tokio::sync::{mpsc, oneshot};

pub use gryt_core::accounts::FIRST;

pub fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("gryt-handover-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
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

// Every server sits behind one, so a test can take it off the network without stopping it.
#[derive(Clone)]
pub struct Gate(Arc<AtomicBool>);

impl Gate {
    async fn open_to(target: String) -> (String, Gate) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let host = listener.local_addr().unwrap().to_string();
        let open = Arc::new(AtomicBool::new(true));
        let up = open.clone();
        tokio::spawn(async move {
            while let Ok((mut inbound, _)) = listener.accept().await {
                if !up.load(Ordering::SeqCst) {
                    continue;
                }
                let target = target.clone();
                tokio::spawn(async move {
                    if let Ok(mut outbound) = tokio::net::TcpStream::connect(&target).await {
                        let _ = tokio::io::copy_bidirectional(&mut inbound, &mut outbound).await;
                    }
                });
            }
        });
        (host, Gate(open))
    }

    pub fn close(&self) {
        self.0.store(false, Ordering::SeqCst);
    }

    pub fn open(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

pub struct Server {
    pub host: String,
    pub data: PathBuf,
    pub gate: Gate,
}

impl Server {
    pub async fn start(dir: &Path, name: &str) -> Server {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let inner = listener.local_addr().unwrap().to_string();
        let data = dir.join(name);
        let env: HashMap<String, String> = [
            ("DATA_DIR", data.to_string_lossy().into_owned()),
            ("SERVER_NAME", name.to_string()),
            ("JWT_SECRET", hex(&gryt_core::seed::generate_seed())),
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
        let opened = gryt_server::db::open(&data).unwrap();
        tokio::spawn(gryt_server::serve(listener, gryt_server::Config::from_map(&env), Some(opened)));
        let (host, gate) = Gate::open_to(inner).await;
        Server { host, data, gate }
    }

    pub fn invite(&self, code: &str) {
        gryt_server::db::open(&self.data).unwrap().execute("INSERT INTO invites (code, created_by_server_user_id, max_uses, uses_remaining, created_at) VALUES (?, 'harness', 50, 50, '')", [code]).unwrap();
    }

    fn column(&self, sql: &str, arg: &str) -> BTreeSet<String> {
        let db = gryt_server::db::open(&self.data).unwrap();
        let mut q = db.prepare(sql).unwrap();
        q.query_map([arg], |r| r.get::<_, String>(0)).unwrap().map(Result::unwrap).collect()
    }

    pub fn devices(&self, server_user_id: &str) -> BTreeSet<String> {
        self.column("SELECT device_id FROM mls_devices WHERE server_user_id = ?", server_user_id)
    }

    pub fn owner_of(&self, device_id: &str) -> Option<String> {
        self.column("SELECT server_user_id FROM mls_devices WHERE device_id = ?", device_id).into_iter().next()
    }

    pub fn removed(&self, server_user_id: &str) -> BTreeSet<String> {
        self.column("SELECT device_id FROM mls_removed_devices WHERE server_user_id = ?", server_user_id)
    }

    pub fn users(&self) -> BTreeSet<String> {
        self.column("SELECT server_user_id FROM users WHERE server_user_id != ?", "")
    }

    pub fn fill_devices(&self, server_user_id: &str, cap: usize) {
        let db = gryt_server::db::open(&self.data).unwrap();
        for n in self.devices(server_user_id).len()..cap {
            db.execute("INSERT INTO mls_devices (server_user_id, device_id, created_at, last_seen_at) VALUES (?, ?, '', '')", [server_user_id, &format!("filler-{n}")]).unwrap();
        }
    }

    pub fn drop_fillers(&self) {
        gryt_server::db::open(&self.data).unwrap().execute("DELETE FROM mls_devices WHERE device_id LIKE 'filler-%'", []).unwrap();
    }
}

// The Rust server's MLS_MAX_DEVICES.
pub const SERVER_DEVICE_CAP: usize = 100;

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
    Members(oneshot::Sender<Vec<Member>>),
    Quit,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Got {
    pub conversation_id: String,
    pub sender: String,
    pub text: String,
}

// One device of one person on one server, built from the DM pieces the apps use.
pub struct Client {
    pub host: String,
    pub scope: String,
    pub me: String,
    pub device_id: String,
    pub server_pins: Arc<Mutex<gryt_core::server_pins::Pins>>,
    pub peer_pins: Arc<Mutex<gryt_core::peer_pins::Pins>>,
    pub decrypted: Arc<Mutex<Vec<Value>>>,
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

fn decrypted(scope: &str, conversation_id: &str, sender: &str, device: &str, plaintext: &[u8]) -> Value {
    json!({ "scope": scope, "conversationId": conversation_id, "senderServerUserId": sender, "senderDeviceId": device, "plaintext": hex(plaintext), "createdAt": now_ms() })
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
        let kept = Arc::new(Mutex::new(Vec::new()));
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
        let (pins, keep, heard, name, device_name) = (peer_pins.clone(), kept.clone(), got.clone(), nickname.to_string(), device_name.to_string());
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
            let mut listing: Vec<oneshot::Sender<Vec<Member>>> = Vec::new();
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
                            for done in listing.drain(..) {
                                let _ = done.send(list.clone());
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
                        keep.lock().unwrap().push(decrypted(&scope, &m.conversation_id, &m.sender_server_user_id, &m.sender_device_id, &m.plaintext));
                        if let dm_archive::Read::Content(Content::Message { text, .. }) = dm_archive::read(&m.plaintext) {
                            heard.lock().unwrap().push(Got { conversation_id: m.conversation_id, sender: m.sender_server_user_id, text });
                        }
                    }
                    Some(ask) = asked.recv() => match ask {
                        Ask::OpenDm(peer, done) => {
                            unpinned.push((peer, done));
                            let _ = commands_tx.send(Command::FetchMembers);
                        }
                        Ask::Send(conversation_id, peer, text, done) => {
                            let id = format!("m-{}-{}", now_ms(), keep.lock().unwrap().len());
                            let content = Content::Message { id, text, reply_to: None, attachments: None };
                            let sent = driver.fly(&mut Flight::for_content(&conversation_id, &peer, &content, Some(&name), &[])).await.map_err(|e| e.message);
                            if sent.is_ok() {
                                keep.lock().unwrap().push(decrypted(&scope, &conversation_id, &me, driver.device_id(), &dm_archive::encode(&content)));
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
                        Ask::Members(done) => {
                            listing.push(done);
                            let _ = commands_tx.send(Command::FetchMembers);
                        }
                        Ask::Quit => return,
                    },
                }
            }
        });
        let (scope, me, device_id) = tokio::time::timeout(Duration::from_secs(60), ready).await.expect("joined within a minute").expect("joined");
        Client { host: host.into(), scope, me, device_id, server_pins, peer_pins, decrypted: kept, got, asks }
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

    pub async fn members(&self) -> Vec<Member> {
        self.ask(Ask::Members).await
    }

    pub fn quit(&self) {
        let _ = self.asks.send(Ask::Quit);
    }

    pub fn heard(&self, text: &str) -> Option<Got> {
        self.got.lock().unwrap().iter().find(|g| g.text == text).cloned()
    }
}

// Runs GrytRS with every file and URL inside one folder. It also uninstalls an Electron app it finds, hence the guard.
pub struct Profile {
    pub dir: PathBuf,
}

impl Profile {
    pub fn new(dir: &Path) -> Profile {
        std::fs::create_dir_all(dir).unwrap();
        Profile { dir: dir.to_path_buf() }
    }

    pub fn exe() -> PathBuf {
        let here = std::env::var("GITHUB_ACTIONS").as_deref() == Ok("true") || std::env::var("GRYT_HANDOVER_E2E_HERE").as_deref() == Ok("1");
        assert!(here, "These runs remove an installed Electron app and take gryt:// over. Set GRYT_HANDOVER_E2E_HERE=1 only on a machine where that's fine.");
        PathBuf::from(std::env::var_os("GRYT_DESKTOP_EXE").expect("GRYT_DESKTOP_EXE names a debug build of gryt-desktop"))
    }

    pub fn root(&self) -> PathBuf {
        self.dir.join("appdata")
    }

    pub fn home(&self) -> PathBuf {
        self.dir.join("home")
    }

    fn command(&self, args: &[&str]) -> std::process::Command {
        let mut c = std::process::Command::new(Self::exe());
        let closed = "http://127.0.0.1:9/";
        c.args(args)
            .env("APPDATA", self.root())
            .env("LOCALAPPDATA", self.dir.join("local"))
            .env("XDG_CONFIG_HOME", self.root())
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
        #[cfg(target_os = "macos")]
        c.env("HOME", self.home());
        let log = std::fs::OpenOptions::new().create(true).append(true).open(self.dir.join("grytrs.log")).unwrap();
        c.stderr(log);
        c
    }

    pub fn status(&self) -> Value {
        let out = self.command(&[gryt_core::handover::STATUS_FLAG]).stdin(Stdio::null()).output().unwrap();
        let text = String::from_utf8_lossy(&out.stdout).to_string();
        serde_json::from_str(text.trim()).unwrap_or_else(|_| panic!("--handover-status printed {text:?}"))
    }

    pub fn import(&self, debug_port: u16) -> GrytRs {
        let port = debug_port.to_string();
        let mut child = self.command(&[gryt_core::handover::IMPORT_FLAG, "--debug-port", &port]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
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
        GrytRs { child, electron: None, stdin, lines, seen: Vec::new(), junk: Vec::new(), debug_port }
    }

    pub fn run(&self, debug_port: u16) -> GrytRs {
        let port = debug_port.to_string();
        let child = self.command(&["--debug-port", &port]).stdin(Stdio::null()).stdout(Stdio::null()).spawn().unwrap();
        let (_, lines) = std::sync::mpsc::channel();
        GrytRs { child, electron: None, stdin: None, lines, seen: Vec::new(), junk: Vec::new(), debug_port }
    }

    pub fn accounts(&self) -> Value {
        read_json(&self.root().join("gryt-rs").join("accounts.json")).unwrap_or(Value::Null)
    }

    pub fn account_ids(&self) -> Vec<String> {
        self.accounts()["accounts"].as_array().into_iter().flatten().filter_map(|e| e["id"].as_str().map(String::from)).collect()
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

    pub fn servers(&self, account: &str) -> Vec<(String, String)> {
        let store = self.user_store(account);
        store["servers"].as_object().map(|m| m.iter().map(|(h, s)| (h.clone(), s["name"].as_str().unwrap_or_default().to_string())).collect()).unwrap_or_default()
    }

    pub fn seed_file(&self, account: &str) -> PathBuf {
        if account == FIRST { self.dir.join("seed") } else { self.dir.join(format!("seed.{account}")) }
    }

    pub fn put_seed(&self, seed: &[u8; 32]) {
        std::fs::write(self.seed_file(FIRST), hex(seed)).unwrap();
    }

    pub fn put_servers(&self, hosts: &[String]) {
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

    // Electron's data folder as GrytRS looks for it, with a file in it.
    pub fn electron_folder(&self) -> PathBuf {
        #[cfg(target_os = "macos")]
        return self.home().join("Library/Application Support/Gryt Chat");
        #[cfg(not(target_os = "macos"))]
        self.root().join("gryt-chat")
    }

    pub fn put_electron_folder(&self) {
        std::fs::create_dir_all(self.electron_folder()).unwrap();
        std::fs::write(self.electron_folder().join("gryt-global.json"), "{\"theme.accent\":\"violet\"}").unwrap();
    }

    pub fn cleanup_note(&self) -> Option<Value> {
        read_json(&self.root().join("gryt-rs").join("electron-handover.json"))
    }

    pub fn log(&self) -> String {
        std::fs::read_to_string(self.dir.join("grytrs.log")).unwrap_or_default()
    }

    pub fn log_tail(&self) -> String {
        let log = self.log();
        let lines: Vec<&str> = log.lines().collect();
        lines[lines.len().saturating_sub(80)..].join("\n")
    }
}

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
    pub debug_port: u16,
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

    pub fn seen(&self, t: &str) -> Vec<Value> {
        self.seen.iter().filter(|v| v["t"] == t).cloned().collect()
    }

    pub fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    pub fn running(&mut self) -> bool {
        self.child.try_wait().ok().flatten().is_none()
    }

    pub async fn debug(&self, profile: &Profile, line: &str) -> Option<Value> {
        let token = std::fs::read_to_string(profile.root().join("gryt-rs").join(format!("debug-{}.token", self.debug_port))).ok()?;
        let mut s = tokio::net::TcpStream::connect(("127.0.0.1", self.debug_port)).await.ok()?;
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
        s.write_all(format!("auth {token}\n{line}\n").as_bytes()).await.ok()?;
        let mut answer = String::new();
        tokio::time::timeout(Duration::from_secs(10), tokio::io::BufReader::new(s).read_line(&mut answer)).await.ok()?.ok()?;
        serde_json::from_str(answer.trim()).ok().or(Some(Value::String(answer)))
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

// What the client's own code hands GrytRS: scripts/handover-e2e/electron.ts.
#[derive(Debug, Clone)]
pub struct Side {
    pub envelope: Value,
    pub global: Value,
    pub user: Value,
    pub history: Vec<Value>,
}

impl Side {
    pub fn records(&self) -> Vec<Value> {
        self.history.iter().flat_map(|b| b.as_array().cloned().unwrap_or_default()).collect()
    }
}

pub struct Electron {
    pub seed: [u8; 32],
    pub clients: Vec<Client>,
    pub global: Map<String, Value>,
    pub user: Map<String, Value>,
    pub extra_hosts: Vec<String>,
    pub names: HashMap<String, String>,
    pub failing_adds: BTreeSet<String>,
}

impl Electron {
    pub fn new(seed: [u8; 32], clients: Vec<Client>) -> Electron {
        let mut global = json!({
            "theme.accent": "violet",
            "theme.radius": "full",
            "gryt.hasSeenWelcome": "true",
            "gryt_notification_prefs": "{\"sound\":false}",
            "gryt_electron_window": "{\"x\":1}",
        })
        .as_object()
        .cloned()
        .unwrap();
        for c in &clients {
            global.insert(format!("accessToken_{}", c.host), json!("electron-access"));
            global.insert(format!("refreshToken_{}", c.host), json!("electron-refresh"));
        }
        let user = json!({ "micVolume": 70, "noiseGate": 30, "micID": "chromium-mic", "outputDeviceID": "chromium-out", "nickname": "Wren", "servers": {}, "pushToken": "x" });
        Electron { seed, clients, global, user: user.as_object().cloned().unwrap(), extra_hosts: Vec::new(), names: HashMap::new(), failing_adds: BTreeSet::new() }
    }

    pub fn fingerprint(&self) -> String {
        gryt_core::handover::fingerprint(&self.seed).unwrap()
    }

    pub fn hosts(&self) -> Vec<String> {
        self.clients.iter().map(|c| c.host.clone()).chain(self.extra_hosts.iter().cloned()).collect()
    }

    pub fn client(&self, host: &str) -> Option<&Client> {
        self.clients.iter().find(|c| c.host == host)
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

    pub fn side(&self) -> Side {
        let client = std::env::var_os("GRYT_CLIENT_DIR").expect("GRYT_CLIENT_DIR names a checkout of Gryt-chat/client with its node_modules");
        let mut servers: Vec<Value> = self.clients.iter().map(|c| json!({ "host": c.host, "name": self.names.get(&c.host).cloned().unwrap_or_else(|| c.host.clone()), "scope": c.scope, "scheme": "http" })).collect();
        servers.extend(self.extra_hosts.iter().map(|h| json!({ "host": h, "name": "Gone", "scope": h, "scheme": "http" })));
        let mut pins = Map::new();
        let mut seen = Vec::new();
        for c in &self.clients {
            for (key, pin) in c.peer_pins.lock().unwrap().iter() {
                pins.insert(key.clone(), serde_json::to_value(pin).unwrap());
                seen.push(json!(key));
            }
        }
        let mut global = self.global.clone();
        global.extend(self.server_pins());
        let decrypted: Vec<Value> = self.clients.iter().flat_map(|c| c.decrypted.lock().unwrap().clone()).collect();
        let input = json!({ "seed": hex(&self.seed), "servers": servers, "pins": pins, "seen": seen, "from": "Gryt desktop app", "decrypted": decrypted, "global": global, "user": self.user });
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/handover-e2e/electron.ts");
        let mut node = std::process::Command::new("node").arg("--disable-warning=ExperimentalWarning").arg(script).arg(&client).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().expect("node on PATH");
        node.stdin.take().unwrap().write_all(input.to_string().as_bytes()).unwrap();
        let out = node.wait_with_output().unwrap();
        assert!(out.status.success(), "the client's code failed: {}", String::from_utf8_lossy(&out.stderr));
        let v: Value = serde_json::from_slice(&out.stdout).unwrap();
        Side { envelope: v["envelope"].clone(), global: v["global"].clone(), user: v["user"].clone(), history: v["history"].as_array().cloned().unwrap_or_default() }
    }

    pub fn quit(&self) {
        self.clients.iter().for_each(Client::quit);
    }

    // moveToGrytRS in Gryt-chat/client#1447, with the same-case DM check it asks for.
    pub async fn hand_over(&self, profile: &Profile, second_account: bool, debug_port: u16, mut cut: impl FnMut(&Value) -> Cut) -> (Moved, Option<GrytRs>) {
        let status = profile.status();
        let mine = self.fingerprint();
        let same_found = status["personKeyFingerprint"] == json!(mine) || status["otherAccounts"].as_array().is_some_and(|a| a.contains(&json!(mine)));
        let case = if same_found { "same" } else if status["hasIdentity"] == json!(true) { "other" } else { "fresh" };
        if case == "other" && !second_account {
            return (Moved::NeedsSecondAccount, None);
        }
        let side = self.side();
        let stand_in = StandIn::start();
        let pid = stand_in.pid();
        let mut g = profile.import(debug_port);
        g.electron = Some(stand_in);
        let moved = self.drive(&mut g, &side, case, pid, &mut cut).await;
        (moved, Some(g))
    }

    async fn drive(&self, g: &mut GrytRs, side: &Side, case: &str, pid: u32, cut: &mut impl FnMut(&Value) -> Cut) -> Moved {
        match g.next(Duration::from_secs(60)).await {
            Line::Message(v) if v["t"] == "hello" => match cut(&v) {
                Cut::Go => {}
                Cut::CloseStream => {
                    g.close();
                    return Moved::Failed("cut".into());
                }
                Cut::KillGrytRs => {
                    g.kill();
                    return Moved::Failed("cut".into());
                }
            },
            _ => return Moved::Failed("no_hello".into()),
        }
        g.send(&json!({ "t": "hello", "protocol": 1, "app": "1.17.0", "newAccount": case == "other", "pid": pid }));
        g.send(&json!({ "t": "envelope", "envelope": side.envelope, "global": side.global, "user": side.user }));
        let added: Arc<Mutex<BTreeSet<String>>> = Arc::default();
        let mut adding = Vec::new();
        loop {
            let m = match g.next(Duration::from_secs(600)).await {
                Line::Message(m) => m,
                Line::Exit => return Moved::Failed("closed".into()),
                Line::Timeout => return Moved::Failed("timeout".into()),
            };
            match cut(&m) {
                Cut::Go => {}
                Cut::CloseStream => {
                    g.close();
                    return Moved::Failed("cut".into());
                }
                Cut::KillGrytRs => {
                    g.kill();
                    return Moved::Failed("cut".into());
                }
            }
            match m["t"].as_str().unwrap_or_default() {
                "saved" if m["case"] == "same" => {
                    g.send(&json!({ "t": "historyEnd" }));
                }
                "saved" => {
                    for records in &side.history {
                        g.send(&json!({ "t": "history", "records": records }));
                    }
                    g.send(&json!({ "t": "historyEnd" }));
                }
                "device" => {
                    let (host, device) = (m["host"].as_str().unwrap_or_default().to_string(), m["deviceId"].as_str().unwrap_or_default().to_string());
                    let Some(c) = self.client(&host).filter(|_| !self.failing_adds.contains(&host)) else { continue };
                    let asks = c.asks.clone();
                    let added = added.clone();
                    adding.push(tokio::spawn(async move {
                        let (tx, rx) = oneshot::channel();
                        let _ = asks.send(Ask::AddOwn(device, tx));
                        if let Ok(Ok(Ok(results))) = tokio::time::timeout(Duration::from_secs(120), rx).await {
                            if results.iter().all(|r| matches!(r.outcome, OwnDeviceOutcome::Added | OwnDeviceOutcome::AddedByOther)) {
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
                        return Moved::NotSignedIn;
                    }
                    let hosts: Vec<String> = servers.iter().filter_map(|s| s["host"].as_str().map(String::from)).collect();
                    let added = added.lock().unwrap().clone();
                    let missing: Vec<String> = hosts.iter().filter(|h| !added.contains(*h)).cloned().collect();
                    if !missing.is_empty() {
                        g.close();
                        return Moved::NotInDms(missing);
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
                    self.quit();
                    if let Some(e) = g.electron.as_mut() {
                        e.quit();
                    }
                    return Moved::Moved;
                }
                "failed" => return Moved::Failed(m["reason"].as_str().unwrap_or("other").into()),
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
    pub roles: Vec<String>,
}

impl World {
    pub async fn new(name: &str, count: usize) -> World {
        let dir = scratch(name);
        let seed = gryt_core::seed::generate_seed();
        let friend_seed = gryt_core::seed::generate_seed();
        let mut servers = Vec::new();
        let (mut clients, mut friends, mut dms, mut roles) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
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
            electron.send(&dm, &friend.me, &format!("one more from Wren on {n}")).await;
            let me = friend.members().await.into_iter().find(|m| m.server_user_id == electron.me).expect("Wren is a member");
            roles.push(me.role);
            servers.push(server);
            clients.push(electron);
            friends.push(friend);
            dms.push(dm);
        }
        let mut electron = Electron::new(seed, clients);
        electron.names = servers.iter().enumerate().map(|(n, s)| (s.host.clone(), format!("server-{n}"))).collect();
        World { dir, servers, electron, friends, dms, roles }
    }

    pub fn profile(&self, name: &str) -> Profile {
        Profile::new(&self.dir.join(name))
    }
}
