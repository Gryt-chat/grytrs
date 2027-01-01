use std::collections::{BTreeMap, BTreeSet, HashMap};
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

fn reader(pipe: Option<impl std::io::Read + Send + 'static>) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut out = Vec::new();
        if let Some(mut pipe) = pipe {
            let _ = pipe.read_to_end(&mut out);
        }
        out
    })
}

fn wait_within(child: &mut Child, within: Duration, what: &str) -> std::process::ExitStatus {
    let until = std::time::Instant::now() + within;
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return status;
        }
        if std::time::Instant::now() > until {
            let _ = child.kill();
            let _ = child.wait();
            panic!("{what} was still running after {within:?}");
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn output_within(mut child: Child, within: Duration, what: &str) -> std::process::Output {
    let (out, err) = (reader(child.stdout.take()), reader(child.stderr.take()));
    let status = wait_within(&mut child, within, what);
    std::process::Output { status, stdout: out.join().unwrap(), stderr: err.join().unwrap() }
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
        self.write("INSERT INTO invites (code, created_by_server_user_id, max_uses, uses_remaining, created_at) VALUES (?1, 'harness', 50, 50, '')", &[code]);
    }

    fn write(&self, sql: &str, args: &[&str]) {
        busy(|| {
            let db = gryt_server::db::open(&self.data).map_err(|e| format!("{e:?}"))?;
            let done = match *args {
                [a] => db.execute(sql, [a]),
                [a, b] => db.execute(sql, [a, b]),
                _ => unreachable!("one or two arguments"),
            };
            done.map(drop).map_err(|e| format!("{e:?}"))
        })
    }

    fn column(&self, sql: &str, arg: &str) -> BTreeSet<String> {
        busy(|| {
            let db = gryt_server::db::open(&self.data).map_err(|e| format!("{e:?}"))?;
            let mut q = db.prepare(sql).map_err(|e| format!("{e:?}"))?;
            let rows = q.query_map([arg], |r| r.get::<_, String>(0)).map_err(|e| format!("{e:?}"))?;
            rows.collect::<Result<BTreeSet<_>, _>>().map_err(|e| format!("{e:?}"))
        })
    }

    pub fn devices(&self, server_user_id: &str) -> BTreeSet<String> {
        self.column("SELECT device_id FROM mls_devices WHERE server_user_id = ?", server_user_id)
    }

    pub fn removed(&self, server_user_id: &str) -> BTreeSet<String> {
        self.column("SELECT device_id FROM mls_removed_devices WHERE server_user_id = ?", server_user_id)
    }

    pub fn users(&self) -> BTreeSet<String> {
        self.column("SELECT server_user_id FROM users WHERE server_user_id != ?", "")
    }

    pub fn fill_devices(&self, server_user_id: &str, cap: usize) {
        for n in self.devices(server_user_id).len()..cap {
            self.write("INSERT INTO mls_devices (server_user_id, device_id, created_at, last_seen_at) VALUES (?1, ?2, '', '')", &[server_user_id, &format!("filler-{n}")]);
        }
    }

    pub fn drop_fillers(&self) {
        self.write("DELETE FROM mls_devices WHERE device_id LIKE 'filler-%' AND ?1 = ?1", &[""]);
    }
}

// Opening the database sets WAL before its busy timeout, so a write the server holds fails at once.
fn busy<T>(mut f: impl FnMut() -> Result<T, String>) -> T {
    for _ in 0..40 {
        match f() {
            Ok(v) => return v,
            Err(e) if e.contains("DatabaseBusy") || e.contains("DatabaseLocked") || e.contains("locked") => std::thread::sleep(Duration::from_millis(250)),
            Err(e) => panic!("the server's database: {e}"),
        }
    }
    panic!("the server's database stayed locked for ten seconds")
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
                            let _ = done.send(driver.own_devices().await.map_err(|e| e.code.to_string()));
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

    pub async fn own_devices(&self) -> Result<Vec<OwnDevice>, String> {
        self.ask(Ask::Devices).await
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
        let child = self.command(&[gryt_core::handover::STATUS_FLAG]).stdin(Stdio::null()).stdout(Stdio::piped()).spawn().unwrap();
        let out = output_within(child, Duration::from_secs(60), "--handover-status");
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
        GrytRs::new(child, stdin, lines, debug_port)
    }

    pub fn run(&self, debug_port: u16) -> GrytRs {
        let port = debug_port.to_string();
        let child = self.command(&["--debug-port", &port]).stdin(Stdio::null()).stdout(Stdio::null()).spawn().unwrap();
        let (_, lines) = std::sync::mpsc::channel();
        GrytRs::new(child, None, lines, debug_port)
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

    pub fn electron_app(&self) -> PathBuf {
        self.home().join("Applications").join("Gryt Chat.app")
    }

    pub fn put_electron_folder(&self) {
        std::fs::create_dir_all(self.electron_folder()).unwrap();
        std::fs::write(self.electron_folder().join("gryt-global.json"), "{\"theme.accent\":\"amber\"}").unwrap();
        #[cfg(target_os = "macos")]
        {
            let contents = self.electron_app().join("Contents");
            std::fs::create_dir_all(&contents).unwrap();
            std::fs::write(contents.join("Info.plist"), "<plist><dict><key>CFBundleIdentifier</key><string>com.gryt.chat</string></dict></plist>").unwrap();
            std::fs::create_dir_all(self.home().join(".Trash")).unwrap();
        }
    }

    pub fn electron_app_in_place(&self) -> bool {
        cfg!(not(target_os = "macos")) || self.electron_app().join("Contents").join("Info.plist").is_file()
    }

    pub fn electron_app_trashed(&self) -> bool {
        std::fs::read_dir(self.home().join(".Trash")).into_iter().flatten().flatten().any(|e| e.file_name().to_string_lossy().starts_with("Gryt Chat"))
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
    child: Mutex<Child>,
    stdin: Mutex<Option<ChildStdin>>,
    lines: Mutex<std::sync::mpsc::Receiver<String>>,
    seen: Mutex<Vec<Value>>,
    pub junk: Mutex<Vec<String>>,
    pub debug_port: u16,
}

#[derive(Debug)]
pub enum Line {
    Message(Value),
    Exit,
    Timeout,
}

impl GrytRs {
    fn new(child: Child, stdin: Option<ChildStdin>, lines: std::sync::mpsc::Receiver<String>, debug_port: u16) -> GrytRs {
        GrytRs { child: Mutex::new(child), stdin: Mutex::new(stdin), lines: Mutex::new(lines), seen: Mutex::default(), junk: Mutex::default(), debug_port }
    }

    pub fn send(&self, v: &Value) -> bool {
        let mut stdin = self.stdin.lock().unwrap();
        let Some(pipe) = stdin.as_mut() else { return false };
        pipe.write_all(format!("{v}\n").as_bytes()).and_then(|()| pipe.flush()).is_ok()
    }

    pub fn close(&self) {
        *self.stdin.lock().unwrap() = None;
    }

    pub async fn next(&self, within: Duration) -> Line {
        let until = tokio::time::Instant::now() + within;
        loop {
            let got = self.lines.lock().unwrap().try_recv();
            match got {
                Ok(line) => match serde_json::from_str::<Value>(&line) {
                    Ok(v) if v["t"].is_string() => {
                        self.seen.lock().unwrap().push(v.clone());
                        return Line::Message(v);
                    }
                    _ => self.junk.lock().unwrap().push(line),
                },
                Err(std::sync::mpsc::TryRecvError::Disconnected) => return Line::Exit,
                Err(std::sync::mpsc::TryRecvError::Empty) if tokio::time::Instant::now() > until => return Line::Timeout,
                Err(std::sync::mpsc::TryRecvError::Empty) => tokio::time::sleep(Duration::from_millis(50)).await,
            }
        }
    }

    pub fn all_seen(&self) -> Vec<Value> {
        self.seen.lock().unwrap().clone()
    }

    pub fn seen(&self, t: &str) -> Vec<Value> {
        self.seen.lock().unwrap().iter().filter(|v| v["t"] == t).cloned().collect()
    }

    pub fn kill(&self) {
        let mut child = self.child.lock().unwrap();
        let _ = child.kill();
        let _ = child.wait();
    }

    pub fn running(&self) -> bool {
        self.child.lock().unwrap().try_wait().ok().flatten().is_none()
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
    NotJoined { full: Vec<String>, missing: Vec<String> },
    NotInDms(Vec<String>),
    RetiredWithoutGrytRs(Vec<String>),
    Failed(String),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Way {
    FromGrytRs,
    FromElectron,
}

// What the test does to the stream when a line goes either way.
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
    pub names: HashMap<String, String>,
    pub failing_adds: BTreeSet<String>,
    retired: Mutex<BTreeMap<String, String>>,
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
        Electron { seed, clients, global, user: user.as_object().cloned().unwrap(), names: HashMap::new(), failing_adds: BTreeSet::new(), retired: Mutex::default() }
    }

    pub fn fingerprint(&self) -> String {
        gryt_core::handover::fingerprint(&self.seed).unwrap()
    }

    pub fn hosts(&self) -> Vec<String> {
        self.clients.iter().map(|c| c.host.clone()).collect()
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

    fn input(&self) -> Value {
        let servers: Vec<Value> = self.clients.iter().map(|c| json!({ "host": c.host, "name": self.names.get(&c.host).cloned().unwrap_or_else(|| c.host.clone()), "scope": c.scope, "scheme": "http" })).collect();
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
        json!({ "seed": hex(&self.seed), "servers": servers, "pins": pins, "seen": seen, "from": "Gryt desktop app", "decrypted": decrypted, "global": global, "user": self.user })
    }

    pub fn side(&self) -> Side {
        let (script, client) = Self::script();
        let mut node = std::process::Command::new("node").arg("--disable-warning=ExperimentalWarning").arg(script).arg(&client).arg("side").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().expect("node on PATH");
        node.stdin.take().unwrap().write_all(format!("{}\n", self.input()).as_bytes()).unwrap();
        let out = output_within(node, Duration::from_secs(180), "the client's code under node");
        assert!(out.status.success(), "the client's code failed: {}", String::from_utf8_lossy(&out.stderr));
        let v: Value = serde_json::from_slice(&out.stdout).unwrap();
        Side { envelope: v["envelope"].clone(), global: v["global"].clone(), user: v["user"].clone(), history: v["history"].as_array().cloned().unwrap_or_default() }
    }

    pub fn quit(&self) {
        self.clients.iter().for_each(Client::quit);
    }

    fn script() -> (PathBuf, std::ffi::OsString) {
        let client = std::env::var_os("GRYT_CLIENT_DIR").expect("GRYT_CLIENT_DIR names a checkout of Gryt-chat/client with its node_modules");
        (Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/handover-e2e/electron.ts"), client)
    }

    pub async fn retired_before(&self) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        for (host, grytrs) in self.retired.lock().unwrap().clone() {
            let Some(c) = self.client(&host) else { continue };
            let gone = match c.own_devices().await {
                Ok(devices) => !devices.iter().any(|d| d.this_device),
                Err(code) => code == "device_removed",
            };
            if gone {
                out.insert(host, grytrs);
            }
        }
        out
    }

    // Runs the client's own runHandover under node; this side answers its calls with GrytRS's pipes and the MLS clients.
    pub async fn hand_over(&self, profile: &Profile, second_account: bool, debug_port: u16, cut: impl FnMut(Way, &Value) -> Cut + Send + 'static) -> (Moved, Option<Arc<GrytRs>>) {
        let status = profile.status();
        let mine = self.fingerprint();
        let same_found = status["personKeyFingerprint"] == json!(mine) || status["otherAccounts"].as_array().is_some_and(|a| a.contains(&json!(mine)));
        let case = if same_found { "same" } else if status["hasIdentity"] == json!(true) { "other" } else { "fresh" };
        if case == "other" && !second_account {
            return (Moved::NeedsSecondAccount, None);
        }
        let mut stand_in = StandIn::start();
        let pid = stand_in.pid();
        let mut input = self.input();
        input["hosts"] = json!(self.hosts());
        input["retiredBefore"] = json!(self.retired_before().await);
        input["opening"] = json!({ "protocol": 1, "app": "1.17.0", "newAccount": case == "other", "pid": pid });
        let (script, client) = Self::script();
        let mut node = std::process::Command::new("node").arg("--disable-warning=ExperimentalWarning").arg(script).arg(&client).arg("move").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit()).spawn().expect("node on PATH");
        let node_in = Arc::new(Mutex::new(node.stdin.take()));
        let (asked_tx, mut asked) = mpsc::unbounded_channel::<Value>();
        let out = node.stdout.take().unwrap();
        std::thread::spawn(move || {
            for line in std::io::BufReader::new(out).lines().map_while(Result::ok) {
                if let Ok(v) = serde_json::from_str::<Value>(&line) {
                    let _ = asked_tx.send(v);
                }
            }
        });
        let answer = {
            let node_in = node_in.clone();
            move |id: &Value, value: Value| {
                if let Some(pipe) = node_in.lock().unwrap().as_mut() {
                    let _ = pipe.write_all(format!("{}\n", json!({ "id": id, "value": value })).as_bytes()).and_then(|()| pipe.flush());
                }
            }
        };
        answer(&json!(0), input);
        let g = Arc::new(profile.import(debug_port));
        let cut = Arc::new(Mutex::new(cut));
        let (gone_tx, mut gone) = mpsc::unbounded_channel::<()>();
        let asks: HashMap<String, mpsc::UnboundedSender<Ask>> = self.clients.iter().filter(|c| !self.failing_adds.contains(&c.host)).map(|c| (c.host.clone(), c.asks.clone())).collect();
        let retired = Arc::new(Mutex::new(BTreeMap::new()));
        let mut finished = false;
        let moved = loop {
            let req = tokio::select! {
                r = asked.recv() => match r { Some(r) => r, None => break Moved::Failed("node_exited".into()) },
                _ = gone.recv() => {
                    let _ = node.kill();
                    g.close();
                    break Moved::Failed("cut".into());
                }
            };
            let (id, op) = (req["id"].clone(), req["op"].as_str().unwrap_or_default().to_string());
            let (g, answer, cut, gone_tx, asks, retired) = (g.clone(), answer.clone(), cut.clone(), gone_tx.clone(), asks.clone(), retired.clone());
            match op.as_str() {
                "result" => break moved_from(&req["result"]),
                "finish" => {
                    finished = true;
                    answer(&id, json!(true));
                }
                "start" => answer(&id, json!(true)),
                "send" => {
                    let what = (cut.lock().unwrap())(Way::FromElectron, &req["line"]);
                    let sent = match what {
                        Cut::Go => g.send(&req["line"]),
                        Cut::KillGrytRs => {
                            g.kill();
                            g.send(&req["line"])
                        }
                        Cut::CloseStream => {
                            let _ = gone_tx.send(());
                            continue;
                        }
                    };
                    answer(&id, json!(sent));
                }
                "close" => {
                    g.close();
                    answer(&id, Value::Null);
                }
                "next" => {
                    tokio::spawn(async move {
                        let within = Duration::from_millis(req["within"].as_u64().unwrap_or(60_000));
                        let v = match g.next(within).await {
                            Line::Message(v) => {
                                let what = (cut.lock().unwrap())(Way::FromGrytRs, &v);
                                match what {
                                    Cut::Go => v,
                                    Cut::KillGrytRs => {
                                        g.kill();
                                        json!("exit")
                                    }
                                    Cut::CloseStream => {
                                        let _ = gone_tx.send(());
                                        return;
                                    }
                                }
                            }
                            Line::Exit => json!("exit"),
                            Line::Timeout => json!("timeout"),
                        };
                        answer(&id, v);
                    });
                }
                "addDevice" => {
                    let (host, device) = (req["host"].as_str().unwrap_or_default().to_string(), req["deviceId"].as_str().unwrap_or_default().to_string());
                    tokio::spawn(async move {
                        let Some(ask) = asks.get(&host) else { return answer(&id, Value::Null) };
                        let (tx, rx) = oneshot::channel();
                        let _ = ask.send(Ask::AddOwn(device, tx));
                        let v = match tokio::time::timeout(Duration::from_secs(120), rx).await {
                            Ok(Ok(Ok(results))) => json!(results.iter().map(|r| json!({ "outcome": outcome(&r.outcome) })).collect::<Vec<_>>()),
                            _ => Value::Null,
                        };
                        answer(&id, v);
                    });
                }
                "retire" => {
                    let host = req["host"].as_str().unwrap_or_default().to_string();
                    let grytrs = req["grytrsDevice"].as_str().unwrap_or_default().to_string();
                    let ask = self.client(&host).map(|c| c.asks.clone());
                    tokio::spawn(async move {
                        if let Some(ask) = ask {
                            let (tx, rx) = oneshot::channel();
                            let _ = ask.send(Ask::Devices(tx));
                            if let Ok(Ok(Ok(devices))) = tokio::time::timeout(Duration::from_secs(60), rx).await {
                                if let Some(me) = devices.iter().find(|d| d.this_device) {
                                    retired.lock().unwrap().insert(host.clone(), grytrs);
                                    let (tx, rx) = oneshot::channel();
                                    let _ = ask.send(Ask::Remove(me.device_id.clone(), tx));
                                    let _ = tokio::time::timeout(Duration::from_secs(60), rx).await;
                                }
                            }
                        }
                        answer(&id, Value::Null);
                    });
                }
                other => panic!("the client's run asked for {other}"),
            }
        };
        let now_retired = retired.lock().unwrap().clone();
        self.retired.lock().unwrap().extend(now_retired);
        wait_within(&mut node, Duration::from_secs(60), "node after the move");
        if finished {
            let until = tokio::time::Instant::now() + Duration::from_secs(4);
            while tokio::time::Instant::now() < until {
                assert!(profile.cleanup_note().is_none() && !profile.electron_app_trashed(), "GrytRS cleaned up while Electron was still running\n{}", profile.log_tail());
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
        }
        if moved == Moved::Moved {
            self.quit();
        }
        stand_in.quit();
        (moved, Some(g))
    }
}

fn outcome(o: &OwnDeviceOutcome) -> &'static str {
    match o {
        OwnDeviceOutcome::Added => "added",
        OwnDeviceOutcome::AddedByOther => "added_by_other",
        OwnDeviceOutcome::Failed => "failed",
    }
}

fn moved_from(r: &Value) -> Moved {
    let list = |k: &str| r[k].as_array().into_iter().flatten().filter_map(|h| h.as_str().map(String::from)).collect::<Vec<_>>();
    match r["kind"].as_str().unwrap_or_default() {
        "moved" => Moved::Moved,
        "needs_second_account" => Moved::NeedsSecondAccount,
        "not_in_dms" => Moved::NotInDms(list("servers")),
        "retired_without_grytrs" => Moved::RetiredWithoutGrytRs(list("retired")),
        "not_joined" => Moved::NotJoined { full: list("full"), missing: list("missing") },
        _ => Moved::Failed(r["reason"].as_str().unwrap_or("other").into()),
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
